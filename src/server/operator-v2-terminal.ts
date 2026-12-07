import type { IncomingMessage } from "node:http";
import { lstat, open, realpath } from "node:fs/promises";
import { constants } from "node:fs";
import path from "node:path";
import type { DiscoveredService } from "../contracts/service.js";
import { validateServiceManifest } from "../runtime/discovery/validateManifest.js";
import { isLoopbackAddress } from "../runtime/auth/request-policy.js";
import { assertMcpHostAllowed, assertMcpOriginAllowed, type McpHttpIdentityOptions } from "../runtime/operator/mcp-auth.js";
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { readOperatorTerminalSnapshot, reserveOperatorTerminalController, releaseOperatorTerminalController, resizeOperatorTerminal, writeOperatorTerminalInput } from "../runtime/execution/supervisor.js";
import { ApiError } from "./errors.js";

import { OPERATOR_TERMINAL_VIEWER_HEADER, OPERATOR_TERMINAL_CONTROLLER_HEADER } from "../runtime/auth/operator-terminal-headers.js";
export { OPERATOR_TERMINAL_VIEWER_HEADER, OPERATOR_TERMINAL_CONTROLLER_HEADER };
const VIEWER_LIFETIME_MS = 15 * 60_000;
const CONTROL_LIFETIME_MS = 5 * 60_000;
const PREVIEW_LIFETIME_MS = 60_000;
const MAX_LEASES = 256;

type Snapshot = NonNullable<ReturnType<typeof readOperatorTerminalSnapshot>>;
export interface OperatorTerminalIdentity {
  actorId: string;
  clientId: string;
  serviceId: string;
  generation: string;
}
export interface OperatorTerminalRuntimeOwnership {
  workspaceRoot: string;
  canonicalServicesRoot: string;
  generation: string;
}
interface Preview {
  planId: string;
  confirmationId: string;
  phraseHash: Buffer;
  expiresAt: number;
}
interface Viewer {
  identity: OperatorTerminalIdentity;
  sessionId: string;
  expiresAt: number;
  definitionRevision?: string;
  preview?: Preview;
  controller?: { hash: Buffer; expiresAt: number; reservation: string };
}
interface TerminalBackend {
  snapshot: typeof readOperatorTerminalSnapshot;
  input: typeof writeOperatorTerminalInput;
  resize: typeof resizeOperatorTerminal;
  reserve: typeof reserveOperatorTerminalController;
  release: typeof releaseOperatorTerminalController;
}
const backend: TerminalBackend = { snapshot: readOperatorTerminalSnapshot, input: writeOperatorTerminalInput, resize: resizeOperatorTerminal, reserve: reserveOperatorTerminalController, release: releaseOperatorTerminalController };
const digest = (value: string) => createHash("sha256").update(value).digest();
const secret = () => randomBytes(32).toString("base64url");
const iso = (value: number) => new Date(value).toISOString();
function equal(left: Buffer, right: Buffer): boolean {
  return left.length === right.length && timingSafeEqual(left, right);
}
function refused(code: string, status: number): never {
  throw new ApiError(code, status, "The managed terminal request was refused.");
}
export function operatorTerminalBody(input: unknown, fields: string[]): Record<string, unknown> {
  if (!input || typeof input !== "object" || Array.isArray(input)) refused("invalid_request", 400);
  const body = input as Record<string, unknown>;
  if (Object.keys(body).length !== fields.length || Object.keys(body).some(key => !fields.includes(key))) refused("invalid_request", 400);
  return body;
}
export function operatorTerminalCursor(query: URLSearchParams): number {
  if ([...query.keys()].some(key => key !== "after") || query.getAll("after").length > 1) refused("invalid_request", 400);
  const text = query.get("after") ?? "0";
  if (!/^(0|[1-9][0-9]{0,15})$/u.test(text) || !Number.isSafeInteger(Number(text))) refused("invalid_request", 400);
  return Number(text);
}
export function operatorTerminalInput(input: unknown): Buffer {
  const { dataBase64 } = operatorTerminalBody(input, ["dataBase64"]);
  if (typeof dataBase64 !== "string" || dataBase64.length > 64_000 || !/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/u.test(dataBase64)) refused("invalid_request", 400);
  const bytes = Buffer.from(dataBase64, "base64");
  if (bytes.length === 0 || bytes.length > 48_000 || bytes.toString("base64") !== dataBase64) refused("invalid_request", 400);
  return bytes;
}

