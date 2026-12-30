import { execFile as execFileCallback } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile, readdir, readlink } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { projectWindowsTreeInspectionMetadata, windowsNativeInspectionFailure } from "./windows-tree-inspection-diagnostics.js";
import {
  isProcessControlDeadlineError,
  type ProcessControlCommandPhase,
  remainingProcessControlMs,
  runProcessControlCommand,
  withProcessControlDeadline,
} from "./deadline.js";

const execFileAsync = promisify(execFileCallback);
const WINDOWS_PROCESS_INSPECTION_TIMEOUT_MS = 15_000;
const WINDOWS_PROCESS_TREE_INSPECTION_RETRY_MAX_DELAY_MS = 250;
let windowsCurrentProcessInspectionPromise: Promise<ProcessInspection> | null =
  null;
let windowsNativeTreeSnapshotTail: Promise<void> = Promise.resolve();

export interface ProcessFingerprint {
  pid: number;
  createdAt: string;
  executablePath: string;
  commandHash: string;
}

export type ProcessInspection =
  | { status: "running"; identity: ProcessFingerprint }
  | { status: "not_running"; reason: string }
  | { status: "unknown"; reason: string };

export type ProcessIdentityClassification =
  | "owned"
  | "not_running"
  | "identity_mismatch"
  | "unknown_owner";

export interface ProcessInspectorDependencies {
  platform?: NodeJS.Platform;
  readFile?: (
    filePath: string,
    encoding?: BufferEncoding,
  ) => Promise<string | Buffer>;
  readlink?: (filePath: string) => Promise<string>;
  deadlineMs?: number;
  signal?: AbortSignal;
  windowsSystemRoot?: string;
  runCommand?: (
    command: string,
    args: string[],
    options?: {
      deadlineMs?: number;
      signal?: AbortSignal;
      onPhase?: (phase: ProcessControlCommandPhase) => void;
    },
  ) => Promise<{ stdout: string }>;
  onWindowsNativeProcessInspectorPhase?: (
    phase: ProcessControlCommandPhase | "result_completed",
  ) => void;
}

function normalizeCommandLine(commandLine: string | readonly string[]): string {
  const value =
    typeof commandLine === "string" ? commandLine : commandLine.join(" ");
  return value.replace(/\s+/g, " ").trim();
}

export function hashProcessCommandLine(
  commandLine: string | readonly string[],
): string {
  return createHash("sha256")
    .update(normalizeCommandLine(commandLine))
    .digest("hex");
}

function normalizeExecutablePath(
  value: string,
  platform: NodeJS.Platform = process.platform,
): string {
  const normalized =
    platform === "win32"
      ? path.win32.normalize(value.trim())
      : path.normalize(value.trim());
  return platform === "win32" ? normalized.toLowerCase() : normalized;
}

function isMissingProcessError(error: unknown): boolean {
  const code = (error as NodeJS.ErrnoException)?.code;
  return code === "ENOENT" || code === "ESRCH";
}

function errorReason(error: unknown): string {
  const code = (error as NodeJS.ErrnoException)?.code;
  if (typeof code === "string" && code) {
    return code.toLowerCase();
  }
  return error instanceof Error ? error.message : String(error);
}

function parseLinuxStartTicks(stat: string): number | null {
  const commandEnd = stat.lastIndexOf(")");
  if (commandEnd < 0) {
    return null;
  }

  const fieldsAfterCommand = stat
    .slice(commandEnd + 2)
    .trim()
    .split(/\s+/);
  const startTicks = Number(fieldsAfterCommand[19]);
  return Number.isFinite(startTicks) && startTicks >= 0 ? startTicks : null;
}

function parseLinuxBootTime(procStat: string): number | null {
  const match = procStat.match(/^btime\s+(\d+)$/m);
  if (!match) {
    return null;
  }
  const seconds = Number(match[1]);
  return Number.isFinite(seconds) && seconds > 0 ? seconds : null;
}

async function inspectLinuxProcess(
  pid: number,
  processPath: string,
  dependencies: Required<
    Pick<ProcessInspectorDependencies, "readFile" | "readlink" | "runCommand">
  >,
): Promise<ProcessInspection> {
  try {
    const [statValue, commandValue, procStatValue, executableLink] =
      await Promise.all([
        dependencies.readFile(`${processPath}/stat`, "utf8"),
        dependencies.readFile(`${processPath}/cmdline`),
        dependencies.readFile("/proc/stat", "utf8"),
        dependencies.readlink(`${processPath}/exe`).catch(() => null),
      ]);
    const stat = String(statValue);
    const procStat = String(procStatValue);
    const commandBuffer = Buffer.isBuffer(commandValue)
      ? commandValue
      : Buffer.from(commandValue);
    const commandParts = commandBuffer
      .toString("utf8")
      .split("\0")
      .filter((entry) => entry.length > 0);
    const commandEnd = stat.lastIndexOf(")");
    const fieldsAfterCommand =
      commandEnd >= 0
        ? stat
            .slice(commandEnd + 2)
            .trim()
            .split(/\s+/)
        : [];
    if (fieldsAfterCommand[0] === "Z") {
      return { status: "not_running", reason: "process_is_zombie" };
    }
    const executablePath = executableLink?.trim() || commandParts[0] || "";
    const startTicks = parseLinuxStartTicks(stat);
    const bootTimeSeconds = parseLinuxBootTime(procStat);

    if (
      commandParts.length === 0 ||
      startTicks === null ||
      bootTimeSeconds === null ||
      !executablePath
    ) {
      return { status: "unknown", reason: "linux_process_evidence_incomplete" };
    }

    let clockTicks = 100;
    try {
      const result = await dependencies.runCommand("getconf", ["CLK_TCK"]);
      const parsed = Number(result.stdout.trim());
      if (Number.isFinite(parsed) && parsed > 0) {
        clockTicks = parsed;
      }
    } catch {
      // POSIX systems conventionally use 100 when getconf is unavailable.
    }

    const createdAt = new Date(
      (bootTimeSeconds + startTicks / clockTicks) * 1000,
    ).toISOString();
    return {
      status: "running",
      identity: {
        pid,
        createdAt,
        executablePath: path.normalize(executablePath),
        commandHash: hashProcessCommandLine(commandParts),
      },
    };
  } catch (error) {
    if (isMissingProcessError(error)) {
      return { status: "not_running", reason: "process_not_running" };
    }

    try {
      const [started, executable, command] = await Promise.all([
        dependencies.runCommand("ps", ["-p", String(pid), "-o", "lstart="]),
        dependencies.runCommand("ps", ["-p", String(pid), "-o", "exe="]),
        dependencies.runCommand("ps", ["-p", String(pid), "-o", "args="]),
      ]);
      const createdAt = new Date(started.stdout.trim());
      const executablePath = executable.stdout.trim();
      const commandLine = command.stdout.trim();
      if (
        !Number.isFinite(createdAt.getTime()) ||
        !executablePath ||
        !commandLine
      ) {
        return {
          status: "unknown",
          reason: "linux_ps_process_evidence_incomplete",
        };
      }
      return {
        status: "running",
        identity: {
          pid,
          createdAt: createdAt.toISOString(),
          executablePath: path.normalize(executablePath),
          commandHash: hashProcessCommandLine(commandLine),
        },
      };
    } catch (fallbackError) {
      const exitCode = (fallbackError as { code?: unknown })?.code;
      return exitCode === 1 || isMissingProcessError(fallbackError)
        ? { status: "not_running", reason: "process_not_running" }
        : {
            status: "unknown",
            reason: `linux_process_inspection_failed:${errorReason(error)};ps:${errorReason(fallbackError)}`,
          };
    }
  }
}