/** One runtime owns transient terminal grants. Only credential hashes are held.
 * Nothing in this owner is persisted or promoted into a durable operation. */
export class OperatorTerminalLeases {
  private readonly viewers = new Map<string, Viewer>();
  private disposed = false;
  constructor(private readonly terminal: TerminalBackend = backend, private readonly now: () => number = Date.now, private readonly ownership: OperatorTerminalRuntimeOwnership | null = null) {}

  dispose(): void {
    this.disposed = true;
    for (const viewer of this.viewers.values()) this.release(viewer);
    this.viewers.clear();
  }
  revokeControl(serviceId: string): void {
    for (const viewer of this.viewers.values()) {
      if (viewer.identity.serviceId !== serviceId) continue;
      this.release(viewer);
      delete viewer.preview;
    }
  }
  /** The HTTP boundary supplies the freshly inspected source revision before
   * every terminal call. A changed declaration cannot inherit old control. */
  reconcileDefinition(serviceId: string, revision: string): void {
    for (const viewer of this.viewers.values()) {
      if (viewer.identity.serviceId !== serviceId) continue;
      if (viewer.definitionRevision !== undefined && viewer.definitionRevision !== revision) {
        this.release(viewer);
        delete viewer.preview;
      }
      viewer.definitionRevision = revision;
    }
  }