function parseNamespacePids(status: string): number[] {
  const match = status.match(/^NSpid:\s+([\d\s]+)$/m);
  return match
    ? match[1].trim().split(/\s+/).map(Number).filter(Number.isFinite)
    : [];
}

type LinuxProcessPathResolution =
  | { status: "resolved"; path: string }
  | { status: "not_running"; reason: string }
  | { status: "unknown"; reason: string };

async function resolveLinuxProcessPath(
  pid: number,
): Promise<LinuxProcessPathResolution> {
  if (pid === process.pid) {
    return { status: "resolved", path: "/proc/self" };
  }

  try {
    const selfStatus = await readFile("/proc/self/status", "utf8");
    const selfNamespacePids = parseNamespacePids(selfStatus);
    if (selfNamespacePids.length <= 1) {
      return { status: "resolved", path: `/proc/${pid}` };
    }

    const currentPidNamespace = await readlink("/proc/self/ns/pid");
    const candidates: string[] = [];
    // Avoid implicit lstat during Dirent conversion of a disappearing PID.
    for (const entry of await readdir("/proc")) {
      if (!/^\d+$/.test(entry)) {
        continue;
      }
      const candidatePath = `/proc/${entry}`;
      try {
        const [status, pidNamespace] = await Promise.all([
          readFile(`${candidatePath}/status`, "utf8"),
          readlink(`${candidatePath}/ns/pid`),
        ]);
        const namespacePids = parseNamespacePids(status);
        if (
          namespacePids.at(-1) === pid &&
          pidNamespace === currentPidNamespace
        ) {
          candidates.push(candidatePath);
        }
      } catch {
        // Processes may exit or deny inspection during the bounded scan.
      }
    }
    if (candidates.length === 1) {
      return { status: "resolved", path: candidates[0] };
    }
    if (candidates.length > 1) {
      return { status: "unknown", reason: "linux_namespaced_pid_ambiguous" };
    }

    try {
      process.kill(pid, 0);
      return { status: "unknown", reason: "linux_namespaced_pid_unresolved" };
    } catch (error) {
      return (error as NodeJS.ErrnoException).code === "ESRCH"
        ? { status: "not_running", reason: "process_not_running" }
        : {
            status: "unknown",
            reason: `linux_namespaced_pid_probe_failed:${errorReason(error)}`,
          };
    }
  } catch {
    return { status: "resolved", path: `/proc/${pid}` };
  }
}

interface WindowsProcessJson {
  Status?: unknown;
  ProcessId?: unknown;
  ParentProcessId?: unknown;
  CreationDate?: unknown;
  ExecutablePath?: unknown;
  CommandLine?: unknown;
}

interface WindowsProcessTreeJson {
  Status?: unknown;
  RootStatus?: unknown;
  Processes?: unknown;
}

interface ParsedWindowsCommandPartialCopyReceipt {
  heldHandleState: "still_active_or_259" | "exit_query_failed";
  architectureRelation: "same" | "cross" | "unknown";
}

function parseWindowsCommandPartialCopyReceipt(value: unknown): ParsedWindowsCommandPartialCopyReceipt | null {
  if (typeof value !== "string") return null;
  // Console.WriteLine appends one platform newline to the native helper's
  // canonical receipt. Remove that one boundary only; the exact matcher below
  // still rejects embedded whitespace, extra lines, and expanded objects.
  const receiptLine = value.endsWith("\r\n")
    ? value.slice(0, -2)
    : value.endsWith("\n")
      ? value.slice(0, -1)
      : value;
  // The native helper emits this canonical two-key object. Matching the whole
  // string rejects duplicate JSON keys before JSON.parse could collapse them.
  const receipt = /^\{"CommandQueryHeldHandleState":"(still_active_or_259|exit_query_failed)","CommandQueryArchitectureRelation":"(same|cross|unknown)"\}$/u.exec(receiptLine);
  return receipt
    ? { heldHandleState: receipt[1] as ParsedWindowsCommandPartialCopyReceipt["heldHandleState"], architectureRelation: receipt[2] as ParsedWindowsCommandPartialCopyReceipt["architectureRelation"] }
    : null;
}