  private current(identity: OperatorTerminalIdentity): Snapshot | null {
    const snapshot = this.terminal.snapshot(identity.serviceId);
    if (this.disposed || !snapshot || !this.ownership || !snapshot.owner || identity.generation !== this.ownership.generation ||
        snapshot.owner.generation !== this.ownership.generation || snapshot.owner.workspaceRoot !== this.ownership.workspaceRoot ||
        snapshot.owner.serviceRoot !== path.join(this.ownership.canonicalServicesRoot, identity.serviceId)) return null;
    return snapshot;
  }
  private prune(): void {
    const now = this.now();
    for (const [key, viewer] of this.viewers) {
      const current = this.current(viewer.identity);
      if (viewer.expiresAt <= now || !current || current.expired || current.sessionId !== viewer.sessionId) {
        this.release(viewer);
        this.viewers.delete(key);
      }
      else {
        if (viewer.controller && viewer.controller.expiresAt <= now) this.release(viewer);
        if (viewer.preview && viewer.preview.expiresAt <= now) delete viewer.preview;
      }
    }
  }
  private release(viewer: Viewer): void {
    if (viewer.controller) this.terminal.release(viewer.identity.serviceId, viewer.sessionId, viewer.controller.reservation);
    delete viewer.controller;
  }
  private viewer(identity: OperatorTerminalIdentity, token: string | null): { viewer: Viewer; snapshot: Snapshot } {
    this.prune();
    if (!token || !/^[A-Za-z0-9_-]{43}$/u.test(token)) refused("authentication_required", 401);
    const viewer = this.viewers.get(digest(token).toString("hex"));
    if (!viewer || identity.actorId !== viewer.identity.actorId || identity.clientId !== viewer.identity.clientId || identity.serviceId !== viewer.identity.serviceId || identity.generation !== viewer.identity.generation) refused("permission_denied", 403);
    const snapshot = this.current(identity);
    if (!snapshot || snapshot.expired || snapshot.sessionId !== viewer.sessionId) refused("binding_stale", 409);
    return { viewer, snapshot };
  }
  assertServiceRoot(identity: OperatorTerminalIdentity, root: string, rootIdentity: string): void {
    const anySession = this.terminal.snapshot(identity.serviceId);
    if (!anySession) return;
    const snapshot = this.current(identity);
    if (!snapshot?.owner || snapshot.owner.serviceRoot !== root || snapshot.owner.serviceRootIdentity !== rootIdentity) refused("binding_stale", 409);
  }
  metadata(identity: OperatorTerminalIdentity) {
    this.prune();
    const snapshot = this.current(identity);
    return { serviceId: identity.serviceId, sessionId: snapshot?.sessionId ?? null, generation: identity.generation,
      availability: { supported: snapshot !== null, available: snapshot?.available === true && !snapshot.expired,
        reasonCode: snapshot?.available && !snapshot.expired ? null : snapshot ? "dependency_blocked" : "unsupported_capability" },
      rows: snapshot?.rows ?? 24, cols: snapshot?.cols ?? 80, sequence: snapshot?.sequence ?? 0,
      closed: snapshot?.closed ?? true, readOnly: true,
      inputAllowed: snapshot?.available === true && !snapshot.readOnly && !snapshot.expired };
  }
  attach(identity: OperatorTerminalIdentity) {
    this.prune();
    const snapshot = this.current(identity);
    if (!snapshot?.available || snapshot.expired || snapshot.closed) refused("dependency_blocked", 422);
    if (this.viewers.size >= MAX_LEASES) refused("limit_exceeded", 429);
    const leaseToken = secret();
    const expiresAt = Math.min(this.now() + VIEWER_LIFETIME_MS, snapshot.expiresAt);
    this.viewers.set(digest(leaseToken).toString("hex"), { identity: { ...identity }, sessionId: snapshot.sessionId, expiresAt });
    return { serviceId: identity.serviceId, sessionId: snapshot.sessionId, generation: identity.generation,
      leaseToken, readOnly: true, expiresAt: iso(expiresAt), rows: snapshot.rows, cols: snapshot.cols };
  }
  output(identity: OperatorTerminalIdentity, token: string | null, after: number) {
    const { viewer, snapshot } = this.viewer(identity, token);
    if (!Number.isSafeInteger(after) || after < 0 || after > snapshot.sequence) refused("invalid_request", 400);
    const current = this.terminal.snapshot(identity.serviceId, after)!;
    return { serviceId: identity.serviceId, sessionId: viewer.sessionId, generation: identity.generation,
      frames: current.frames, sequence: current.nextSequence, latestSequence: current.sequence, retainedStart: current.retainedStart,
      gap: current.gap, closed: current.closed, rows: current.rows, cols: current.cols };
  }
  preview(identity: OperatorTerminalIdentity, token: string | null) {
    const { viewer, snapshot } = this.viewer(identity, token);
    if (!snapshot.available || snapshot.closed || snapshot.readOnly) refused("permission_denied", 403);
    if (snapshot.legacyControlled || this.hasController(snapshot.sessionId)) refused("dependency_blocked", 422);
    const planId = `terminal-plan-${secret()}`;
    const confirmationId = `terminal-confirm-${secret()}`;
    const phraseKey = `ENABLE TERMINAL INPUT ${randomBytes(8).toString("hex")}`;
    const expiresAt = Math.min(this.now() + PREVIEW_LIFETIME_MS, viewer.expiresAt);
    viewer.preview = { planId, confirmationId, phraseHash: digest(phraseKey), expiresAt };
    return { serviceId: identity.serviceId, sessionId: snapshot.sessionId, generation: identity.generation,
      actionId: "terminal_input_enable", planId, effects: ["enable_terminal_input"], expiresAt: iso(expiresAt),
      confirmation: { required: true, id: confirmationId, phraseKey, expiresAt: iso(expiresAt) } };
  }
  assertEnable(identity: OperatorTerminalIdentity, token: string | null, input: unknown) {
    const { planId, confirmationId, confirmationResponse } = operatorTerminalBody(input, ["planId", "confirmationId", "confirmationResponse"]);
    const { viewer, snapshot } = this.viewer(identity, token);
    if (typeof planId !== "string" || typeof confirmationId !== "string" || typeof confirmationResponse !== "string" || confirmationResponse.length > 128) refused("invalid_request", 400);
    const preview = viewer.preview;
    if (!preview || preview.expiresAt <= this.now() || preview.planId !== planId || preview.confirmationId !== confirmationId || !equal(preview.phraseHash, digest(confirmationResponse))) refused("confirmation_required", 409);
    if (!snapshot.available || snapshot.closed || snapshot.readOnly) refused("permission_denied", 403);
    if (snapshot.legacyControlled || this.hasController(snapshot.sessionId)) refused("dependency_blocked", 422);
    return { viewer, snapshot };
  }
  enable(identity: OperatorTerminalIdentity, token: string | null, input: unknown) {
    const { viewer, snapshot } = this.assertEnable(identity, token, input);
    const reservation = secret();
    const expiresAt = Math.min(this.now() + CONTROL_LIFETIME_MS, viewer.expiresAt);
    if (!this.terminal.reserve(identity.serviceId, snapshot.sessionId, reservation, expiresAt)) refused("dependency_blocked", 422);
    delete viewer.preview;
    const controllerToken = secret();
    viewer.controller = { hash: digest(controllerToken), expiresAt, reservation };
    return { serviceId: identity.serviceId, sessionId: snapshot.sessionId, generation: identity.generation,
      controllerToken, readOnly: false, expiresAt: iso(expiresAt) };
  }
  private hasController(sessionId: string): boolean {
    return [...this.viewers.values()].some(viewer => viewer.sessionId === sessionId && viewer.controller !== undefined);
  }
  private controller(identity: OperatorTerminalIdentity, viewerToken: string | null, controllerToken: string | null) {
    const result = this.viewer(identity, viewerToken);
    if (!controllerToken || !/^[A-Za-z0-9_-]{43}$/u.test(controllerToken) || !result.viewer.controller || !equal(result.viewer.controller.hash, digest(controllerToken))) refused("permission_denied", 403);
    if (!result.snapshot.available || result.snapshot.closed || result.snapshot.readOnly) refused("permission_denied", 403);
    return result;
  }
  assertController(identity: OperatorTerminalIdentity, viewerToken: string | null, controllerToken: string | null): void {
    this.controller(identity, viewerToken, controllerToken);
  }
  input(identity: OperatorTerminalIdentity, viewerToken: string | null, controllerToken: string | null, input: unknown) {
    const bytes = operatorTerminalInput(input);
    const { viewer } = this.controller(identity, viewerToken, controllerToken);
    const result = this.terminal.input(identity.serviceId, viewer.sessionId, viewer.controller!.reservation, bytes);
    if (!result.ok) refused(result.code === "read_only" ? "permission_denied" : "dependency_blocked", result.code === "read_only" ? 403 : 422);
    return { serviceId: identity.serviceId, accepted: true, byteLength: result.byteLength };
  }
  resize(identity: OperatorTerminalIdentity, viewerToken: string | null, controllerToken: string | null, input: unknown) {
    const { rows, cols } = operatorTerminalBody(input, ["rows", "cols"]);
    if (typeof rows !== "number" || typeof cols !== "number" || !Number.isInteger(rows) || !Number.isInteger(cols) || rows < 1 || rows > 1000 || cols < 1 || cols > 1000) refused("invalid_request", 400);
    const { viewer } = this.controller(identity, viewerToken, controllerToken);
    if (!this.terminal.resize(identity.serviceId, viewer.sessionId, viewer.controller!.reservation, rows, cols).ok) refused("dependency_blocked", 422);
    return { serviceId: identity.serviceId, resized: true, rows, cols };
  }
  disable(identity: OperatorTerminalIdentity, token: string | null) {
    const { viewer } = this.viewer(identity, token);
    this.release(viewer);
    delete viewer.preview;
    return { serviceId: identity.serviceId, readOnly: true };
  }
  detach(identity: OperatorTerminalIdentity, token: string | null) {
    const { viewer } = this.viewer(identity, token);
    this.release(viewer);
    this.viewers.delete(digest(token!).toString("hex"));
    return { serviceId: identity.serviceId, detached: true };
  }
}