export interface WindowsProcessTreeInspection {
  rootStatus: "owned" | "exited";
  members: ProcessFingerprint[];
  verifiedMembersOnly?: boolean;
  excludedMemberPids?: number[];
}

function parseWindowsProcessJson(
  stdout: string,
  pid: number,
): ProcessInspection {
  if (!stdout.trim()) {
    return { status: "unknown", reason: "windows_process_output_missing" };
  }

  try {
    const value = JSON.parse(stdout) as WindowsProcessJson;
    if (value.Status === "not_running") {
      return { status: "not_running", reason: "process_not_running" };
    }
    if (
      value.Status !== "running" ||
      Number(value.ProcessId) !== pid ||
      typeof value.CreationDate !== "string" ||
      !Number.isFinite(Date.parse(value.CreationDate)) ||
      typeof value.ExecutablePath !== "string" ||
      !value.ExecutablePath.trim() ||
      typeof value.CommandLine !== "string" ||
      !value.CommandLine.trim()
    ) {
      return {
        status: "unknown",
        reason: "windows_process_evidence_incomplete",
      };
    }

    return {
      status: "running",
      identity: {
        pid,
        createdAt: new Date(value.CreationDate).toISOString(),
        executablePath: path.win32.normalize(value.ExecutablePath),
        commandHash: hashProcessCommandLine(value.CommandLine),
      },
    };
  } catch {
    return { status: "unknown", reason: "windows_process_output_invalid" };
  }
}

const WINDOWS_NATIVE_PROCESS_INSPECTOR_PATH = fileURLToPath(
  new URL("./windows-process-inspector.exe", import.meta.url),
);

export async function classifyWindowsProcessIdentityFast(
  expected: ProcessFingerprint,
  dependencies: Pick<
    ProcessInspectorDependencies,
    "deadlineMs" | "signal" | "runCommand" | "windowsSystemRoot"
  > = {},
): Promise<ProcessIdentityClassification> {
  if (!Number.isInteger(expected.pid) || expected.pid <= 0) {
    return "not_running";
  }
  const inspection = await inspectWindowsProcess(
    expected.pid,
    dependencies.runCommand,
    dependencies,
  );
  return classifyProcessIdentity(expected, inspection, "win32");
}

async function runWindowsNativeProcessInspector(
  pid: number,
  includeDescendants: boolean,
  runCommand: ProcessInspectorDependencies["runCommand"],
  options: Pick<
    ProcessInspectorDependencies,
    "deadlineMs" | "signal" | "windowsSystemRoot" | "onWindowsNativeProcessInspectorPhase"
  >,
): Promise<{ exitCode: number | null; stdout: string }> {
  let stdioClosed = false;
  const result = await runProcessControlCommand(
    WINDOWS_NATIVE_PROCESS_INSPECTOR_PATH,
    [String(pid), ...(includeDescendants ? ["--include-descendants"] : [])],
    {
      captureOutput: true,
      deadlineMs: options.deadlineMs,
      signal: options.signal,
      onPhase: (phase) => {
        if (phase === "stdio_closed") stdioClosed = true;
        options.onWindowsNativeProcessInspectorPhase?.(phase);
      },
      runner: runCommand
        ? async (executable, args, helperOptions) => ({
            exitCode: 0,
            ...(await runCommand(executable, args, {
              deadlineMs: options.deadlineMs,
              signal: helperOptions.signal,
              onPhase: helperOptions.onPhase,
            })),
          })
        : undefined,
    },
  );
  if (stdioClosed) {
    options.onWindowsNativeProcessInspectorPhase?.("result_completed");
  }
  return result;
}

async function inspectWindowsProcessOnce(
  pid: number,
  runCommand: ProcessInspectorDependencies["runCommand"],
  options: Pick<
    ProcessInspectorDependencies,
    "deadlineMs" | "signal" | "windowsSystemRoot" | "onWindowsNativeProcessInspectorPhase"
  >,
): Promise<ProcessInspection> {
  try {
    const result = await runWindowsNativeProcessInspector(
      pid,
      false,
      runCommand,
      options,
    );
    return result.exitCode === 0
      ? parseWindowsProcessJson(result.stdout, pid)
      : { status: "unknown", reason: "windows_process_helper_failed" };
  } catch (error) {
    if (isProcessControlDeadlineError(error)) {
      throw error;
    }
    return {
      status: "unknown",
      reason: `windows_process_inspection_failed:${errorReason(error)}`,
    };
  }
}

async function inspectWindowsProcess(
  pid: number,
  runCommand: ProcessInspectorDependencies["runCommand"],
  options: Pick<
    ProcessInspectorDependencies,
    "deadlineMs" | "signal" | "windowsSystemRoot"
  >,
): Promise<ProcessInspection> {
  // Direct enrollment and rehydration use this single-process path rather than
  // the serialized tree path. Preserve the same closed timing projection when
  // its helper reaches the caller-owned deadline, so attributable evidence
  // does not rely on reproducing the failure through a tree inspection.
  let inspectionPhase = "native_snapshot";
  let attempts = 0;
  let retries = 0;
  let nativeMs = 0;
  let activeNativeAt: number | null = null;
  const attachDeadlineDiagnostics = (error: unknown) => {
    if (!error || typeof error !== "object") return;
    try {
      Object.defineProperty(error, "windowsTreeInspection", {
        value: Object.freeze(projectWindowsTreeInspectionMetadata({
          windowsTreeInspectionPhase: inspectionPhase,
          windowsTreeInspectionAttempts: Math.min(1000, attempts),
          windowsTreeInspectionRetries: Math.min(1000, retries),
          windowsTreeInspectionQueueMs: 0,
          windowsTreeInspectionNativeMs: Math.min(
            600000,
            Math.round(nativeMs + (activeNativeAt === null ? 0 : performance.now() - activeNativeAt)),
          ),
          windowsTreeInspectionLastRetry: null,
        })),
        configurable: true,
      });
    } catch {
      // Attribution must never replace the original fail-closed error.
    }
  };
  let last: ProcessInspection = {
    status: "unknown",
    reason: "windows_process_inspection_not_attempted",
  };
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    attempts += 1;
    activeNativeAt = performance.now();
    try {
      last = await inspectWindowsProcessOnce(pid, runCommand, options);
    } catch (error) {
      attachDeadlineDiagnostics(error);
      throw error;
    } finally {
      nativeMs += performance.now() - activeNativeAt;
      activeNativeAt = null;
    }
    if (last.status !== "unknown") {
      return last;
    }
    if (attempt < 3) {
      if (options.signal?.aborted) {
        return last;
      }
      if (
        options.deadlineMs !== undefined &&
        remainingProcessControlMs(options.deadlineMs) <= 25
      ) {
        return last;
      }
      inspectionPhase = "retry_delay";
      retries += 1;
      await new Promise((resolve) => setTimeout(resolve, 20));
      inspectionPhase = "native_snapshot";
    }
  }
  return last;
}