interface OperatorTerminalRoute {
  request: IncomingMessage;
  url: URL;
  service: DiscoveredService;
  canonicalServicesRoot: string;
  identity: OperatorTerminalIdentity;
  identityOptions: McpHttpIdentityOptions;
  leases: OperatorTerminalLeases;
  inputAllowed: boolean;
  requestLocal: boolean;
  readBody: (options: { maxBytes: number; rejectDuplicateKeys: boolean }) => Promise<unknown>;
  audit: (action: string, metadata: { byteLength?: number; rows?: number; cols?: number }) => Promise<void>;
}

function terminalHeader(request: IncomingMessage, name: string): string | null {
  let count = 0;
  for (let index = 0; index < request.rawHeaders.length; index += 2) {
    if (request.rawHeaders[index]?.toLowerCase() === name) count += 1;
  }
  const value = request.headers[name];
  if (count > 1 || Array.isArray(value)) refused("invalid_request", 400);
  return value ?? null;
}

/** Dispatch only after Core has authenticated and authorized the trusted actor.
 * Transport and current declaration are rechecked here before transient grants. */
export async function dispatchOperatorTerminalRoute(options: OperatorTerminalRoute): Promise<unknown> {
  const { request, url, service, identity, leases } = options;
  if (!options.requestLocal || !isLoopbackAddress(request.socket.remoteAddress)) refused("permission_denied", 403);
  assertMcpHostAllowed(request, options.identityOptions);
  assertMcpOriginAllowed(request, options.identityOptions);
  if (identity.serviceId !== service.manifest.id) refused("binding_stale", 409);
  const segments = url.pathname.split("/").filter(Boolean);
  if (segments.length < 6 || segments[5] !== "terminal") refused("invalid_request", 400);
  const operation = segments.slice(6).join("/");
  const viewerToken = terminalHeader(request, OPERATOR_TERMINAL_VIEWER_HEADER);
  const controllerToken = terminalHeader(request, OPERATOR_TERMINAL_CONTROLLER_HEADER);
  let sourceRevision = "";
  const source = async () => {
    try {
      const admittedRoot = path.join(options.canonicalServicesRoot, identity.serviceId);
      if (path.dirname(admittedRoot) !== options.canonicalServicesRoot || path.basename(service.serviceRoot) !== identity.serviceId || await realpath(path.dirname(service.serviceRoot)) !== options.canonicalServicesRoot) refused("binding_stale", 409);
      const directory = await lstat(admittedRoot);
      if (!directory.isDirectory() || directory.isSymbolicLink() || await realpath(admittedRoot) !== admittedRoot || await realpath(options.canonicalServicesRoot) !== options.canonicalServicesRoot) refused("binding_stale", 409);
      const manifestPath = path.join(admittedRoot, "service.json");
      const before = await lstat(manifestPath);
      if (!before.isFile() || before.isSymbolicLink()) refused("binding_stale", 409);
      const handle = await open(manifestPath, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
      let manifest;
      try {
        const held = await handle.stat();
        if (!held.isFile() || held.dev !== before.dev || held.ino !== before.ino) refused("binding_stale", 409);
        manifest = validateServiceManifest(JSON.parse(await handle.readFile("utf8")), manifestPath);
        const after = await lstat(manifestPath);
        const currentDirectory = await lstat(admittedRoot);
        if (!after.isFile() || after.isSymbolicLink() || after.dev !== held.dev || after.ino !== held.ino ||
            currentDirectory.dev !== directory.dev || currentDirectory.ino !== directory.ino || currentDirectory.isSymbolicLink() || await realpath(admittedRoot) !== admittedRoot) refused("binding_stale", 409);
      } finally { await handle.close(); }
      if (manifest.id !== identity.serviceId) refused("binding_stale", 409);
      const revision = createHash("sha256").update(JSON.stringify({ root: admittedRoot, directory: `${directory.dev}:${directory.ino}`, manifest })).digest("hex");
      leases.assertServiceRoot(identity, admittedRoot, `${directory.dev}:${directory.ino}`);
      sourceRevision = revision;
      leases.reconcileDefinition(identity.serviceId, revision);
      return manifest;
    } catch (error) {
      leases.revokeControl(identity.serviceId);
      if (error instanceof ApiError) throw error;
      refused("source_unavailable", 503);
    }
  };
  const configuredSource = async (input: boolean) => {
    const manifest = await source();
    if (manifest.terminal?.enabled !== true) refused(input ? "permission_denied" : "unsupported_capability", input ? 403 : 422);
    if (input && (!options.inputAllowed || manifest.terminal.readOnly === true)) refused("permission_denied", 403);
    return manifest;
  };
  if (request.method === "GET") {
    if (request.headers["transfer-encoding"] || Number(request.headers["content-length"] ?? 0) !== 0) refused("invalid_request", 400);
    const manifest = await source();
    if (operation === "") {
      if (url.searchParams.size) refused("invalid_request", 400);
      const metadata = leases.metadata(identity);
      const configured = manifest.terminal?.enabled === true;
      const available = configured && metadata.availability.available;
      return { ...metadata, availability: { supported: configured, available,
        reasonCode: available ? null : configured ? "dependency_blocked" : "unsupported_capability" },
        inputAllowed: options.inputAllowed && configured && manifest.terminal?.readOnly !== true && metadata.inputAllowed };
    }
    if (operation === "output") {
      if (manifest.terminal?.enabled !== true) refused("unsupported_capability", 422);
      return leases.output(identity, viewerToken, operatorTerminalCursor(url.searchParams));
    }
    refused("invalid_request", 400);
  }
  if (request.method !== "POST" || url.searchParams.size || !["attach", "input/preview", "input/enable", "input", "resize", "input/disable", "detach"].includes(operation)) refused("invalid_request", 400);
  const contentType = request.headers["content-type"];
  if (typeof contentType !== "string" || contentType.split(";", 1)[0]!.trim().toLowerCase() !== "application/json") refused("invalid_request", 400);
  let body: unknown;
  try { body = await options.readBody({ maxBytes: 65_536, rejectDuplicateKeys: true }); }
  catch (error) {
    if (error instanceof ApiError && error.code === "payload_too_large") refused("limit_exceeded", 400);
    throw error;
  }
  const manifest = await source();
  const control = ["input/preview", "input/enable", "input", "resize"].includes(operation);
  if (control && (!options.inputAllowed || manifest.terminal?.enabled !== true || manifest.terminal.readOnly === true)) refused("permission_denied", 403);
  if (["attach", "input/preview", "input/disable", "detach"].includes(operation)) operatorTerminalBody(body, []);
  if (operation === "attach") {
    if (manifest.terminal?.enabled !== true) refused("unsupported_capability", 422);
    await options.audit("attach_requested", {});
    await configuredSource(false);
    const attachment = leases.attach(identity);
    leases.reconcileDefinition(identity.serviceId, sourceRevision);
    return attachment;
  }
  if (operation === "input/preview") return leases.preview(identity, viewerToken);
  if (operation === "input/enable") {
    leases.assertEnable(identity, viewerToken, body);
    await options.audit("input_enable_requested", {});
    await configuredSource(true);
    return leases.enable(identity, viewerToken, body);
  }
  if (operation === "input") {
    const bytes = operatorTerminalInput(body);
    leases.assertController(identity, viewerToken, controllerToken);
    await options.audit("input_requested", { byteLength: bytes.byteLength });
    await configuredSource(true);
    return leases.input(identity, viewerToken, controllerToken, body);
  }
  if (operation === "resize") {
    const value = operatorTerminalBody(body, ["rows", "cols"]);
    if (typeof value.rows !== "number" || typeof value.cols !== "number" || !Number.isInteger(value.rows) || !Number.isInteger(value.cols) || value.rows < 1 || value.rows > 1000 || value.cols < 1 || value.cols > 1000) refused("invalid_request", 400);
    leases.assertController(identity, viewerToken, controllerToken);
    await options.audit("resize_requested", { rows: value.rows, cols: value.cols });
    await configuredSource(true);
    return leases.resize(identity, viewerToken, controllerToken, body);
  }
  if (operation === "input/disable") return leases.disable(identity, viewerToken);
  return leases.detach(identity, viewerToken);
}