type WindowsTreeAncestryEvidence = {
  parentBirthRelation: "parent_before_root" | "parent_at_or_after_root";
  childBirthRelation: "child_before_root";
  rootFingerprintMatch: boolean;
  depthBucket: "one" | "two_to_four" | "five_plus";
};

function invalidWindowsTreeAncestry(
  reason: string,
  ancestry?: WindowsTreeAncestryEvidence,
): Error {
  return Object.assign(new Error("Native Windows process-tree ancestry was invalid."), {
    windowsNativeInspectionFailure: reason,
    ...(ancestry ? { windowsTreeInspectionAncestry: Object.freeze(ancestry) } : {}),
  });
}

async function inspectWindowsProcessTreeOnce(
  expectedRoot: ProcessFingerprint,
  dependencies: Pick<
    ProcessInspectorDependencies,
    "deadlineMs" | "signal" | "runCommand" | "windowsSystemRoot" | "onWindowsNativeProcessInspectorPhase"
  > = {},
): Promise<WindowsProcessTreeInspection> {
  if (!Number.isInteger(expectedRoot.pid) || expectedRoot.pid <= 0) {
    return { rootStatus: "exited", members: [] };
  }
  const result = await runWindowsNativeProcessInspector(
    expectedRoot.pid,
    true,
    dependencies.runCommand,
    {
      ...dependencies,
      deadlineMs:
        dependencies.deadlineMs ??
        Date.now() + WINDOWS_PROCESS_INSPECTION_TIMEOUT_MS,
    },
  );
  if (result.exitCode !== 0 || !result.stdout.trim()) {
    const error = new Error("Native Windows process-tree inspection failed.");
    const nativeFailure = windowsNativeInspectionFailure(result.exitCode);
    Object.defineProperty(error, "windowsNativeInspectionFailure", {
      value: nativeFailure,
    });
    if (nativeFailure === "root_command_partial_copy" || nativeFailure === "descendant_command_partial_copy") {
      const receipt = parseWindowsCommandPartialCopyReceipt(result.stdout);
      if (receipt) Object.defineProperty(error, "windowsCommandPartialCopyReceipt", { value: receipt });
    }
    throw error;
  }

  let payload: WindowsProcessTreeJson;
  try {
    payload = JSON.parse(result.stdout) as WindowsProcessTreeJson;
  } catch {
    throw new Error("Native Windows process-tree evidence was malformed.");
  }
  if (
    payload.Status !== "tree" ||
    (payload.RootStatus !== "running" &&
      payload.RootStatus !== "not_running") ||
    !Array.isArray(payload.Processes)
  ) {
    throw new Error("Native Windows process-tree evidence was incomplete.");
  }

  const rows: Array<{
    identity: ProcessFingerprint;
    parentPid: number | null;
  }> = [];
  const seen = new Set<number>();
  for (const value of payload.Processes) {
    if (!value || typeof value !== "object") {
      throw new Error("Native Windows process-tree evidence was incomplete.");
    }
    const pid = Number((value as WindowsProcessJson).ProcessId);
    if (!Number.isInteger(pid) || pid <= 0 || seen.has(pid)) {
      throw new Error("Native Windows process-tree evidence was incomplete.");
    }
    const inspection = parseWindowsProcessJson(JSON.stringify(value), pid);
    if (inspection.status !== "running") {
      throw new Error("Native Windows process-tree evidence was incomplete.");
    }
    const parentPid =
      pid === expectedRoot.pid
        ? null
        : Number((value as WindowsProcessJson).ParentProcessId);
    if (
      pid !== expectedRoot.pid &&
      (parentPid === null ||
        !Number.isInteger(parentPid) ||
        parentPid <= 0 ||
        parentPid === pid)
    ) {
      throw invalidWindowsTreeAncestry("ancestry_invalid_parent");
    }
    seen.add(pid);
    rows.push({ identity: inspection.identity, parentPid });
  }

  const byPid = new Map(rows.map((row) => [row.identity.pid, row]));
  const root = byPid.get(expectedRoot.pid)?.identity;
  const rootIdentityOwned =
    payload.RootStatus === "running" &&
    root !== undefined &&
    classifyProcessIdentity(
      expectedRoot,
      { status: "running", identity: root },
      "win32",
    ) === "owned";
  if (payload.RootStatus === "running" && !rootIdentityOwned) {
    throw new Error("Native Windows process-tree root identity changed.");
  }
  if (payload.RootStatus === "not_running" && root) {
    throw new Error(
      "Native Windows process-tree root evidence was inconsistent.",
    );
  }

  const rootCreatedAtMs = Date.parse(expectedRoot.createdAt);
  if (!Number.isFinite(rootCreatedAtMs)) {
    throw new Error("Native Windows process-tree root identity changed.");
  }
  const ancestryPaths = new Map<number, Array<typeof rows[number]>>();
  for (const row of rows) {
    if (row.identity.pid === expectedRoot.pid) {
      continue;
    }
    const path = [row];
    const visited = new Set<number>([row.identity.pid]);
    let current = row;
    while (current.parentPid !== expectedRoot.pid) {
      if (current.parentPid === null || visited.has(current.parentPid)) {
        throw invalidWindowsTreeAncestry("ancestry_cycle");
      }
      visited.add(current.parentPid);
      const parent = byPid.get(current.parentPid);
      if (!parent) {
        throw invalidWindowsTreeAncestry("ancestry_missing_parent");
      }
      path.push(parent);
      current = parent;
    }
    ancestryPaths.set(row.identity.pid, path);
  }

  const excludedBranchRoots = new Set<number>();
  const staleNumericParentChildren = new Set<number>();
  let hasPreRootCandidate = false;
  for (const [pid, path] of ancestryPaths) {
    // A pre-root process can be unrelated only across a fully inspected direct
    // root edge or one direct child edge. Anything deeper remains ambiguous.
    const candidateCreatedAtMs = Date.parse(byPid.get(pid)!.identity.createdAt);
    hasPreRootCandidate ||= candidateCreatedAtMs < rootCreatedAtMs;
    if (
      rootIdentityOwned &&
      candidateCreatedAtMs < rootCreatedAtMs &&
      path.length === 1
    ) {
      excludedBranchRoots.add(pid);
    }
    let child = byPid.get(pid)!;
    for (let ancestryDepth = 1; ancestryDepth < path.length; ancestryDepth += 1) {
      const parent = path[ancestryDepth];
      const childCreatedAtMs = Date.parse(child.identity.createdAt);
      const parentCreatedAtMs = Date.parse(parent.identity.createdAt);
      // A complete snapshot with a held, matching root can prove that this
      // numeric parent edge is stale at any depth: the alleged child existed
      // before both the root and its reported post-root parent. It cannot be
      // a descendant of that parent, so exclude only this branch and retain
      // the verified-members-only control boundary.
      if (
        rootIdentityOwned &&
        childCreatedAtMs < rootCreatedAtMs &&
        parentCreatedAtMs >= rootCreatedAtMs &&
        childCreatedAtMs < parentCreatedAtMs
      ) {
        excludedBranchRoots.add(child.identity.pid);
        staleNumericParentChildren.add(child.identity.pid);
      }
      child = parent;
    }
  }
  const unrelatedLifetime = new Set<number>();
  for (const [pid, path] of ancestryPaths) {
    if (path.some((entry) => excludedBranchRoots.has(entry.identity.pid))) {
      unrelatedLifetime.add(pid);
    }
  }

  for (const row of rows) {
    if (row.identity.pid === expectedRoot.pid) continue;
    const path = ancestryPaths.get(row.identity.pid)!;
    let current = row;
    for (let ancestryDepth = 1; ancestryDepth < path.length; ancestryDepth += 1) {
      const parent = path[ancestryDepth];
      const childCreatedAtMs = Date.parse(current.identity.createdAt);
      const parentCreatedAtMs = Date.parse(parent.identity.createdAt);
      if (staleNumericParentChildren.has(current.identity.pid)) {
        current = parent;
        continue;
      }
      if (childCreatedAtMs < parentCreatedAtMs) {
        const childBeforeRoot = childCreatedAtMs < rootCreatedAtMs;
        const parentBeforeRoot = parentCreatedAtMs < rootCreatedAtMs;
        throw invalidWindowsTreeAncestry(
          childBeforeRoot || parentBeforeRoot
            ? "ancestry_predates_parent_before_root"
            : "ancestry_predates_parent_within_root",
          childBeforeRoot || parentBeforeRoot
            ? {
                parentBirthRelation: parentBeforeRoot
                  ? "parent_before_root"
                  : "parent_at_or_after_root",
                childBirthRelation: "child_before_root",
                rootFingerprintMatch: rootIdentityOwned,
                depthBucket: ancestryDepth === 1
                  ? "one"
                  : ancestryDepth <= 4 ? "two_to_four" : "five_plus",
              }
            : undefined,
        );
      }
      current = parent;
    }
  }
  if (hasPreRootCandidate && !rootIdentityOwned) {
    throw invalidWindowsTreeAncestry("ancestry_predates_root");
  }

  const members = rows
    .filter((row) => !unrelatedLifetime.has(row.identity.pid))
    .map((row) => row.identity);
  return {
    rootStatus: payload.RootStatus === "running" ? "owned" : "exited",
    ...(unrelatedLifetime.size > 0 ? {
      verifiedMembersOnly: true,
      excludedMemberPids: [...unrelatedLifetime],
    } : {}),
    members: [
      ...members.filter((member) => member.pid !== expectedRoot.pid).reverse(),
      ...(root ? [root] : []),
    ],
  };
}

function windowsTreeSnapshotErrorMessage(error: unknown): string | null {
  try {
    if (!(error instanceof Error)) return null;
    const message: unknown = error.message;
    return typeof message === "string" ? message : null;
  } catch {
    // Classification is observation too; preserve an unreadable primary error.
    return null;
  }
}

function isRetryableWindowsTreeSnapshotError(message: string | null): boolean {
  if (message === null) return false;
  return new Set([
    "Native Windows process-tree inspection failed.",
    "Native Windows process-tree evidence was malformed.",
    "Native Windows process-tree evidence was incomplete.",
    "Native Windows process-tree ancestry was invalid.",
    "Native Windows process-tree root evidence was inconsistent.",
  ]).has(message);
}

async function serializeWindowsNativeTreeSnapshot<T>(
  operation: (signal: AbortSignal) => Promise<T>,
  options: Pick<ProcessInspectorDependencies, "deadlineMs" | "signal">,
): Promise<T> {
  const prior = windowsNativeTreeSnapshotTail;
  let release!: () => void;
  const turn = new Promise<void>((resolve) => {
    release = resolve;
  });
  windowsNativeTreeSnapshotTail = prior.catch(() => undefined).then(() => turn);

  try {
    return await withProcessControlDeadline(async (signal) => {
      await prior.catch(() => undefined);
      signal.throwIfAborted();
      return await operation(signal);
    }, options);
  } finally {
    release();
  }
}

type WindowsNativeSnapshotProgress = {
  startedAt: number;
  spawnedAt: number | null;
  exitedAt: number | null;
  stdioClosedAt: number | null;
  resultCompletedAt: number | null;
};

function windowsNativeSnapshotProgressMetadata(
  progress: WindowsNativeSnapshotProgress | null,
): Record<string, boolean | number | null> {
  if (!progress) {
    return {
      windowsTreeInspectionNativeHelperSpawned: false,
      windowsTreeInspectionNativeHelperExited: false,
      windowsTreeInspectionNativeHelperStdioClosed: false,
      windowsTreeInspectionNativeResultCompleted: false,
      windowsTreeInspectionNativeSpawnWaitMs: null,
      windowsTreeInspectionNativeWorkMs: null,
      windowsTreeInspectionNativeStdioCloseMs: null,
      windowsTreeInspectionNativeResultCompletionMs: null,
    };
  }
  const now = performance.now();
  const elapsed = (from: number, to: number | null) => Math.max(0, Math.round((to ?? now) - from));
  return {
    windowsTreeInspectionNativeHelperSpawned: progress.spawnedAt !== null,
    windowsTreeInspectionNativeHelperExited: progress.exitedAt !== null,
    windowsTreeInspectionNativeHelperStdioClosed: progress.stdioClosedAt !== null,
    windowsTreeInspectionNativeResultCompleted: progress.resultCompletedAt !== null,
    windowsTreeInspectionNativeSpawnWaitMs: elapsed(progress.startedAt, progress.spawnedAt),
    windowsTreeInspectionNativeWorkMs: progress.spawnedAt === null
      ? null
      : elapsed(progress.spawnedAt, progress.exitedAt),
    windowsTreeInspectionNativeStdioCloseMs: progress.exitedAt === null
      ? null
      : elapsed(progress.exitedAt, progress.stdioClosedAt),
    windowsTreeInspectionNativeResultCompletionMs: progress.stdioClosedAt === null
      ? null
      : elapsed(progress.stdioClosedAt, progress.resultCompletedAt),
  };
}

export async function inspectWindowsProcessTree(
  expectedRoot: ProcessFingerprint,
  dependencies: Pick<
    ProcessInspectorDependencies,
    "deadlineMs" | "signal" | "runCommand" | "windowsSystemRoot"
  > = {},
): Promise<WindowsProcessTreeInspection> {
  if (!Number.isInteger(expectedRoot.pid) || expectedRoot.pid <= 0) {
    return { rootStatus: "exited", members: [] };
  }
  const deadlineMs =
    dependencies.deadlineMs ??
    Date.now() + WINDOWS_PROCESS_INSPECTION_TIMEOUT_MS;
  let inspectionPhase = "queue_wait";
  let attempts = 0;
  let retries = 0;
  let queueMs = 0;
  let nativeMs = 0;
  let lastRetry: string | null = null;
  const retryReasons: Record<string, string> = {
    "Native Windows process-tree inspection failed.": "helper_failed",
    "Native Windows process-tree evidence was malformed.": "malformed",
    "Native Windows process-tree evidence was incomplete.": "incomplete",
    "Native Windows process-tree ancestry was invalid.": "invalid_ancestry",
    "Native Windows process-tree root evidence was inconsistent.": "inconsistent_root",
  };
  let lastError: unknown;
  let lastAncestry: WindowsTreeAncestryEvidence | null = null;
  let lastCommandPartialCopyReceipt: ParsedWindowsCommandPartialCopyReceipt | null = null;
  let lastCommandPartialCopyAttempt: number | null = null;
  let lastRetryAttempt: number | null = null;
  let lastNativeProgress: WindowsNativeSnapshotProgress | null = null;
  let lastNativeProgressAttempt: number | null = null;
  let previousCompleted: { attempt: number; reason: "root_command_partial_copy" | "descendant_command_partial_copy"; held: ParsedWindowsCommandPartialCopyReceipt["heldHandleState"]; architecture: ParsedWindowsCommandPartialCopyReceipt["architectureRelation"] } | null = null;
  for (let attempt = 1; ; attempt += 1) {
    if (remainingProcessControlMs(deadlineMs) > 0) inspectionPhase = "queue_wait";
    const queuedAt = performance.now();
    let entered = false;
    let activeNativeAt: number | null = null;
    try {
      return await serializeWindowsNativeTreeSnapshot(async (signal) => {
        entered = true;
        queueMs += performance.now() - queuedAt;
        inspectionPhase = "native_snapshot";
        attempts += 1;
        activeNativeAt = performance.now();
        const nativeProgress: WindowsNativeSnapshotProgress = {
          startedAt: activeNativeAt,
          spawnedAt: null,
          exitedAt: null,
          stdioClosedAt: null,
          resultCompletedAt: null,
        };
        lastNativeProgress = nativeProgress;
        lastNativeProgressAttempt = attempt;
        try {
          return await inspectWindowsProcessTreeOnce(expectedRoot, {
            ...dependencies,
            deadlineMs,
            signal,
            onWindowsNativeProcessInspectorPhase: (phase) => {
              const observedAt = performance.now();
              if (phase === "spawned" && nativeProgress.spawnedAt === null) {
                nativeProgress.spawnedAt = observedAt;
              } else if (
                phase === "exited" &&
                nativeProgress.spawnedAt !== null &&
                nativeProgress.exitedAt === null
              ) {
                nativeProgress.exitedAt = observedAt;
              } else if (
                phase === "stdio_closed" &&
                nativeProgress.exitedAt !== null &&
                nativeProgress.stdioClosedAt === null
              ) {
                nativeProgress.stdioClosedAt = observedAt;
              } else if (
                phase === "result_completed" &&
                nativeProgress.stdioClosedAt !== null &&
                nativeProgress.resultCompletedAt === null
              ) {
                nativeProgress.resultCompletedAt = observedAt;
              }
            },
          });
        } finally {
          nativeMs += performance.now() - activeNativeAt;
          activeNativeAt = null;
        }
      }, { deadlineMs, signal: dependencies.signal });
    } catch (error) {
      if (!entered) queueMs += performance.now() - queuedAt;
      const errorMessage = windowsTreeSnapshotErrorMessage(error);
      let observedRetry: string | null = null;
      if (error && typeof error === "object") {
        try {
          const retry = (error as { windowsNativeInspectionFailure?: unknown }).windowsNativeInspectionFailure;
          if (typeof retry === "string") observedRetry = retry;
        } catch {
          // Read once; retry bookkeeping must not re-read a hostile observer.
        }
        if (observedRetry !== null) {
          lastRetry = observedRetry;
          lastRetryAttempt = entered ? attempt : null;
        }
        try {
          const ancestry = (error as { windowsTreeInspectionAncestry?: WindowsTreeAncestryEvidence }).windowsTreeInspectionAncestry;
          if (ancestry !== undefined) lastAncestry = ancestry;
        } catch {
          // Independent observers cannot suppress other acquired diagnostics.
        }
        if (observedRetry === "root_command_partial_copy" || observedRetry === "descendant_command_partial_copy") {
          lastCommandPartialCopyReceipt = null;
          lastCommandPartialCopyAttempt = null;
          try {
            const receipt = (error as { windowsCommandPartialCopyReceipt?: unknown }).windowsCommandPartialCopyReceipt;
            if (entered && receipt && typeof receipt === "object") {
              const held = (receipt as ParsedWindowsCommandPartialCopyReceipt).heldHandleState;
              const architecture = (receipt as ParsedWindowsCommandPartialCopyReceipt).architectureRelation;
              if ((held === "still_active_or_259" || held === "exit_query_failed") &&
                  (architecture === "same" || architecture === "cross" || architecture === "unknown")) {
                lastCommandPartialCopyReceipt = { heldHandleState: held, architectureRelation: architecture };
                lastCommandPartialCopyAttempt = attempt;
              }
            }
          } catch {
            // Hostile diagnostic access must not replace the original failure.
          }
        }
      }
      // Keep only the latest completed failure. Incomplete later invocations
      // cannot lend their progress to this independently identified receipt.
      if (entered && lastNativeProgressAttempt === attempt && (lastNativeProgress as WindowsNativeSnapshotProgress | null)?.resultCompletedAt != null) {
        previousCompleted = null;
        if ((observedRetry === "root_command_partial_copy" || observedRetry === "descendant_command_partial_copy") &&
            lastCommandPartialCopyAttempt === attempt && lastCommandPartialCopyReceipt && attempts <= 1000) {
          previousCompleted = { attempt: attempts, reason: observedRetry,
            held: lastCommandPartialCopyReceipt.heldHandleState, architecture: lastCommandPartialCopyReceipt.architectureRelation };
        }
      }
      const earlierCompleted = entered && lastNativeProgressAttempt === attempt &&
        (lastNativeProgress as WindowsNativeSnapshotProgress | null)?.resultCompletedAt == null && previousCompleted && previousCompleted.attempt < attempts
        ? previousCompleted : null;
      // Last reason may be historical. Only pair a receipt with progress from
      // its own actually entered attempt; a queued terminal attempt has none.
      const currentCommandPartialCopyReceipt = entered &&
        lastRetryAttempt === attempt &&
        lastCommandPartialCopyAttempt === attempt &&
        lastNativeProgressAttempt === attempt
        ? lastCommandPartialCopyReceipt
        : null;
      if (error && typeof error === "object") {
        try {
          Object.defineProperty(error, "windowsTreeInspection", {
            value: Object.freeze(projectWindowsTreeInspectionMetadata({
              windowsTreeInspectionPhase: inspectionPhase,
              windowsTreeInspectionAttempts: Math.min(1000, attempts),
              windowsTreeInspectionRetries: Math.min(1000, retries),
              windowsTreeInspectionQueueMs: Math.min(600000, Math.round(queueMs)),
              windowsTreeInspectionNativeMs: Math.min(600000, Math.round(nativeMs + (activeNativeAt === null ? 0 : performance.now() - activeNativeAt))),
              windowsTreeInspectionLastRetry: lastRetry,
              windowsTreeInspectionParentBirthRelation: lastAncestry?.parentBirthRelation ?? null,
              windowsTreeInspectionChildBirthRelation: lastAncestry?.childBirthRelation ?? null,
              windowsTreeInspectionRootFingerprintMatch: lastAncestry?.rootFingerprintMatch ?? null,
              windowsTreeInspectionAncestryDepthBucket: lastAncestry?.depthBucket ?? null,
              windowsTreeInspectionCommandQueryHeldHandleState: currentCommandPartialCopyReceipt?.heldHandleState ?? null,
              windowsTreeInspectionCommandQueryArchitectureRelation: currentCommandPartialCopyReceipt?.architectureRelation ?? null,
              windowsTreeInspectionPreviousCompletedAttempt: earlierCompleted?.attempt ?? null,
              windowsTreeInspectionPreviousCompletedReason: earlierCompleted?.reason ?? null,
              windowsTreeInspectionPreviousCompletedHeldHandleState: earlierCompleted?.held ?? null,
              windowsTreeInspectionPreviousCompletedArchitectureRelation: earlierCompleted?.architecture ?? null,
              ...windowsNativeSnapshotProgressMetadata(lastNativeProgress),
            })),
            configurable: true,
          });
        } catch {
          // Preserve the original error even if it cannot carry diagnostics.
        }
      }
      lastError = error;
      if (
        !isRetryableWindowsTreeSnapshotError(errorMessage) ||
        dependencies.signal?.aborted ||
        remainingProcessControlMs(deadlineMs) <= 25
      ) {
        throw error;
      }
      const retryDelayMs = Math.min(
        WINDOWS_PROCESS_TREE_INSPECTION_RETRY_MAX_DELAY_MS,
        25 * 2 ** (attempt - 1),
        Math.max(0, remainingProcessControlMs(deadlineMs) - 25),
      );
      if (retryDelayMs <= 0) {
        throw error;
      }
      retries += 1;
      lastRetry = observedRetry ?? (errorMessage === null ? null : retryReasons[errorMessage] ?? null);
      lastRetryAttempt = lastRetry !== null && entered ? attempt : null;
      inspectionPhase = "retry_delay";
      await new Promise((resolve) => setTimeout(resolve, retryDelayMs));
    }
  }
  throw lastError;
}

async function inspectDarwinProcess(
  pid: number,
  runCommand: NonNullable<ProcessInspectorDependencies["runCommand"]>,
): Promise<ProcessInspection> {
  try {
    const [started, executable, command] = await Promise.all([
      runCommand("ps", ["-p", String(pid), "-o", "lstart="]),
      runCommand("ps", ["-p", String(pid), "-o", "comm="]),
      runCommand("ps", ["-p", String(pid), "-o", "command="]),
    ]);
    const createdAt = new Date(started.stdout.trim());
    const executablePath = executable.stdout.trim();
    const commandLine = command.stdout.trim();
    if (
      !Number.isFinite(createdAt.getTime()) ||
      !executablePath ||
      !commandLine
    ) {
      return {
        status: "unknown",
        reason: "darwin_process_evidence_incomplete",
      };
    }

    return {
      status: "running",
      identity: {
        pid,
        createdAt: createdAt.toISOString(),
        executablePath: path.normalize(executablePath),
        commandHash: hashProcessCommandLine(commandLine),
      },
    };
  } catch (error) {
    const exitCode = (error as { code?: unknown })?.code;
    return exitCode === 1 || isMissingProcessError(error)
      ? { status: "not_running", reason: "process_not_running" }
      : {
          status: "unknown",
          reason: `darwin_process_inspection_failed:${errorReason(error)}`,
        };
  }
}

export async function inspectProcess(
  pid: number,
  dependencies: ProcessInspectorDependencies = {},
): Promise<ProcessInspection> {
  if (!Number.isInteger(pid) || pid <= 0) {
    return { status: "not_running", reason: "invalid_pid" };
  }

  const platform = dependencies.platform ?? process.platform;
  const readFileDependency =
    dependencies.readFile ??
    ((filePath, encoding) =>
      encoding === undefined ? readFile(filePath) : readFile(filePath, encoding));
  const readlinkDependency = dependencies.readlink ?? readlink;
  const runCommand =
    dependencies.runCommand ??
    (async (command, args, options = {}) => {
      const timeout =
        options.deadlineMs === undefined
          ? undefined
          : Math.max(1, remainingProcessControlMs(options.deadlineMs));
      const result = await execFileAsync(command, args, {
        windowsHide: true,
        signal: options.signal,
        timeout,
        killSignal: "SIGKILL",
      });
      return { stdout: result.stdout };
    });

  if (platform === "linux") {
    const resolution: LinuxProcessPathResolution =
      dependencies.readFile || dependencies.readlink
        ? { status: "resolved", path: `/proc/${pid}` }
        : await resolveLinuxProcessPath(pid);
    if (resolution.status !== "resolved") {
      return resolution;
    }
    return await inspectLinuxProcess(pid, resolution.path, {
      readFile: readFileDependency,
      readlink: readlinkDependency,
      runCommand,
    });
  }
  if (platform === "win32") {
    const cacheCurrentProcessIdentity =
      pid === process.pid &&
      dependencies.platform === undefined &&
      dependencies.runCommand === undefined &&
      dependencies.deadlineMs === undefined &&
      dependencies.signal === undefined &&
      dependencies.windowsSystemRoot === undefined;
    if (cacheCurrentProcessIdentity) {
      const pending =
        windowsCurrentProcessInspectionPromise ??
        inspectWindowsProcess(pid, undefined, {
          deadlineMs: Date.now() + WINDOWS_PROCESS_INSPECTION_TIMEOUT_MS,
        });
      windowsCurrentProcessInspectionPromise = pending;
      try {
        const inspection = await pending;
        if (
          inspection.status !== "running" &&
          windowsCurrentProcessInspectionPromise === pending
        ) {
          windowsCurrentProcessInspectionPromise = null;
        }
        return inspection;
      } catch (error) {
        if (windowsCurrentProcessInspectionPromise === pending) {
          windowsCurrentProcessInspectionPromise = null;
        }
        throw error;
      }
    }
    return await inspectWindowsProcess(pid, dependencies.runCommand, {
      ...dependencies,
      deadlineMs:
        dependencies.deadlineMs ??
        Date.now() + WINDOWS_PROCESS_INSPECTION_TIMEOUT_MS,
    });
  }
  if (platform === "darwin") {
    return await inspectDarwinProcess(pid, runCommand);
  }
  return { status: "unknown", reason: `unsupported_platform:${platform}` };
}

export function classifyProcessIdentity(
  expected: ProcessFingerprint,
  inspection: ProcessInspection,
  platform: NodeJS.Platform = process.platform,
): ProcessIdentityClassification {
  if (inspection.status === "not_running") {
    return "not_running";
  }
  if (inspection.status === "unknown") {
    return "unknown_owner";
  }

  const actual = inspection.identity;
  return expected.pid === actual.pid &&
    expected.createdAt === actual.createdAt &&
    normalizeExecutablePath(expected.executablePath, platform) ===
      normalizeExecutablePath(actual.executablePath, platform) &&
    expected.commandHash === actual.commandHash
    ? "owned"
    : "identity_mismatch";
}
