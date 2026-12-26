import { observeFixtureStartupPath } from "../startup/fixture-path-observation.js";
import path from "node:path";
import { inspectKnownWindowsTreeMembers } from "../process/windows-tree-control-snapshot.js";
import {
  createHash,
  createHmac,
  randomBytes,
  timingSafeEqual,
} from "node:crypto";
import {
  lstat,
  mkdir,
  mkdtemp,
  open,
  readFile,
  realpath,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import { constants, createWriteStream, type WriteStream } from "node:fs";
import { spawn } from "node:child_process";
import type { ManagedChildHandle, ManagedProcessSpawner } from "./managed-child.js";
import { fileURLToPath } from "node:url";
import type { DiscoveredService } from "../../contracts/service.js";
import { observeNativeAcknowledgementContainment } from "./native-ack-containment.js";
import {
  resolveExecutionArgs,
  selectPlatformCommandline,
} from "./commandline.js";
import {
  buildServiceVariables,
  type ServiceVariableResolutionOptions,
} from "../operator/variables.js";
import { buildServiceNetwork } from "../operator/network.js";
import {
  archiveRuntimeLogs,
  buildServiceRuntimeLogRunId,
  getServiceRuntimeLogPaths,
  type ServiceRuntimeLogPaths,
} from "../operator/logs.js";
import { getLifecycleState, setLifecycleState } from "../lifecycle/store.js";
import { writeServiceState } from "../state/writeState.js";
import {
  classifyRegisteredProcess,
  findProcessOwnership,
  recordProcessOwnership,
  reconcileRegisteredProcess,
  transitionProcessOwnership,
  type ProcessOwnershipEntry,
} from "../process/registry.js";
import {
  classifyProcessIdentity,
  inspectProcess,
  inspectWindowsProcessTree,
  type ProcessFingerprint,
  type ProcessInspection,
} from "../process/identity.js";
import {
  isProcessControlDeadlineError,
  processControlDeadline,
  remainingProcessControlMs,
  withProcessControlDeadline,
} from "../process/deadline.js";
import {
  captureOwnedProcessTreeMembers,
  createSpawnProcessGroup,
  terminateOwnedProcessTree,
  type OwnedProcessTreeTarget,
  type ProcessTreeTerminationResult,
} from "../process/tree.js";
import type { ProviderExecutionPlan } from "../providers/types.js";

export interface ManagedProcessHandle {
  pid: number;
  startedAt: string;
  command: string;
  logs: ServiceRuntimeLogPaths;
}

export type ManagedProcessStartFailurePhase =
  | "prelaunch_verification"
  | "launch_state_creation"
  | "wrapper_spawn"
  | "ownership_enrollment"
  | "ownership_recording"
  | "initial_tree_inspection"
  | "launch_file_binding"
  | "binding_revalidation"
  | "target_acknowledgement"
  | "post_release_hook"
  | "stabilization_delay"
  | "stabilized_tree_inspection"
  | "launch_state_cleanup"
  | "launcher_initialization"
  | "launcher_native_asset_validation"
  | "launcher_payload_validation"
  | "launcher_gate_observation"
  | "launcher_file_open"
  | "launcher_file_hash"
  | "launcher_file_final_path"
  | "launcher_binding_publication"
  | "launcher_job_creation"
  | "launcher_target_creation"
  | "launcher_job_assignment"
  | "launcher_target_resume"
  | "launcher_target_thread_close"
  | "launcher_acknowledgement_write";

export type LauncherPayloadFailureBoundary =
  | "launch_evidence"
  | "canonical_encoding"
  | "strict_utf8"
  | "json_or_schema"
  | "semantic_payload"
  | "unknown";

export class ManagedProcessStartError extends Error {
  readonly failurePhase: ManagedProcessStartFailurePhase;
  readonly launcherPayloadFailureBoundary: LauncherPayloadFailureBoundary | null;

  constructor(
    failurePhase: ManagedProcessStartFailurePhase,
    cause: unknown,
    launcherPayloadFailureBoundary: LauncherPayloadFailureBoundary | null = null,
  ) {
    super(cause instanceof Error ? cause.message : String(cause), { cause });
    this.name = "ManagedProcessStartError";
    this.failurePhase = failurePhase;
    this.launcherPayloadFailureBoundary = launcherPayloadFailureBoundary;
  }
}

export class ManagedProcessEnrollmentContainmentError extends AggregateError {
  readonly handle: ManagedProcessHandle;
  readonly failurePhase: ManagedProcessStartFailurePhase;

  constructor(
    errors: readonly unknown[],
    message: string,
    handle: ManagedProcessHandle,
    failurePhase: ManagedProcessStartFailurePhase,
  ) {
    super(errors, message);
    this.name = "ManagedProcessEnrollmentContainmentError";
    this.handle = handle;
    this.failurePhase = failurePhase;
  }
}

export function managedProcessStartFailurePhase(
  error: unknown,
): ManagedProcessStartFailurePhase | null {
  return error instanceof ManagedProcessStartError ||
    error instanceof ManagedProcessEnrollmentContainmentError
    ? error.failurePhase
    : null;
}

export function managedProcessLauncherPayloadFailureBoundary(
  error: unknown,
): LauncherPayloadFailureBoundary | null {
  return error instanceof ManagedProcessStartError &&
    error.failurePhase === "launcher_payload_validation"
    ? (error.launcherPayloadFailureBoundary ?? "unknown")
    : null;
}

function managedLauncherPayloadDiagnostic(
  record: Pick<
    ManagedProcessRecord,
    | "launcherProgressPhase"
    | "launcherPayloadDiagnosticInvalid"
    | "launcherPayloadDiagnosticCount"
    | "launcherPayloadFailureBoundary"
  >,
): LauncherPayloadFailureBoundary | null {
  if (record.launcherProgressPhase !== "launcher_payload_validation")
    return null;
  return record.launcherPayloadDiagnosticInvalid ||
    record.launcherPayloadDiagnosticCount !== 1
    ? "unknown"
    : (record.launcherPayloadFailureBoundary ?? "unknown");
}

interface ManagedProcessRecord {
  child: ManagedChildHandle;
  service: DiscoveredService;
  startedAt: string;
  command: string;
  stopping: boolean;
  stoppingPersisted: boolean;
  exitCode: number | null;
  exitSignal: NodeJS.Signals | null;
  logs: ServiceRuntimeLogPaths;
  logStreams: {
    combined: WriteStream;
    stdout: WriteStream;
    stderr: WriteStream;
  };
  stdoutBuffer: string;
  stderrBuffer: string;
  launcherProgressToken: string | null;
  launcherProgressPhase: ManagedProcessStartFailurePhase | null;
  launcherPayloadFailureBoundary: Exclude<
    LauncherPayloadFailureBoundary,
    "unknown"
  > | null;
  launcherPayloadDiagnosticCount: number;
  launcherPayloadDiagnosticInvalid: boolean;
  variableCapturePromise: Promise<void>;
  workspaceRoot: string | null;
  rootIdentity: ProcessFingerprint | null;
  processGroup: ProcessOwnershipEntry["processGroup"];
  knownTreeMembers: ProcessFingerprint[];
  fixtureCustodyMembers?: ProcessFingerprint[];
  fixtureExcludedMemberPids?: Set<number>;
  fixtureAcceptedMembers?: ProcessFingerprint[];
  verifiedMembersOnly?: boolean;
  excludedTreeMemberPids: Set<number>;
  treeMonitorPromise: Promise<void>;
  treeMonitorAbortController: AbortController;
  treeTerminationPromise: Promise<ProcessTreeTerminationResult> | null;
  stopDeadlineMs: number | null;
  exitPromise: Promise<{
    exitCode: number | null;
    signal: NodeJS.Signals | null;
  }>;
  logCapturePromise: Promise<void>;
  finalizePromise: Promise<void>;
}

interface AdoptedProcessRecord {
  service: DiscoveredService;
  pid: number;
  startedAt: string;
  command: string;
  stopping: boolean;
  stoppingPersisted: boolean;
  workspaceRoot: string;
  rootIdentity: ProcessFingerprint;
  processGroup: ProcessOwnershipEntry["processGroup"];
  knownTreeMembers: ProcessFingerprint[];
  fixtureCustodyMembers?: ProcessFingerprint[];
  fixtureExcludedMemberPids?: Set<number>;
  fixtureAcceptedMembers?: ProcessFingerprint[];
  verifiedMembersOnly?: boolean;
  excludedTreeMemberPids: Set<number>;
  monitorAbortController: AbortController;
}

export type ManagedProcessFinalizationPhase = "stop" | "finalize";

export interface ManagedProcessFinalizationFailure {
  serviceId: string;
  pid: number | null;
  phase: ManagedProcessFinalizationPhase;
  code: string;
}

export class ManagedProcessFinalizationError extends Error {
  readonly failures: ManagedProcessFinalizationFailure[];

  constructor(failures: ManagedProcessFinalizationFailure[]) {
    super(
      `Managed process finalization failed: ${failures
        .map(
          (failure) =>
            `service "${failure.serviceId}" (pid ${failure.pid ?? "unknown"}, phase ${failure.phase}, code ${failure.code})`,
        )
        .join("; ")}.`,
    );
    this.name = "ManagedProcessFinalizationError";
    this.failures = failures;
  }
}

interface StartProcessOptions {
  service: DiscoveredService;
  executionPlan: ProviderExecutionPlan;
  sharedGlobalEnv?: Record<string, string>;
  resolvedPorts?: Record<string, number>;
  secureEnv?: Record<string, string>;
  variableResolution?: ServiceVariableResolutionOptions;
  workspaceRoot?: string;
  runtimeGenerationId?: string | null;
  runtimeInstanceId?: string | null;
  allocationRevision?: string | null;
  verifyBeforeSpawn?: () => Promise<readonly ManagedLaunchFileBinding[] | void>;
  guardedExecutableLaunch?: boolean;
  onExit?: (payload: {
    service: DiscoveredService;
    exitCode: number | null;
    signal: NodeJS.Signals | null;
    wasStopping: boolean;
  }) => Promise<void> | void;
}

interface ManagedLaunchFileBinding {
  file: string;
  sha256: string;
  size: number;
}

function sameManagedLaunchFileBindings(
  left: readonly ManagedLaunchFileBinding[],
  right: readonly ManagedLaunchFileBinding[],
): boolean {
  return (
    left.length === right.length &&
    left.every((binding, index) => {
      const candidate = right[index];
      return (
        candidate !== undefined &&
        normalizeWindowsLaunchPath(binding.file) ===
          normalizeWindowsLaunchPath(candidate.file) &&
        binding.sha256 === candidate.sha256 &&
        binding.size === candidate.size
      );
    })
  );
}

interface AdoptManagedProcessOptions {
  service: DiscoveredService;
  pid: number;
  startedAt: string;
  command: string;
  workspaceRoot: string;
}

const managedProcesses = new Map<string, ManagedProcessRecord>();
const managedProcessFinalizers = new Map<
  string,
  { pid: number | null; promise: Promise<void>; workspaceRoot: string | null }
>();
const adoptedProcesses = new Map<string, AdoptedProcessRecord>();
const workspaceFinalizationTails = new Map<string, Promise<void>>();
const managedProcessShutdownQuiescers = new Set<
  (serviceIds: ReadonlySet<string>) => Promise<void> | void
>();
const ADOPTED_PROCESS_POLL_INTERVAL_MS = 250;
const WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS = 15_000;
const WINDOWS_TREE_MONITOR_REFRESH_DELAY_MS = 5_000;
const WINDOWS_TREE_MONITOR_RETRY_DELAY_MS = 5_000;
const UNEXPECTED_PROCESS_FINALIZATION_TIMEOUT_MS = 5_000;
const DEFAULT_MANAGED_PROCESS_STOP_TIMEOUT_MS = process.platform === "win32" ? 15_000 : 5_000;
const WINDOWS_MANAGED_LAUNCHER_PATH = fileURLToPath(new URL("./windows-managed-launcher-native.exe", import.meta.url));
const WINDOWS_MANAGED_LAUNCHER_BYTES = 169_984;
const WINDOWS_MANAGED_LAUNCHER_SHA256 = "9b9869b9227007fcfe8ef2a9afae0f572c8da488f94fa3d495f60d423b5aa1e9";
const WINDOWS_MANAGED_LAUNCH_TIMEOUT_MS = 15_000;
const MANAGED_PROCESS_SPAWN_TIMEOUT_MS = 15_000;
const WINDOWS_MANAGED_LAUNCH_MAX_PAYLOAD_CHARACTERS = 32_768;
const WINDOWS_MANAGED_LAUNCH_MAX_TARGET_ENVIRONMENT_OVERRIDES = 128;
let windowsManagedLauncherPath = WINDOWS_MANAGED_LAUNCHER_PATH;
let managedProcessTreeTerminator = terminateOwnedProcessTree;
let managedProcessTreeMonitor = monitorManagedProcessTree;
let managedProcessRootInspector: (
  pid: number,
  options?: { deadlineMs?: number; signal?: AbortSignal },
) => Promise<ProcessInspection> = inspectProcess;
let managedWindowsTreeInspector = inspectWindowsProcessTree;
let managedProcessEnrollmentHook:
  { enroll: ((child: ManagedChildHandle) => Promise<void> | void) | null;
    custody?: (serviceId: string, read: () => ProcessFingerprint[]) => void;
    custodyFailure?: () => void } | null = null;
let managedProcessFilesBoundHook: (() => Promise<void> | void) | null = null;
let managedProcessAfterReleaseHook: (() => Promise<void> | void) | null = null;
let managedProcessLaunchStateRemover = removeWindowsManagedLaunchStateDirectory;
let managedProcessLaunchStateCreatedHook: (() => Promise<void> | void) | null =
  null;
let managedProcessPostResumeDelayMs = 0;
const defaultManagedProcessSpawner: ManagedProcessSpawner = (command, args, options) => {
  const child = spawn(command, [...args], options);
  // Node's PID is optional before a successful spawn. Preserve the actual child
  // and make that undefined-or-number surface explicit for the managed adapter.
  return Object.assign(child, { pid: child.pid });
};
let managedProcessSpawner: ManagedProcessSpawner = defaultManagedProcessSpawner;
let managedProcessSpawnTimeoutMs = MANAGED_PROCESS_SPAWN_TIMEOUT_MS;

export function setManagedProcessTreeTerminatorForTests(
  terminator: typeof terminateOwnedProcessTree | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process-tree test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessTreeTerminator = terminator ?? terminateOwnedProcessTree;
}

export function setManagedProcessTreeMonitorForTests(
  monitor: typeof monitorManagedProcessTree | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process-tree test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessTreeMonitor = monitor ?? monitorManagedProcessTree;
}

export function setManagedWindowsTreeInspectorForTests(
  inspector: typeof inspectWindowsProcessTree | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process-tree test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedWindowsTreeInspector = inspector ?? inspectWindowsProcessTree;
}

export function setManagedProcessRootInspectorForTests(
  inspector:
    | ((
        pid: number,
        options?: { deadlineMs?: number; signal?: AbortSignal },
      ) => Promise<ProcessInspection>)
    | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process-root test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessRootInspector = inspector ?? inspectProcess;
}

export function setManagedProcessEnrollmentHookForTests(
  hook: ((child: ManagedChildHandle) => Promise<void> | void) | null,
  custody?: (serviceId: string, read: () => ProcessFingerprint[]) => void,
  custodyFailure?: () => void,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process-enrollment test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  if (custody && !custodyFailure) {
    throw new Error("Fixture custody observers require a closed failure recorder.");
  }
  managedProcessEnrollmentHook = hook || custody ? { enroll: hook, custody, custodyFailure } : null;
}

export function setManagedProcessFilesBoundHookForTests(
  hook: (() => Promise<void> | void) | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed file-binding test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessFilesBoundHook = hook;
}

export function setManagedProcessAfterReleaseHookForTests(
  hook: (() => Promise<void> | void) | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed post-release test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessAfterReleaseHook = hook;
}

export function setManagedProcessLaunchStateRemoverForTests(
  remover: ((state: WindowsManagedLaunchState) => Promise<void>) | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed launch-state removal test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessLaunchStateRemover =
    remover ?? removeWindowsManagedLaunchStateDirectory;
}

export function setWindowsManagedLauncherPathForTests(
  launcherPath: string | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Windows managed-launcher path hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  windowsManagedLauncherPath = launcherPath ?? WINDOWS_MANAGED_LAUNCHER_PATH;
}

export function setManagedProcessLaunchStateCreatedHookForTests(
  hook: (() => Promise<void> | void) | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed launch-state creation hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessLaunchStateCreatedHook = hook;
}

export function setManagedProcessPostResumeDelayForTests(
  delayMs: number | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed post-resume delay hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  const effectiveDelayMs = delayMs ?? 0;
  if (
    !Number.isInteger(effectiveDelayMs) ||
    effectiveDelayMs < 0 ||
    effectiveDelayMs > 1_000
  ) {
    throw new Error(
      "Managed post-resume delay hooks require an integer from 0 through 1000 milliseconds.",
    );
  }
  managedProcessPostResumeDelayMs = effectiveDelayMs;
}

export function setManagedProcessSpawnerForTests(
  spawner: ManagedProcessSpawner | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process spawn test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  managedProcessSpawner = spawner ?? defaultManagedProcessSpawner;
}

export function setManagedProcessSpawnTimeoutForTests(
  timeoutMs: number | null,
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed process spawn-timeout test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  const effectiveTimeoutMs = timeoutMs ?? MANAGED_PROCESS_SPAWN_TIMEOUT_MS;
  if (
    !Number.isInteger(effectiveTimeoutMs) ||
    effectiveTimeoutMs < 1 ||
    effectiveTimeoutMs > MANAGED_PROCESS_SPAWN_TIMEOUT_MS
  ) {
    throw new Error(
      `Managed process spawn-timeout hooks require an integer from 1 through ${MANAGED_PROCESS_SPAWN_TIMEOUT_MS} milliseconds.`,
    );
  }
  managedProcessSpawnTimeoutMs = effectiveTimeoutMs;
}

export function registerManagedProcessShutdownQuiescer(
  quiescer: (serviceIds: ReadonlySet<string>) => Promise<void> | void,
): () => void {
  managedProcessShutdownQuiescers.add(quiescer);
  return () => managedProcessShutdownQuiescers.delete(quiescer);
}

function safeFinalizationErrorCode(error: unknown, fallback: string): string {
  if (
    error &&
    typeof error === "object" &&
    "code" in error &&
    typeof error.code === "string"
  ) {
    const normalized = error.code.trim().toUpperCase();
    if (/^[A-Z0-9_]{1,64}$/.test(normalized)) {
      return normalized;
    }
  }
  if (
    error instanceof Error &&
    error.message.startsWith("Timed out waiting for workspace lifecycle lock:")
  ) {
    return "WORKSPACE_LOCK_TIMEOUT";
  }
  // Tree control deliberately keeps process identity details out of public
  // finalization errors. Retain the causal class when that fail-closed path
  // is responsible, without carrying a PID, command, path, or inspector text.
  if (error instanceof Error && error.message.startsWith("Cannot verify process ")) {
    return "PROCESS_IDENTITY_UNVERIFIABLE";
  }
  if (error instanceof Error && error.message.startsWith("Cannot control lifetime-filtered process tree ")) {
    return "FILTERED_TREE_ROOT_UNVERIFIABLE";
  }
  return fallback;
}

async function withSerializedWorkspaceFinalization<T>(
  workspaceRoot: string,
  action: () => Promise<T>,
): Promise<T> {
  const resolvedRoot = path.resolve(workspaceRoot);
  const key =
    process.platform === "win32" ? resolvedRoot.toLowerCase() : resolvedRoot;
  const prior = workspaceFinalizationTails.get(key) ?? Promise.resolve();
  let releaseTurn!: () => void;
  const turn = new Promise<void>((resolve) => {
    releaseTurn = resolve;
  });
  const tail = prior.catch(() => undefined).then(() => turn);
  workspaceFinalizationTails.set(key, tail);

  await prior.catch(() => undefined);
  try {
    return await action();
  } finally {
    releaseTurn();
    if (workspaceFinalizationTails.get(key) === tail) {
      workspaceFinalizationTails.delete(key);
    }
  }
}

function trackManagedProcessFinalizer(
  serviceId: string,
  pid: number | null,
  promise: Promise<void>,
  workspaceRoot: string | null,
): void {
  const tracked = { pid, promise, workspaceRoot };
  managedProcessFinalizers.set(serviceId, tracked);
  const clearFinalizer = () => {
    if (managedProcessFinalizers.get(serviceId) === tracked) {
      managedProcessFinalizers.delete(serviceId);
    }
  };
  // Successful finalizers need no further observation. Failed finalizers stay
  // registered until a shutdown/start boundary consumes their safe failure.
  void promise.then(clearFinalizer, () => undefined);
}

export async function waitForManagedProcessFinalization(
  serviceId: string,
  deadlineMs?: number,
): Promise<void> {
  const finalizer = managedProcessFinalizers.get(serviceId);
  if (!finalizer) {
    return;
  }

  try {
    await withProcessControlDeadline(async () => await finalizer.promise, {
      deadlineMs,
    });
  } catch (error) {
    // A deadline stops this waiter, not the finalizer itself. Keep the finalizer
    // registered so a later shutdown convergence pass still observes it.
    const reconciledStatus =
      isProcessControlDeadlineError(error) && finalizer.workspaceRoot
        ? await reconcileRegisteredProcess(
            finalizer.workspaceRoot,
            "service",
            serviceId,
          ).catch(() => "unknown_owner" as const)
        : null;
    if (
      (!isProcessControlDeadlineError(error) ||
        reconciledStatus === "not_running" ||
        reconciledStatus === "identity_mismatch") &&
      managedProcessFinalizers.get(serviceId) === finalizer
    ) {
      managedProcessFinalizers.delete(serviceId);
    }
    throw new ManagedProcessFinalizationError([
      {
        serviceId,
        pid: finalizer.pid,
        phase: "finalize",
        code: safeFinalizationErrorCode(error, "FINALIZER_FAILED"),
      },
    ]);
  }
}

async function prepareRuntimeLogStreams(
  serviceRoot: string,
  startedAt: string,
): Promise<{
  paths: ServiceRuntimeLogPaths;
  streams: ManagedProcessRecord["logStreams"];
}> {
  await archiveRuntimeLogs(serviceRoot);
  const paths = getServiceRuntimeLogPaths(
    serviceRoot,
    buildServiceRuntimeLogRunId(startedAt),
  );
  await mkdir(path.dirname(paths.logPath), { recursive: true });

  return {
    paths,
    streams: {
      combined: createWriteStream(paths.logPath, { flags: "w" }),
      stdout: createWriteStream(paths.stdoutPath, { flags: "w" }),
      stderr: createWriteStream(paths.stderrPath, { flags: "w" }),
    },
  };
}

async function closeWriteStream(stream: WriteStream): Promise<void> {
  if (stream.closed) {
    if (stream.errored) {
      throw stream.errored;
    }
    return;
  }

  await new Promise<void>((resolve, reject) => {
    let closeError: Error | null = stream.errored;
    const onError = (error: Error): void => {
      closeError ??= error;
    };
    const onClose = (): void => {
      stream.removeListener("error", onError);
      const error = closeError ?? stream.errored;
      if (error) {
        reject(error);
      } else {
        resolve();
      }
    };
    // `finish` only drains writes. The original file remains a live capability
    // until the genuine autoClose/close completion, including on write errors.
    stream.on("error", onError);
    stream.once("close", onClose);
    stream.end();
  });
}

async function closeRuntimeLogStreams(
  streams: ManagedProcessRecord["logStreams"],
): Promise<void> {
  const outcomes = await Promise.allSettled([
    closeWriteStream(streams.combined),
    closeWriteStream(streams.stdout),
    closeWriteStream(streams.stderr),
  ]);
  const errors = outcomes.flatMap((outcome) =>
    outcome.status === "rejected" ? [outcome.reason] : [],
  );
  if (errors.length > 0) {
    throw new AggregateError(errors, "Runtime log file closure failed.");
  }
}

function writeCombinedLogEntry(
  stream: WriteStream,
  level: "stdout" | "stderr",
  message: string,
): void {
  stream.write(`${JSON.stringify({ level, message, capturedAt: new Date().toISOString() })}\n`);
}

function matchOutputVariable(pattern: string, line: string): string | null {
  const match = new RegExp(pattern).exec(line);
  return typeof match?.[1] === "string" ? match[1] : null;
}

async function persistOutputVariableMatches(
  record: ManagedProcessRecord,
  source: "stdout" | "stderr",
  line: string,
): Promise<void> {
  const outputVarRegex = record.service.manifest.outputvarregex;
  if (!outputVarRegex || Object.keys(outputVarRegex).length === 0) {
    return;
  }

  const matches = Object.entries(outputVarRegex)
    .map(
      ([name, pattern]) => [name, matchOutputVariable(pattern, line)] as const,
    )
    .filter((entry): entry is readonly [string, string] => entry[1] !== null);
  if (matches.length === 0) {
    return;
  }

  const matchedAt = new Date().toISOString();
  const current = getLifecycleState(record.service.manifest.id);
  const state = setLifecycleState(record.service.manifest.id, {
    ...current,
    runtime: {
      ...current.runtime,
      variables: {
        ...current.runtime.variables,
        ...Object.fromEntries(
          matches.map(([name, value]) => [
            name,
            {
              value,
              source,
              matchedAt,
            },
          ]),
        ),
      },
    },
  });

  await writeServiceState(record.service, state);
}

function captureOutputVariableMatches(
  record: ManagedProcessRecord,
  source: "stdout" | "stderr",
  line: string,
): void {
  record.variableCapturePromise = record.variableCapturePromise
    .then(() => persistOutputVariableMatches(record, source, line))
    .catch(() => undefined);
}

const WINDOWS_MANAGED_LAUNCHER_PROGRESS_PREFIX =
  "__SERVICE_LASSO_LAUNCHER_PROGRESS__:";

function filterWindowsManagedLauncherProgressLine(
  token: string | null,
  line: string,
  flushRemainder: boolean,
): {
  suppressed: boolean;
  phase: ManagedProcessStartFailurePhase | null;
  payloadFailureBoundary: Exclude<
    LauncherPayloadFailureBoundary,
    "unknown"
  > | null;
  invalidPayloadDiagnostic: boolean;
} {
  if (!line.startsWith(WINDOWS_MANAGED_LAUNCHER_PROGRESS_PREFIX)) {
    return {
      suppressed:
        flushRemainder &&
        line.length > 0 &&
        WINDOWS_MANAGED_LAUNCHER_PROGRESS_PREFIX.startsWith(line),
      phase: null,
      payloadFailureBoundary: null,
      invalidPayloadDiagnostic: false,
    };
  }
  const fields = line
    .slice(WINDOWS_MANAGED_LAUNCHER_PROGRESS_PREFIX.length)
    .split(":");
  const payloadRecord =
    fields[0] === "launcher_payload_validation" && fields.length !== 2;
  if (token === null || !/^[0-9a-f]{64}$/u.test(token)) {
    return {
      suppressed: true,
      phase: null,
      payloadFailureBoundary: null,
      invalidPayloadDiagnostic: payloadRecord,
    };
  }
  const phase = fields[0] as ManagedProcessStartFailurePhase;
  if (!WINDOWS_MANAGED_LAUNCHER_PROGRESS_PHASES.has(phase)) {
    return {
      suppressed: true,
      phase: null,
      payloadFailureBoundary: null,
      invalidPayloadDiagnostic: false,
    };
  }
  const boundary =
    fields.length === 3 && phase === "launcher_payload_validation"
      ? fields[1]
      : null;
  const validShape =
    fields.length === 2 ||
    (boundary !== null &&
      WINDOWS_MANAGED_LAUNCHER_PAYLOAD_FAILURE_BOUNDARIES.has(
        boundary as Exclude<LauncherPayloadFailureBoundary, "unknown">,
      ));
  const digest = fields.at(-1) ?? "";
  if (!validShape || !/^[0-9a-f]{64}$/u.test(digest)) {
    return {
      suppressed: true,
      phase: null,
      payloadFailureBoundary: null,
      invalidPayloadDiagnostic: phase === "launcher_payload_validation",
    };
  }
  const authenticatedRecord =
    boundary === null ? phase : `${phase}:${boundary}`;
  const expected = createHmac("sha256", token)
    .update(authenticatedRecord, "utf8")
    .digest();
  const actual = Buffer.from(digest, "hex");
  const authenticated =
    actual.length === expected.length && timingSafeEqual(actual, expected);
  return {
    suppressed: true,
    phase: authenticated ? phase : null,
    payloadFailureBoundary: authenticated
      ? (boundary as Exclude<LauncherPayloadFailureBoundary, "unknown"> | null)
      : null,
    invalidPayloadDiagnostic:
      phase === "launcher_payload_validation" && !authenticated,
  };
}

export function filterWindowsManagedLauncherProgressLineForTests(
  token: string | null,
  line: string,
  flushRemainder = false,
): {
  suppressed: boolean;
  phase: ManagedProcessStartFailurePhase | null;
  payloadFailureBoundary: Exclude<
    LauncherPayloadFailureBoundary,
    "unknown"
  > | null;
  invalidPayloadDiagnostic: boolean;
} {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error(
      "Managed launcher-progress test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.",
    );
  }
  return filterWindowsManagedLauncherProgressLine(token, line, flushRemainder);
}

function attachRuntimeLogCapture(record: ManagedProcessRecord): void {
  const waitForOutputEnd = (
    stream: NonNullable<ManagedChildHandle["stdout"]>,
  ): Promise<void> =>
    new Promise((resolve) => {
      // Subscribe before inspecting terminal state. A launcher can exit before
      // its final authenticated stderr record reaches Node, so a check followed
      // by subscription would lose the only safe diagnostic receipt.
      let settled = false;
      const settle = () => {
        if (settled) return;
        settled = true;
        stream.removeListener("end", settle);
        stream.removeListener("close", settle);
        stream.removeListener("error", settle);
        resolve();
      };
      stream.once("end", settle);
      stream.once("close", settle);
      stream.once("error", settle);
      if (stream.readableEnded || stream.destroyed) settle();
    });
  const outputEnded = Promise.all([
    record.child.stdout
      ? waitForOutputEnd(record.child.stdout)
      : Promise.resolve(),
    record.child.stderr
      ? waitForOutputEnd(record.child.stderr)
      : Promise.resolve(),
  ]);
  const flushBufferedLines = (
    level: "stdout" | "stderr",
    flushRemainder = false,
  ) => {
    const bufferKey = level === "stdout" ? "stdoutBuffer" : "stderrBuffer";
    const outputStream =
      level === "stdout" ? record.logStreams.stdout : record.logStreams.stderr;
    const normalized = record[bufferKey].replace(/\r\n/g, "\n");
    const parts = normalized.split("\n");
    const remainder = flushRemainder ? "" : (parts.pop() ?? "");

    for (const line of parts) {
      const launcherProgress =
        level === "stderr"
          ? filterWindowsManagedLauncherProgressLine(
              record.launcherProgressToken,
              line,
              flushRemainder,
            )
          : {
              suppressed: false,
              phase: null,
              payloadFailureBoundary: null,
              invalidPayloadDiagnostic: false,
            };
      if (launcherProgress.phase !== null) {
        record.launcherProgressPhase = launcherProgress.phase;
      }
      if (launcherProgress.payloadFailureBoundary !== null) {
        record.launcherPayloadDiagnosticCount += 1;
        if (record.launcherPayloadDiagnosticCount === 1)
          record.launcherPayloadFailureBoundary =
            launcherProgress.payloadFailureBoundary;
        else record.launcherPayloadDiagnosticInvalid = true;
      }
      if (launcherProgress.invalidPayloadDiagnostic)
        record.launcherPayloadDiagnosticInvalid = true;
      if (launcherProgress.suppressed) {
        continue;
      }
      outputStream.write(`${line}\n`);
      writeCombinedLogEntry(record.logStreams.combined, level, line);
      captureOutputVariableMatches(record, level, line);
    }

    record[bufferKey] = remainder;
  };

  record.child.stdout?.setEncoding("utf8");
  record.child.stderr?.setEncoding("utf8");

  record.child.stdout?.on("data", (chunk: string) => {
    record.stdoutBuffer += chunk;
    flushBufferedLines("stdout");
  });

  record.child.stderr?.on("data", (chunk: string) => {
    record.stderrBuffer += chunk;
    flushBufferedLines("stderr");
  });

  record.logCapturePromise = record.exitPromise.then(async () => {
    await outputEnded;
    flushBufferedLines("stdout", true);
    flushBufferedLines("stderr", true);
    await record.variableCapturePromise;
    await closeRuntimeLogStreams(record.logStreams);
  });
  record.finalizePromise = record.logCapturePromise;
}

function resolveExecutable(
  service: DiscoveredService,
  executionPlan: ProviderExecutionPlan,
): string {
  const executable = executionPlan.executable;
  const commandRoot = executionPlan.commandRoot ?? service.serviceRoot;

  if (
    executionPlan.commandRoot &&
    (path.isAbsolute(executable) ||
      executable.startsWith(".") ||
      executable.includes("/") ||
      executable.includes("\\"))
  ) {
    return path.resolve(commandRoot, executable);
  }

  return executable;
}

function resolveWorkingDirectory(
  service: DiscoveredService,
  _executionPlan: ProviderExecutionPlan,
  _executable: string,
): string {
  return service.serviceRoot;
}

function isRelativePathLikeArgument(candidate: string): boolean {
  return (
    candidate.length > 0 &&
    !candidate.startsWith("-") &&
    !/^[a-z][a-z0-9+.-]*:\/\//i.test(candidate) &&
    (candidate.startsWith(".") ||
      candidate.includes("/") ||
      candidate.includes("\\"))
  );
}

function resolveCommandRootArgument(commandRoot: string, arg: string): string {
  if (path.isAbsolute(arg)) {
    return arg;
  }

  if (isRelativePathLikeArgument(arg)) {
    return path.resolve(commandRoot, arg);
  }

  const equalsIndex = arg.indexOf("=");
  if (equalsIndex > 0) {
    const option = arg.slice(0, equalsIndex + 1);
    const value = arg.slice(equalsIndex + 1);
    if (value.startsWith(".") && !path.isAbsolute(value)) {
      return `${option}${path.resolve(commandRoot, value)}`;
    }
  }

  return arg;
}

function resolveCommandRootArgs(
  service: DiscoveredService,
  executionPlan: ProviderExecutionPlan,
  args: string[],
): string[] {
  const commandRoot = executionPlan.commandRoot;
  if (!commandRoot || selectPlatformCommandline(service.manifest.commandline)) {
    return args;
  }

  return args.map((arg) => resolveCommandRootArgument(commandRoot, arg));
}

function buildCommandString(executable: string, args: string[]): string {
  return [executable, ...args].join(" ");
}

interface WindowsManagedLaunchState {
  rootPath: string;
  gatePath: string;
  filesBoundPath: string;
  continuePath: string;
  ackPath: string;
  releaseToken: string;
  filesBoundToken: string;
  continueToken: string;
  ackToken: string;
  progressToken: string;
  launcherExecutable: string;
  environment: NodeJS.ProcessEnv;
}

async function assertWindowsManagedLauncherIntegrity(
  launcherExecutable: string,
  signal: AbortSignal,
): Promise<void> {
  let launcherBytes: Buffer | null = null;
  signal.throwIfAborted();
  const [beforeOpen, canonicalPath] = await Promise.all([
    lstat(launcherExecutable),
    realpath(launcherExecutable),
  ]);
  signal.throwIfAborted();
  if (
    !beforeOpen.isFile() ||
    beforeOpen.isSymbolicLink() ||
    beforeOpen.size !== WINDOWS_MANAGED_LAUNCHER_BYTES ||
    normalizeWindowsLaunchPath(canonicalPath) !==
      normalizeWindowsLaunchPath(path.resolve(launcherExecutable))
  ) {
    throw new Error("Windows managed launcher asset identity was invalid.");
  }
  const handle = await open(launcherExecutable, constants.O_RDONLY);
  try {
    signal.throwIfAborted();
    const afterOpen = await handle.stat();
    signal.throwIfAborted();
    if (
      !afterOpen.isFile() ||
      afterOpen.size !== WINDOWS_MANAGED_LAUNCHER_BYTES
    ) {
      throw new Error(
        "Windows managed launcher asset identity changed while opening.",
      );
    }
    launcherBytes = await handle.readFile({ signal });
    signal.throwIfAborted();
    const afterRead = await handle.stat();
    signal.throwIfAborted();
    if (
      !afterRead.isFile() ||
      afterRead.size !== WINDOWS_MANAGED_LAUNCHER_BYTES ||
      launcherBytes.byteLength !== WINDOWS_MANAGED_LAUNCHER_BYTES ||
      createHash("sha256").update(launcherBytes).digest("hex") !==
        WINDOWS_MANAGED_LAUNCHER_SHA256
    ) {
      throw new Error(
        "Windows managed launcher asset integrity verification failed.",
      );
    }
  } finally {
    launcherBytes?.fill(0);
    await handle.close().catch(() => undefined);
  }
}

async function verifyWindowsManagedLauncherIntegrity(
  launcherExecutable: string,
): Promise<void> {
  const deadlineMs = processControlDeadline(WINDOWS_MANAGED_LAUNCH_TIMEOUT_MS);
  await withProcessControlDeadline(
    async (signal) =>
      await assertWindowsManagedLauncherIntegrity(launcherExecutable, signal),
    { deadlineMs },
  );
}

function normalizeWindowsLaunchPath(value: string): string {
  return path.win32.normalize(value.replaceAll("/", "\\")).toLowerCase();
}

function isWindowsLoaderSensitiveEnvironmentName(name: string): boolean {
  const normalized = name.toUpperCase();
  return (
    normalized.startsWith("COR_") ||
    normalized.startsWith("CORECLR_") ||
    normalized.startsWith("COMPLUS_") ||
    normalized.startsWith("APPDOMAIN_MANAGER")
  );
}

function splitWindowsManagedLaunchEnvironment(environment: NodeJS.ProcessEnv): {
  bootstrapEnvironment: NodeJS.ProcessEnv;
  targetEnvironmentOverrides: Array<{ name: string; value: string }>;
} {
  const bootstrapEnvironment = { ...environment };
  const targetEnvironmentOverrides: Array<{ name: string; value: string }> = [];
  const overrideNames = new Set<string>();
  for (const [name, value] of Object.entries(environment)) {
    if (!isWindowsLoaderSensitiveEnvironmentName(name)) continue;
    delete bootstrapEnvironment[name];
    if (typeof value !== "string") continue;
    const normalizedName = name.toUpperCase();
    if (overrideNames.has(normalizedName)) {
      throw new Error(
        "Windows target environment contains ambiguous loader-sensitive names.",
      );
    }
    overrideNames.add(normalizedName);
    targetEnvironmentOverrides.push({ name, value });
  }
  if (
    targetEnvironmentOverrides.length >
    WINDOWS_MANAGED_LAUNCH_MAX_TARGET_ENVIRONMENT_OVERRIDES
  ) {
    throw new Error(
      "Windows target environment contains too many loader-sensitive entries.",
    );
  }
  return { bootstrapEnvironment, targetEnvironmentOverrides };
}

function windowsPathEnvironmentValue(environment: NodeJS.ProcessEnv): string {
  return (
    Object.entries(environment).find(
      ([key]) => key.toLowerCase() === "path",
    )?.[1] ?? ""
  );
}

async function resolveWindowsExecutableCandidate(
  executable: string,
  workingDirectory: string,
  environment: NodeJS.ProcessEnv,
): Promise<string | null> {
  const pathExt =
    Object.entries(environment).find(
      ([key]) => key.toLowerCase() === "pathext",
    )?.[1] ??
    process.env.PATHEXT ??
    ".COM;.EXE;.BAT;.CMD";
  const extensions = path.win32.extname(executable)
    ? [""]
    : ["", ...pathExt.split(";").filter(Boolean)];
  const pathLike =
    path.win32.isAbsolute(executable) ||
    executable.startsWith(".") ||
    executable.includes("/") ||
    executable.includes("\\");
  const roots = pathLike
    ? [workingDirectory]
    : [
        workingDirectory,
        ...windowsPathEnvironmentValue(environment)
          .split(";")
          .map((entry) => entry.replace(/^"|"$/gu, ""))
          .filter(Boolean),
      ];
  for (const root of roots) {
    for (const extension of extensions) {
      const candidate = path.win32.isAbsolute(executable)
        ? path.win32.normalize(`${executable}${extension}`)
        : path.win32.resolve(root, `${executable}${extension}`);
      try {
        if ((await stat(candidate)).isFile()) {
          return candidate;
        }
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
          throw error;
        }
      }
    }
  }
  return null;
}

function windowsArgumentFileCandidate(
  argument: string,
  workingDirectory: string,
): {
  candidate: string;
  prefix: string;
} | null {
  const equalsIndex = argument.indexOf("=");
  const value = equalsIndex > 0 ? argument.slice(equalsIndex + 1) : argument;
  if (
    !value ||
    (equalsIndex < 0 && value.startsWith("-")) ||
    /^[a-z][a-z0-9+.-]*:\/\//iu.test(value)
  ) {
    return null;
  }
  return {
    candidate: path.win32.isAbsolute(value)
      ? path.win32.normalize(value)
      : path.win32.resolve(workingDirectory, value),
    prefix: equalsIndex > 0 ? argument.slice(0, equalsIndex + 1) : "",
  };
}

async function createWindowsManagedLaunchState(
  executable: string,
  args: string[],
  workingDirectory: string,
  environment: NodeJS.ProcessEnv,
  approvedFiles: readonly ManagedLaunchFileBinding[],
  workspaceRoot: string,
  requireExecutableBinding: boolean,
): Promise<WindowsManagedLaunchState> {
  const launcherExecutable = windowsManagedLauncherPath;
  await verifyWindowsManagedLauncherIntegrity(launcherExecutable);
  const { bootstrapEnvironment, targetEnvironmentOverrides } =
    splitWindowsManagedLaunchEnvironment(environment);
  const launchStateRoot = path.join(
    workspaceRoot,
    ".service-lasso",
    "runtime",
    "managed-launch",
  );
  await mkdir(launchStateRoot, { recursive: true });
  const rootPath = await mkdtemp(
    path.join(launchStateRoot, "service-lasso-managed-launch-"),
  );
  const gatePath = path.join(rootPath, "release.gate");
  const filesBoundPath = path.join(rootPath, "files-bound.gate");
  const continuePath = path.join(rootPath, "continue.gate");
  const ackPath = path.join(rootPath, "launched.pid");
  const releaseToken = randomBytes(32).toString("hex");
  const filesBoundToken = randomBytes(32).toString("hex");
  const continueToken = randomBytes(32).toString("hex");
  const ackToken = randomBytes(32).toString("hex");
  const progressToken = randomBytes(32).toString("hex");
  const bindingIndexByPath = new Map(
    approvedFiles.map((binding, index) => [
      normalizeWindowsLaunchPath(binding.file),
      index,
    ]),
  );
  const executableCandidate = await resolveWindowsExecutableCandidate(
    executable,
    workingDirectory,
    environment,
  );
  const executableBindingIndex =
    executableCandidate === null
      ? -1
      : (bindingIndexByPath.get(
          normalizeWindowsLaunchPath(executableCandidate),
        ) ?? -1);
  const argumentBindings = args.flatMap((argument, index) => {
    const file = windowsArgumentFileCandidate(argument, workingDirectory);
    if (!file) {
      return [];
    }
    const bindingIndex = bindingIndexByPath.get(
      normalizeWindowsLaunchPath(file.candidate),
    );
    return bindingIndex === undefined
      ? []
      : [{ index, prefix: file.prefix, bindingIndex }];
  });
  const payload = Buffer.from(
    JSON.stringify({
      executable: executableCandidate ?? executable,
      args,
      workingDirectory,
      ackPath,
      filesBoundPath,
      continuePath,
      releaseToken,
      filesBoundToken,
      continueToken,
      ackToken,
      approvedFiles,
      executableBindingIndex,
      requireExecutableBinding,
      argumentBindings,
      targetEnvironmentOverrides,
      postResumeDelayMilliseconds: managedProcessPostResumeDelayMs,
    }),
    "utf8",
  ).toString("base64");
  if (payload.length > WINDOWS_MANAGED_LAUNCH_MAX_PAYLOAD_CHARACTERS) {
    throw new Error("Windows managed launcher payload was oversized.");
  }
  return {
    rootPath,
    gatePath,
    filesBoundPath,
    continuePath,
    ackPath,
    releaseToken,
    filesBoundToken,
    continueToken,
    ackToken,
    progressToken,
    launcherExecutable,
    environment: {
      ...bootstrapEnvironment,
      SERVICE_LASSO_MANAGED_LAUNCH_PAYLOAD: payload,
      SERVICE_LASSO_MANAGED_LAUNCH_GATE: gatePath,
      SERVICE_LASSO_MANAGED_LAUNCH_PROGRESS_TOKEN: progressToken,
    },
  };
}

async function removeWindowsManagedLaunchStateDirectory(
  state: WindowsManagedLaunchState,
): Promise<void> {
  await rm(state.rootPath, {
    recursive: true,
    force: true,
    maxRetries: 5,
    retryDelay: 50,
  });
}

async function removeWindowsManagedLaunchState(
  state: WindowsManagedLaunchState | null,
): Promise<void> {
  if (state) {
    await managedProcessLaunchStateRemover(state);
  }
}

const WINDOWS_MANAGED_LAUNCHER_PROGRESS_PHASES =
  new Set<ManagedProcessStartFailurePhase>([
    "launcher_initialization",
    "launcher_native_asset_validation",
    "launcher_payload_validation",
    "launcher_gate_observation",
    "launcher_file_open",
    "launcher_file_hash",
    "launcher_file_final_path",
    "launcher_binding_publication",
  ]);
const WINDOWS_MANAGED_LAUNCHER_PAYLOAD_FAILURE_BOUNDARIES = new Set<
  Exclude<LauncherPayloadFailureBoundary, "unknown">
>([
  "launch_evidence",
  "canonical_encoding",
  "strict_utf8",
  "json_or_schema",
  "semantic_payload",
]);

async function bindWindowsManagedLauncherFiles(
  child: ManagedChildHandle,
  state: WindowsManagedLaunchState,
  launcherProgressPhase: (deadlineMs: number) =>
    | {
        phase: ManagedProcessStartFailurePhase | null;
        payloadFailureBoundary: LauncherPayloadFailureBoundary;
      }
    | Promise<{
        phase: ManagedProcessStartFailurePhase | null;
        payloadFailureBoundary: LauncherPayloadFailureBoundary;
      }>,
): Promise<void> {
  const deadlineMs = processControlDeadline(WINDOWS_MANAGED_LAUNCH_TIMEOUT_MS);
  try {
    await withProcessControlDeadline(
      async (signal) => {
        await writeFile(state.gatePath, state.releaseToken, "utf8");
        while (!signal.aborted) {
          if (probeManagedChildHandle(child) !== "owned") {
            throw new Error(
              "Windows managed launcher exited before executable files were bound.",
            );
          }
          try {
            const token = (await readFile(state.filesBoundPath, "utf8")).trim();
            if (token === state.filesBoundToken) {
              break;
            }
          } catch (error) {
            if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
              throw error;
            }
          }
          await adoptedProcessPollDelay(signal, 25);
        }
      },
      { deadlineMs },
    );
  } catch (error) {
    const progress = await launcherProgressPhase(deadlineMs);
    throw progress.phase
      ? new ManagedProcessStartError(
          progress.phase,
          error,
          progress.payloadFailureBoundary,
        )
      : error;
  }
}

async function settleWindowsManagedLauncherStderr(
  child: ManagedChildHandle,
  deadlineMs: number,
): Promise<void> {
  const stderr = child.stderr;
  if (!stderr || remainingProcessControlMs(deadlineMs) <= 0) return;
  await withProcessControlDeadline(
    async (signal) => {
      await new Promise<void>((resolve, reject) => {
        let settled = false;
        const complete = () => {
          if (settled) return;
          settled = true;
          cleanup();
          resolve();
        };
        const abort = () => {
          if (settled) return;
          settled = true;
          cleanup();
          reject(signal.reason);
        };
        const cleanup = () => {
          stderr.removeListener("end", complete);
          stderr.removeListener("close", complete);
          stderr.removeListener("error", complete);
          signal.removeEventListener("abort", abort);
        };
        stderr.once("end", complete);
        stderr.once("close", complete);
        stderr.once("error", complete);
        signal.addEventListener("abort", abort, { once: true });
        // This terminal observation must follow listener installation so an
        // exit between the original check and subscription cannot strand the
        // authenticated parser behind a closed log stream.
        if (stderr.readableEnded || stderr.destroyed) complete();
      });
    },
    { deadlineMs },
  );
}

async function continueWindowsManagedLauncher(
  child: ManagedChildHandle,
  state: WindowsManagedLaunchState,
): Promise<void> {
  const deadlineMs = processControlDeadline(WINDOWS_MANAGED_LAUNCH_TIMEOUT_MS);
  await withProcessControlDeadline(
    async (signal) => {
      await managedProcessFilesBoundHook?.();
      await writeFile(state.continuePath, state.continueToken, "utf8");
      while (!signal.aborted) {
        const wrapperStatus = probeManagedChildHandle(child);
        if (wrapperStatus !== "owned") {
          const exitCode = await observeManagedLauncherExitCode(child, signal);
          const failurePhase =
            windowsManagedLauncherTargetFailurePhase(exitCode);
          throw new ManagedProcessStartError(
            failurePhase ?? "target_acknowledgement",
            new Error(
              failurePhase
                ? `Windows managed launcher failed closed during ${failurePhase} (exit ${exitCode}).`
                : `Windows managed launcher exited before the service launch was acknowledged (exit ${exitCode ?? "unavailable"}).`,
            ),
          );
        }
        try {
          const acknowledgmentText = await readFile(state.ackPath, "utf8");
          try {
            const acknowledgment = JSON.parse(acknowledgmentText) as {
              token?: unknown;
              pid?: unknown;
            };
            if (
              acknowledgment.token === state.ackToken &&
              Number.isInteger(acknowledgment.pid) &&
              Number(acknowledgment.pid) > 0
            ) {
              return;
            }
          } catch {
            // A pre-created or partially written acknowledgement is not authority.
          }
        } catch (error) {
          if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
            throw error;
          }
        }
        await adoptedProcessPollDelay(signal, 25);
      }
    },
    { deadlineMs },
  );
}

async function observeManagedLauncherExitCode(
  child: ManagedChildHandle,
  signal: AbortSignal,
): Promise<number | null> {
  if (child.exitCode !== null) return child.exitCode;
  return await new Promise<number | null>((resolve) => {
    const exited = (exitCode: number | null) => {
      cleanup();
      resolve(exitCode);
    };
    const aborted = () => {
      cleanup();
      resolve(child.exitCode);
    };
    const cleanup = () => {
      child.removeListener("exit", exited);
      signal.removeEventListener("abort", aborted);
    };
    child.once("exit", exited);
    signal.addEventListener("abort", aborted, { once: true });
    if (child.exitCode !== null || signal.aborted) aborted();
  });
}

function windowsManagedLauncherTargetFailurePhase(
  exitCode: number | null,
): ManagedProcessStartFailurePhase | null {
  switch (exitCode) {
    case 101:
      return "launcher_job_creation";
    case 102:
    case 107:
    case 108:
    case 109:
    case 110:
    case 111:
    case 112:
    case 113:
    case 114:
      return "launcher_target_creation";
    case 103:
      return "launcher_job_assignment";
    case 104:
      return "launcher_target_resume";
    case 105:
      return "launcher_target_thread_close";
    case 106:
      return "launcher_acknowledgement_write";
    default:
      return null;
  }
}

function buildProcessEnvironment(
  service: DiscoveredService,
  executionPlan: ProviderExecutionPlan,
  sharedGlobalEnv: Record<string, string> = {},
  resolvedPorts: Record<string, number> = {},
  secureEnv: Record<string, string> = {},
  variableResolution: ServiceVariableResolutionOptions = {},
): NodeJS.ProcessEnv {
  const serviceVariables = Object.fromEntries(
    buildServiceVariables(
      service,
      sharedGlobalEnv,
      resolvedPorts,
      variableResolution,
    ).variables.map((entry) => [entry.key, entry.value]),
  );

  return {
    ...process.env,
    ...executionPlan.providerEnv,
    ...serviceVariables,
    ...secureEnv,
  };
}

export interface ResolvedManagedProcessLaunch {
  executable: string;
  args: string[];
  workingDirectory: string;
  environment: NodeJS.ProcessEnv;
}

/**
 * Resolve the exact launch tuple consumed by spawn. Guarded-action executable
 * evidence uses this same resolver so confirmation cannot describe a
 * different command-root interpretation than the process supervisor.
 */
export function resolveManagedProcessLaunch(
  service: DiscoveredService,
  executionPlan: ProviderExecutionPlan,
  sharedGlobalEnv: Record<string, string> = {},
  resolvedPorts: Record<string, number> = {},
  secureEnv: Record<string, string> = {},
  variableResolution: ServiceVariableResolutionOptions = {},
): ResolvedManagedProcessLaunch {
  const executable = resolveExecutable(service, executionPlan);
  const workingDirectory = resolveWorkingDirectory(
    service,
    executionPlan,
    executable,
  );
  const args = resolveCommandRootArgs(
    service,
    executionPlan,
    resolveExecutionArgs(
      service,
      executionPlan,
      sharedGlobalEnv,
      resolvedPorts,
      variableResolution,
    ),
  );
  if (variableResolution.secretFilesDirectory) {
    const token = variableResolution.secretFilesDirectory.split(/[\\/]/).at(-1)!;
    if ([executable, workingDirectory, ...args].some((value) => value.includes(token))) {
      throw new Error("Secret-file capabilities must be supplied through the service environment.");
    }
  }
  return {
    executable,
    args,
    workingDirectory,
    environment: buildProcessEnvironment(
      service,
      executionPlan,
      sharedGlobalEnv,
      resolvedPorts,
      secureEnv,
      variableResolution,
    ),
  };
}

// Only the retained live child handle can vouch for these Linux root readings.
// Epochs are scoped to the object, independent of PID reuse or service restarts.
const resourceEpochs = new WeakMap<ManagedProcessRecord, string>();
export async function managedRootCounters(service: DiscoveredService, hz: number) {
  const id = service.manifest.id;
  const record = managedProcesses.get(id);
  if (!record || record.service.serviceRoot !== service.serviceRoot || !record.child.pid) return null;
  const current = () => managedProcesses.get(id) === record && !record.stopping &&
    probeManagedChildHandle(record.child) === "owned";
  if (!current()) return null;
  try {
    const dir = `/proc/${record.child.pid}`;
    const [stat, status] = await Promise.all([readFile(dir + "/stat", "utf8"), readFile(dir + "/status", "utf8")]);
    const fields = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
    const ticks = Number(fields[11]) + Number(fields[12]);
    const rssKiB = Number(/^VmRSS:\s+(\d+)\s+kB$/m.exec(status)?.[1]);
    if (fields[0] === "Z" || !Number.isSafeInteger(ticks) || ticks < 0 ||
        !Number.isSafeInteger(rssKiB) || rssKiB < 0 || !current()) return null;
    const epoch = resourceEpochs.get(record) ?? randomBytes(16).toString("hex");
    resourceEpochs.set(record, epoch);
    return { epoch, cpuMs: Math.floor(ticks * 1000 / hz), rssKiB };
  } catch {
    return null;
  }
}

export function hasManagedProcess(serviceId: string): boolean {
  return managedProcesses.has(serviceId) || adoptedProcesses.has(serviceId);
}

export function hasUnsettledManagedProcess(serviceId: string): boolean {
  return hasManagedProcess(serviceId) || managedProcessFinalizers.has(serviceId);
}

export interface ManagedStdinInspection {
  writable: boolean;
}

export type ManagedStdinWriteResult =
  | { ok: true; byteLength: number; newlineAppended: boolean }
  | {
      ok: false;
      code: "not_running" | "no_pipe" | "write_failed";
      message: string;
    };

/**
 * Inspect whether the live managed process still has a writable stdin pipe.
 * Adopted processes never expose a pipe.
 */
export function inspectManagedStdin(serviceId: string): ManagedStdinInspection {
  const record = managedProcesses.get(serviceId);
  const stdin = record?.child.stdin;
  return {
    writable: Boolean(
      record && !record.stopping && stdin && !stdin.destroyed && stdin.writable,
    ),
  };
}

/**
 * Write a bounded UTF-8 line to the managed process stdin pipe.
 * Does not spawn a shell or PTY; the service owns command interpretation.
 */
export async function writeManagedProcessStdin(
  serviceId: string,
  input: string,
): Promise<ManagedStdinWriteResult> {
  const record = managedProcesses.get(serviceId);
  if (!record || record.stopping) {
    return {
      ok: false,
      code: "not_running",
      message: "The managed process is not running.",
    };
  }

  const stdin = record.child.stdin;
  if (!stdin || stdin.destroyed || !stdin.writable) {
    return {
      ok: false,
      code: "no_pipe",
      message: "No live stdin pipe is attached to this service.",
    };
  }

  const newlineAppended = !input.endsWith("\n");
  const payload = newlineAppended ? `${input}\n` : input;
  const byteLength = Buffer.byteLength(payload, "utf8");

  try {
    await new Promise<void>((resolve, reject) => {
      stdin.write(payload, "utf8", (error) => {
        if (error) {
          reject(error);
          return;
        }
        resolve();
      });
    });
  } catch {
    return {
      ok: false,
      code: "write_failed",
      message: "Runtime stdin write failed.",
    };
  }

  return {
    ok: true,
    byteLength,
    newlineAppended,
  };
}

function serviceEnablesStdin(service: DiscoveredService): boolean {
  return service.manifest.stdin?.enabled === true;
}

export interface ServiceTerminalConfig {
  rows: number;
  cols: number;
  readOnly: boolean;
  idleTimeoutMs: number;
  maxSessionMs: number;
}

const DEFAULT_TERMINAL_IDLE_TIMEOUT_MS = 15 * 60 * 1000;
const DEFAULT_TERMINAL_MAX_SESSION_MS = 8 * 60 * 60 * 1000;

interface TerminalChunk {
  sequence: number;
  data: Buffer;
}

interface TerminalOwner {
  workspaceRoot: string;
  serviceRoot: string;
  serviceRootIdentity: string;
  generation: string;
}

interface TerminalSession {
  owner: TerminalOwner | null;
  sessionId: string;
  rows: number;
  cols: number;
  childPid: number | null;
  sequence: number;
  chunks: TerminalChunk[];
  bytes: number;
  closed: boolean;
  error: string | null;
  readOnly: boolean;
  idleTimeoutMs: number;
  maxSessionMs: number;
  startedAt: number;
  lastActivityAt: number;
  token: string | null;
  operatorController: { owner: string; expiresAt: number } | null;
  expiredReason: string | null;
}

const terminalSessions = new Map<string, TerminalSession>();
const TERMINAL_BUFFER_LIMIT_BYTES = 256 * 1024;
export const TERMINAL_INPUT_LIMIT_BYTES = 64 * 1024;

export function serviceTerminalConfig(service: DiscoveredService): ServiceTerminalConfig | null {
  const declaration = service.manifest.terminal;
  if (declaration?.enabled !== true) {
    return null;
  }
  const clamp = (value: number | undefined, fallback: number): number =>
    Math.min(1000, Math.max(1, Math.trunc(value ?? fallback)));
  return {
    rows: clamp(declaration.rows, 24),
    cols: clamp(declaration.cols, 80),
    readOnly: declaration.readOnly === true,
    idleTimeoutMs: Math.min(86_400_000, Math.max(60_000, Math.trunc(declaration.idleTimeoutMs ?? DEFAULT_TERMINAL_IDLE_TIMEOUT_MS))),
    maxSessionMs: Math.min(604_800_000, Math.max(3_600_000, Math.trunc(declaration.maxSessionMs ?? DEFAULT_TERMINAL_MAX_SESSION_MS))),
  };
}

async function resolvePtyHelper(): Promise<string | null> {
  const explicit = (process.env.SERVICE_LASSO_PTY_HELPER ?? "").trim();
  if (explicit) {
    return explicit;
  }
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
  const platform = `${process.platform}-${process.arch}`;
  const name = process.platform === "win32" ? "service-lasso-pty.exe" : "service-lasso-pty";
  const binary = path.join(root, "native", "pty", platform, name);
  try {
    await stat(binary);
  } catch {
    return null;
  }
  const manifest = JSON.parse(
    await readFile(path.join(root, "native", "pty", "checksums.json"), "utf8"),
  ) as Record<string, unknown>;
  const expected = manifest[`${platform}/${name}`];
  if (typeof expected !== "string" || !/^[a-f0-9]{64}$/u.test(expected)) {
    throw new Error("Bundled PTY helper checksum entry is missing or invalid.");
  }
  const actual = createHash("sha256").update(await readFile(binary)).digest("hex");
  if (actual !== expected) {
    throw new Error("Bundled PTY helper checksum mismatch.");
  }
  return binary;
}

function ensureTerminalSession(serviceId: string, config: ServiceTerminalConfig, owner: TerminalOwner | null): TerminalSession {
  const session: TerminalSession = {
    owner,
    sessionId: randomBytes(24).toString("base64url"),
    rows: config.rows,
    cols: config.cols,
    childPid: null,
    sequence: 0,
    chunks: [],
    bytes: 0,
    closed: false,
    error: null,
    readOnly: config.readOnly,
    idleTimeoutMs: config.idleTimeoutMs,
    maxSessionMs: config.maxSessionMs,
    startedAt: Date.now(),
    lastActivityAt: Date.now(),
    token: null,
    operatorController: null,
    expiredReason: null,
  };
  terminalSessions.set(serviceId, session);
  return session;
}

function pushTerminalData(serviceId: string, expected: TerminalSession, data: Buffer): void {
  const session = terminalSessions.get(serviceId);
  if (!session || session !== expected || session.closed) {
    return;
  }
  session.sequence += 1;
  session.lastActivityAt = Date.now();
  session.chunks.push({ sequence: session.sequence, data: Buffer.from(data) });
  session.bytes += data.byteLength;
  while (session.bytes > TERMINAL_BUFFER_LIMIT_BYTES && session.chunks.length > 1) {
    session.bytes -= session.chunks.shift()!.data.byteLength;
  }
}

function closeTerminalSession(serviceId: string): void {
  const session = terminalSessions.get(serviceId);
  if (!session) {
    return;
  }
  session.closed = true;
}

export interface ManagedTerminalInspection {
  available: boolean;
  rows: number;
  cols: number;
  sequence: number;
  childPid: number | null;
  error: string | null;
  readOnly: boolean;
  reason: string | null;
}

function terminalExpiry(session: TerminalSession | undefined): string | null {
  if (!session || session.expiredReason) {
    return session?.expiredReason ?? null;
  }
  if (Date.now() - session.startedAt > session.maxSessionMs) {
    session.expiredReason = "max_session_exceeded";
  }
  return session.expiredReason;
}

export type ManagedTerminalAttachResult =
  | { ok: true; sessionToken: string; readOnly: boolean; rows: number; cols: number; expiresAt: number }
  | { ok: false; code: "not_running" | "expired" | "controlled"; message: string };

export function attachTerminalSession(serviceId: string): ManagedTerminalAttachResult {
  const record = managedProcesses.get(serviceId);
  const session = terminalSessions.get(serviceId);
  if (!record || record.stopping || !session || session.closed) {
    return { ok: false, code: "not_running", message: "The managed terminal process is not running." };
  }
  if (terminalExpiry(session)) {
    return { ok: false, code: "expired", message: "This terminal session has expired; restart the service to attach again." };
  }
  if (session.operatorController && session.operatorController.expiresAt <= Date.now()) session.operatorController = null;
  if (session.token || session.operatorController) {
    return { ok: false, code: "controlled", message: "A terminal session is already attached." };
  }
  session.token = randomBytes(32).toString("base64url");
  session.lastActivityAt = Date.now();
  return {
    ok: true,
    sessionToken: session.token,
    readOnly: session.readOnly,
    rows: session.rows,
    cols: session.cols,
    expiresAt: session.startedAt + session.maxSessionMs,
  };
}

export type ManagedTerminalAuthResult =
  | { ok: true; session: TerminalSession }
  | { ok: false; code: "unauthorized" | "expired" | "not_running" };

export function authorizeTerminalSession(serviceId: string, token: string | null | undefined): ManagedTerminalAuthResult {
  const record = managedProcesses.get(serviceId);
  const session = terminalSessions.get(serviceId);
  if (!record || record.stopping || !session || session.closed) {
    return { ok: false, code: "not_running" };
  }
  if (terminalExpiry(session)) {
    return { ok: false, code: "expired" };
  }
  if (!session.token || !token) {
    return { ok: false, code: "unauthorized" };
  }
  const expected = Buffer.from(session.token);
  const actual = Buffer.from(token);
  if (expected.length !== actual.length || !timingSafeEqual(expected, actual)) {
    return { ok: false, code: "unauthorized" };
  }
  return { ok: true, session };
}

export function inspectTerminalSession(serviceId: string): ManagedTerminalInspection {
  const record = managedProcesses.get(serviceId);
  const session = terminalSessions.get(serviceId);
  const reason = terminalExpiry(session);
  return {
    available: Boolean(record && !record.stopping && session && !session.closed && reason === null),
    rows: session?.rows ?? 24,
    cols: session?.cols ?? 80,
    sequence: session?.sequence ?? 0,
    childPid: session?.childPid ?? null,
    error: session?.error ?? null,
    readOnly: session?.readOnly ?? false,
    reason,
  };
}

/** Reserve the shared process input controller across v1/v2 attachments. */
export function reserveOperatorTerminalController(serviceId: string, sessionId: string, owner: string, expiresAt: number): boolean {
  const session = terminalSessions.get(serviceId);
  if (session?.operatorController && session.operatorController.expiresAt <= Date.now()) session.operatorController = null;
  if (!session || session.sessionId !== sessionId || session.closed || terminalExpiry(session) || session.readOnly || session.token || session.operatorController || expiresAt <= Date.now()) return false;
  session.operatorController = { owner, expiresAt };
  return true;
}
export function releaseOperatorTerminalController(serviceId: string, sessionId: string, owner: string): void {
  const session = terminalSessions.get(serviceId);
  if (session?.sessionId === sessionId && session.operatorController?.owner === owner) session.operatorController = null;
}

/** Closed snapshot used by authenticated operator leases. The session ID changes
 * on every managed terminal start, including restarts under the same service. */
export function readOperatorTerminalSnapshot(serviceId: string, after?: number) {
  const inspection = inspectTerminalSession(serviceId);
  const session = terminalSessions.get(serviceId);
  if (!session) return null;
  let bytes = 0;
  const frames: Array<{ sequence: number; dataBase64Parts: string[] }> = [];
  for (const chunk of after === undefined ? [] : session.chunks) {
    if (chunk.sequence <= after!) continue;
    if (frames.length >= 16 || bytes + chunk.data.byteLength > 64 * 1024) break;
    const encoded = chunk.data.toString("base64");
    const dataBase64Parts: string[] = [];
    for (let offset = 0; offset < encoded.length; offset += 4096) dataBase64Parts.push(encoded.slice(offset, offset + 4096));
    frames.push({ sequence: chunk.sequence, dataBase64Parts });
    bytes += chunk.data.byteLength;
  }
  const retainedStart = session.chunks[0]?.sequence ?? session.sequence + 1;
  return { owner: session.owner ? { ...session.owner } : null, sessionId: session.sessionId, available: inspection.available,
    rows: session.rows, cols: session.cols, readOnly: session.readOnly,
    sequence: session.sequence, frames, retainedStart,
    nextSequence: frames.at(-1)?.sequence ?? (after === undefined ? 0 : Math.max(after, retainedStart - 1)),
    gap: after !== undefined && after < retainedStart - 1, closed: session.closed,
    legacyControlled: session.token !== null,
    expired: terminalExpiry(session) !== null, expiresAt: session.startedAt + session.maxSessionMs };
}

export interface ManagedTerminalOutput {
  available: boolean;
  rows: number;
  cols: number;
  sequence: number;
  data: string;
  truncated: boolean;
  error: string | null;
  reason: string | null;
}

export function readTerminalOutput(serviceId: string, after = 0): ManagedTerminalOutput {
  const inspection = inspectTerminalSession(serviceId);
  const session = terminalSessions.get(serviceId);
  if (session && inspection.available) {
    if (Date.now() - session.lastActivityAt > session.idleTimeoutMs && session.chunks.length > 0) {
      session.chunks = [];
      session.bytes = 0;
    }
    session.lastActivityAt = Date.now();
  }
  const selected = session
    ? session.chunks.filter((chunk) => chunk.sequence > after)
    : [];
  const truncated = Boolean(session && session.chunks.length > 0 && session.chunks[0].sequence > after + 1);
  return {
    ...inspection,
    data: Buffer.concat(selected.map((chunk) => chunk.data)).toString("base64"),
    truncated,
  };
}

export type ManagedTerminalWriteResult =
  | { ok: true; byteLength: number }
  | { ok: false; code: "not_running" | "no_pipe" | "write_failed" | "invalid" | "read_only" | "expired" | "controlled"; message: string };

function writeTerminalFrame(serviceId: string, frame: Record<string, unknown>, byteLength: number): ManagedTerminalWriteResult {
  const record = managedProcesses.get(serviceId);
  if (!record || record.stopping) {
    return { ok: false, code: "not_running", message: "The managed terminal process is not running." };
  }
  const stdin = record.child.stdin;
  if (!stdin || stdin.destroyed || !stdin.writable) {
    return { ok: false, code: "no_pipe", message: "No live terminal pipe is attached to this service." };
  }
  try {
    stdin.write(JSON.stringify(frame) + "\n");
    return { ok: true, byteLength };
  } catch (error) {
    return {
      ok: false,
      code: "write_failed",
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

export function writeTerminalInput(serviceId: string, data: Buffer): ManagedTerminalWriteResult {
  if (data.byteLength === 0 || data.byteLength > TERMINAL_INPUT_LIMIT_BYTES) {
    return { ok: false, code: "invalid", message: `Terminal input must be between 1 and ${String(TERMINAL_INPUT_LIMIT_BYTES)} bytes.` };
  }
  const session = terminalSessions.get(serviceId);
  const reason = terminalExpiry(session);
  if (session) {
    if (session.readOnly) {
      return { ok: false, code: "read_only", message: "This terminal session is read-only." };
    }
    if (reason) {
      return { ok: false, code: "expired", message: "This terminal session has expired; restart the service to attach again." };
    }
    session.lastActivityAt = Date.now();
  }
  return writeTerminalFrame(serviceId, { t: "input", b: data.toString("base64") }, data.byteLength);
}

export function resizeTerminalSession(serviceId: string, rows: number, cols: number): ManagedTerminalWriteResult {
  if (!Number.isInteger(rows) || !Number.isInteger(cols) || rows < 1 || rows > 1000 || cols < 1 || cols > 1000) {
    return { ok: false, code: "invalid", message: "Terminal rows and cols must be integers between 1 and 1000." };
  }
  const session = terminalSessions.get(serviceId);
  const reason = terminalExpiry(session);
  if (session?.readOnly) {
    return { ok: false, code: "read_only", message: "This terminal session is read-only." };
  }
  if (session && reason) {
    return { ok: false, code: "expired", message: "This terminal session has expired; restart the service to attach again." };
  }
  if (session) {
    session.rows = rows;
    session.cols = cols;
    session.lastActivityAt = Date.now();
  }
  return writeTerminalFrame(serviceId, { t: "resize", rows, cols }, 0);
}

function operatorTerminalControlCurrent(serviceId: string, sessionId: string, reservation: string): boolean {
  const session = terminalSessions.get(serviceId);
  return Boolean(session && session.sessionId === sessionId && !session.closed && !session.readOnly &&
    !terminalExpiry(session) && session.operatorController?.owner === reservation && session.operatorController.expiresAt > Date.now());
}

export function writeOperatorTerminalInput(serviceId: string, sessionId: string, reservation: string, data: Buffer): ManagedTerminalWriteResult {
  if (!operatorTerminalControlCurrent(serviceId, sessionId, reservation)) return { ok: false, code: "controlled", message: "Terminal control binding changed." };
  return writeTerminalInput(serviceId, data);
}

export function resizeOperatorTerminal(serviceId: string, sessionId: string, reservation: string, rows: number, cols: number): ManagedTerminalWriteResult {
  if (!operatorTerminalControlCurrent(serviceId, sessionId, reservation)) return { ok: false, code: "controlled", message: "Terminal control binding changed." };
  return resizeTerminalSession(serviceId, rows, cols);
}

function attachTerminalCapture(record: ManagedProcessRecord, config: ServiceTerminalConfig, owner: TerminalOwner | null): void {
  const serviceId = record.service.manifest.id;
  const session = ensureTerminalSession(serviceId, config, owner);
  const stream = record.child.stdout;
  let buffer = "";
  const consume = (line: string): void => {
    if (terminalSessions.get(serviceId) !== session) return;
    let frame: unknown;
    try {
      frame = JSON.parse(line);
    } catch {
      return;
    }
    if (!frame || typeof frame !== "object") {
      return;
    }
    const value = frame as { t?: unknown; pid?: unknown; b?: unknown; message?: unknown };
    if (value.t === "data" && typeof value.b === "string") {
      const data = Buffer.from(value.b, "base64");
      if (data.byteLength > 32 * 1024) { session.error = "PTY output frame exceeds its bound."; return; }
      pushTerminalData(serviceId, session, data);
      if (!record.logStreams.stdout.destroyed) {
        record.logStreams.stdout.write(data);
      }
    } else if (value.t === "ready" && typeof value.pid === "number") {
      session.childPid = value.pid;
    } else if (value.t === "error" && typeof value.message === "string") {
      session.error = value.message;
    }
  };
  if (stream) {
    stream.setEncoding("utf8");
    stream.on("data", (chunk: string) => {
      buffer += chunk;
      let index = buffer.indexOf("\n");
      while (index >= 0) {
        const line = buffer.slice(0, index).trim();
        buffer = buffer.slice(index + 1);
        if (line) {
          consume(line);
        }
        index = buffer.indexOf("\n");
      }
    });
    stream.on("error", () => undefined);
  }
  record.logCapturePromise = new Promise<void>((resolve) => {
    if (!stream) {
      resolve();
      return;
    }
    let settled = false;
    const settle = () => {
      if (settled) {
        return;
      }
      settled = true;
      stream.removeListener("end", settle);
      stream.removeListener("close", settle);
      stream.removeListener("error", settle);
      resolve();
    };
    stream.once("end", settle);
    stream.once("close", settle);
    stream.once("error", settle);
    if (stream.readableEnded || stream.destroyed) {
      settle();
    }
  });
}

async function waitForManagedProcessSpawn(child: ManagedChildHandle): Promise<void> {
  const deadlineMs = processControlDeadline(managedProcessSpawnTimeoutMs);
  await withProcessControlDeadline(
    async (signal) =>
      await new Promise<void>((resolve, reject) => {
        const cleanup = () => {
          child.removeListener("spawn", spawned);
          child.removeListener("error", failed);
          signal.removeEventListener("abort", aborted);
        };
        const spawned = () => {
          cleanup();
          resolve();
        };
        const failed = (error: Error) => {
          cleanup();
          reject(error);
        };
        const aborted = () => {
          cleanup();
          reject(
            new Error(
              "Managed process wrapper did not emit spawn or error before its deadline.",
            ),
          );
        };
        child.once("spawn", spawned);
        child.once("error", failed);
        signal.addEventListener("abort", aborted, { once: true });
        if (signal.aborted) aborted();
      }),
    { deadlineMs },
  );
}

async function containUnenrolledManagedProcessWrapper(
  child: ManagedChildHandle | null,
  exitPromise: Promise<{
    exitCode: number | null;
    signal: NodeJS.Signals | null;
  }> | null,
): Promise<void> {
  if (
    !child ||
    !exitPromise ||
    child.exitCode !== null ||
    child.signalCode !== null ||
    !Number.isInteger(child.pid) ||
    Number(child.pid) <= 0
  ) {
    return;
  }
  if (!child.kill("SIGKILL")) {
    throw new Error(
      "Managed process wrapper could not be terminated after spawn failed or timed out.",
    );
  }
  const deadlineMs = processControlDeadline(5_000);
  await withProcessControlDeadline(async () => await exitPromise, {
    deadlineMs,
  });
}

function probeManagedChildHandle(
  child: ManagedChildHandle,
): "owned" | "exited" | "unverifiable" {
  if (child.exitCode !== null || child.signalCode !== null) {
    return "exited";
  }
  let probeError = false;
  const captureProbeError = () => {
    probeError = true;
  };
  child.prependOnceListener("error", captureProbeError);
  try {
    // kill(0) probes the exact retained native lifetime synchronously. The
    // ordinary adapter uses Node's process handle; a PID alone cannot authorize
    // ownership or taskkill.
    const alive = child.kill(0);
    return probeError ? "unverifiable" : alive ? "owned" : "exited";
  } catch {
    return "unverifiable";
  } finally {
    child.removeListener("error", captureProbeError);
  }
}

function mergeProcessFingerprints(
  ...groups: ProcessFingerprint[][]
): ProcessFingerprint[] {
  const byPid = new Map<number, ProcessFingerprint>();
  for (const identity of groups.flat()) {
    byPid.set(identity.pid, identity);
  }
  return [...byPid.values()];
}

function unionProcessFingerprints(
  ...groups: readonly ProcessFingerprint[][]
): ProcessFingerprint[] {
  const members = new Map<string, ProcessFingerprint>();
  for (const identity of groups.flat()) {
    // Preserve conflicting lifetimes for one PID.  The fresh identity probe
    // below must classify the prior identity as mismatched instead of allowing
    // a later tree row to replace it.
    members.set(
      [
        identity.pid,
        identity.createdAt,
        identity.executablePath,
        identity.commandHash,
      ].join("\u0000"),
      identity,
    );
  }
  return [...members.values()];
}

async function verifyNativeAcknowledgementFinalContainment(
  record: ManagedProcessRecord,
  rootIdentity: ProcessFingerprint,
  deadlineMs: number,
  signal: AbortSignal,
): Promise<void> {
  // The final tree is a receipt for this acknowledgement, not a refresh of an
  // earlier snapshot.  Its root result and the retained native child handle
  // must independently agree that the managed wrapper exited.
  const finalTree = await inspectFixtureTree(record, rootIdentity, {
    deadlineMs,
    signal,
  });
  if (finalTree.rootStatus !== "exited") {
    throw new Error("Native acknowledgement containment root has not exited.");
  }
  if (probeManagedChildHandle(record.child) !== "exited") {
    throw new Error(
      "Native acknowledgement containment wrapper has not exited.",
    );
  }

  const members = unionProcessFingerprints(
    record.knownTreeMembers,
    finalTree.members,
  );
  retainFixtureMembers(record, members);
  record.knownTreeMembers = restrictControlMembers(record, members);
  for (const member of members) {
    const inspection = await managedProcessRootInspector(member.pid, {
      deadlineMs,
      signal,
    });
    if (inspection.status !== "not_running") {
      throw new Error("Native acknowledgement containment has not converged.");
    }
  }
}

function managedProcessTreeTarget(
  record: ManagedProcessRecord,
  rootExitObserved = false,
): OwnedProcessTreeTarget {
  return {
    rootPid: record.child.pid ?? 0,
    rootIdentity: record.rootIdentity,
    processGroup: record.processGroup,
    knownMembers: record.knownTreeMembers,
    verifiedMembersOnly: record.verifiedMembersOnly,
    rootExitObserved,
    rootOwnershipProbe: () => probeManagedChildHandle(record.child),
    forceImmediately: process.platform === "win32" && rootExitObserved,
  };
}

async function terminateManagedProcessTree(
  record: ManagedProcessRecord,
  timeoutMs: number,
  rootExitObserved = false,
  retryAfterSharedFailure = false,
  deadlineMs = record.stopDeadlineMs ?? processControlDeadline(timeoutMs),
  options: { newWindowsInspectionEpisode?: boolean } = {},
): Promise<ProcessTreeTerminationResult> {
  let retryAvailable = retryAfterSharedFailure;
  while (true) {
    const existing = record.treeTerminationPromise;
    if (existing) {
      try {
        return await withProcessControlDeadline(async () => await existing, {
          deadlineMs,
        });
      } catch (error) {
        if (record.treeTerminationPromise === existing) {
          record.treeTerminationPromise = null;
        }
        if (!retryAvailable) {
          throw error;
        }
        retryAvailable = false;
        continue;
      }
    }

    const attempt = (async () => {
      // The aborted monitor may still be returning from a native inspection.
      // It only reads and refreshes a snapshot; termination must retain the
      // full caller-owned deadline rather than wait for that work to unwind.
      return await withProcessControlDeadline(
        async (signal) => {
          const dependencies: Parameters<
            typeof managedProcessTreeTerminator
          >[2] = { deadlineMs, signal };
          if (
            process.platform === "win32" &&
            record.rootIdentity &&
            (options.newWindowsInspectionEpisode ||
              ((rootExitObserved || record.verifiedMembersOnly) &&
                record.knownTreeMembers.length > 0))
          ) {
            // Explicit operator/request-context stops need a fresh shared
            // receipt even for a live unfiltered record. Snapshot acquisition
            // and control share this caller's original deadline and signal.
            const snapshot = await inspectKnownWindowsTreeMembers(
              record.rootIdentity,
              record.knownTreeMembers,
              deadlineMs,
              signal,
              record.verifiedMembersOnly,
              {
                inspectTree: (root, options) => inspectFixtureTree(record, root, options),
                excludedMemberPids: record.excludedTreeMemberPids,
              },
            );
            record.verifiedMembersOnly ||= snapshot.verifiedMembersOnly;
            retainFixtureMembers(record, snapshot.members);
            record.knownTreeMembers = restrictControlMembers(record, snapshot.members);
            dependencies.inspectProcess = snapshot.inspectProcess;
          }
          return await managedProcessTreeTerminator(
            managedProcessTreeTarget(record, rootExitObserved),
            remainingProcessControlMs(deadlineMs),
            dependencies,
          );
        },
        { deadlineMs },
      );
    })();
    record.treeTerminationPromise = attempt;
    try {
      return await attempt;
    } catch (error) {
      if (record.treeTerminationPromise === attempt) {
        record.treeTerminationPromise = null;
      }
      if (!retryAvailable) {
        throw error;
      }
      retryAvailable = false;
    }
  }
}

function adoptedProcessTreeTarget(
  record: AdoptedProcessRecord,
): OwnedProcessTreeTarget {
  return {
    rootPid: record.pid,
    rootIdentity: record.rootIdentity,
    processGroup: record.processGroup,
    knownMembers: record.knownTreeMembers,
    verifiedMembersOnly: record.verifiedMembersOnly,
    forceImmediately: process.platform === "win32",
    preferFastWindowsRootIdentity: process.platform === "win32",
  };
}

async function adoptedProcessPollDelay(
  signal?: AbortSignal,
  delayMs = ADOPTED_PROCESS_POLL_INTERVAL_MS,
): Promise<void> {
  // Keep this bounded timer referenced: shutdown explicitly awaits the adopted
  // monitor finalizer, and an unref'ed timer can otherwise leave that promise
  // pending after the owned process tree becomes the last active handle.
  if (signal?.aborted) {
    return;
  }
  await new Promise<void>((resolve) => {
    const finish = () => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", finish);
      resolve();
    };
    const timer = setTimeout(finish, delayMs);
    signal?.addEventListener("abort", finish, { once: true });
    if (signal?.aborted) {
      finish();
    }
  });
}

async function refreshAdoptedProcessTreeMembers(
  record: AdoptedProcessRecord,
  options: { deadlineMs?: number; signal?: AbortSignal } = {},
): Promise<void> {
  if (process.platform === "win32") {
    const inspection = await inspectFixtureTree(record,
      record.rootIdentity,
      options,
    );
    if (inspection.rootStatus !== "owned") {
      throw new Error(
        `Cannot refresh exited adopted process "${record.service.manifest.id}".`,
      );
    }
    record.verifiedMembersOnly ||= inspection.verifiedMembersOnly;
    for (const pid of inspection.excludedMemberPids ?? []) {
      record.excludedTreeMemberPids.add(pid);
    }
    retainFixtureMembers(record, inspection.members.filter((member) => !record.excludedTreeMemberPids.has(member.pid)));
    record.knownTreeMembers = restrictControlMembers(record, inspection.members);
    return;
  }
  const members = await captureOwnedProcessTreeMembers(
    {
      rootPid: record.pid,
      rootIdentity: record.rootIdentity,
      processGroup: record.processGroup,
    },
    options,
  );
  if (members.length > 0) {
    retainFixtureMembers(record, members);
    record.knownTreeMembers = restrictControlMembers(record, members);
  }
}

async function monitorManagedProcessTree(
  record: ManagedProcessRecord,
): Promise<void> {
  if (process.platform !== "win32") {
    return;
  }

  const serviceId = record.service.manifest.id;
  let refreshDelayMs = WINDOWS_TREE_MONITOR_REFRESH_DELAY_MS;
  while (
    managedProcesses.get(serviceId) === record &&
    !record.stopping &&
    !record.treeTerminationPromise
  ) {
    await adoptedProcessPollDelay(
      record.treeMonitorAbortController.signal,
      refreshDelayMs,
    );
    if (
      managedProcesses.get(serviceId) !== record ||
      record.stopping ||
      record.treeTerminationPromise ||
      record.treeMonitorAbortController.signal.aborted
    ) {
      return;
    }
    let inspectionFailed = false;
    try {
      if (!record.rootIdentity) {
        throw new Error(
          `Managed process "${serviceId}" has no verified root identity.`,
        );
      }
      const inspection = await inspectFixtureTree(record,
        record.rootIdentity,
        {
          deadlineMs: Date.now() + WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS,
          signal: record.treeMonitorAbortController.signal,
        },
      );
      record.verifiedMembersOnly ||= inspection.verifiedMembersOnly;
      for (const pid of inspection.excludedMemberPids ?? []) {
        record.excludedTreeMemberPids.add(pid);
      }
      if (inspection.members.length > 0) {
        if (inspection.rootStatus === "owned" && probeManagedChildHandle(record.child) === "owned") {
          retainFixtureMembers(record, inspection.members.filter((member) => !record.excludedTreeMemberPids.has(member.pid)));
        }
        record.knownTreeMembers = restrictControlMembers(record, inspection.members);
      }
    } catch {
      // Process inspection can fail transiently; retain the last verified snapshot.
      inspectionFailed = true;
    }
    refreshDelayMs = inspectionFailed
      ? WINDOWS_TREE_MONITOR_RETRY_DELAY_MS
      : WINDOWS_TREE_MONITOR_REFRESH_DELAY_MS;
  }
}

async function finalizeAdoptedProcessExit(
  record: AdoptedProcessRecord,
): Promise<void> {
  const serviceId = record.service.manifest.id;
  if (adoptedProcesses.get(serviceId) !== record || record.stopping) {
    return;
  }

  record.stopping = true;
  try {
    const deadlineMs = processControlDeadline(5_000);
    await withProcessControlDeadline(
      async (signal) => {
        const dependencies: Parameters<typeof terminateOwnedProcessTree>[2] = {
          deadlineMs,
          signal,
        };
        if (
          process.platform === "win32" &&
          record.knownTreeMembers.length > 0
        ) {
          const snapshot = await inspectKnownWindowsTreeMembers(
            record.rootIdentity,
            record.knownTreeMembers,
            deadlineMs,
            signal,
            record.verifiedMembersOnly,
            {
              inspectTree: (root, options) => inspectFixtureTree(record, root, options),
              excludedMemberPids: record.excludedTreeMemberPids,
            },
          );
          record.verifiedMembersOnly ||= snapshot.verifiedMembersOnly;
          retainFixtureMembers(record, snapshot.members);
          record.knownTreeMembers = restrictControlMembers(record, snapshot.members);
          dependencies.inspectProcess = snapshot.inspectProcess;
        }
        return await managedProcessTreeTerminator(
          {
            ...adoptedProcessTreeTarget(record),
            processGroup: { kind: "none", id: null },
            rootExitObserved: process.platform === "win32",
          },
          remainingProcessControlMs(deadlineMs),
          dependencies,
        );
      },
      { deadlineMs },
    );
  } catch (error) {
    record.stopping = false;
    throw error;
  }
  await withSerializedWorkspaceFinalization(record.workspaceRoot, async () => {
    await transitionProcessOwnership(
      record.workspaceRoot,
      "service",
      serviceId,
      "stopped",
      "not_running",
      record.pid,
    );

    const current = getLifecycleState(serviceId);
    if (current.running && current.runtime.pid === record.pid) {
      const finishedAt = new Date().toISOString();
      const startedAtMs = current.runtime.startedAt
        ? Date.parse(current.runtime.startedAt)
        : Number.NaN;
      const durationMs = Number.isFinite(startedAtMs)
        ? Math.max(0, Date.parse(finishedAt) - startedAtMs)
        : 0;
      const next = setLifecycleState(serviceId, {
        ...current,
        running: false,
        runtime: {
          ...current.runtime,
          pid: null,
          finishedAt,
          exitCode: null,
          lastTermination: "exited",
          metrics: {
            ...current.runtime.metrics,
            exitCount: current.runtime.metrics.exitCount + 1,
            totalRunDurationMs:
              current.runtime.metrics.totalRunDurationMs + durationMs,
            lastRunDurationMs: durationMs,
          },
        },
      });
      await writeServiceState(record.service, next);
    }
    adoptedProcesses.delete(serviceId);
  });
}

async function monitorAdoptedProcess(
  record: AdoptedProcessRecord,
): Promise<void> {
  const serviceId = record.service.manifest.id;
  while (adoptedProcesses.get(serviceId) === record && !record.stopping) {
    await adoptedProcessPollDelay(
      record.monitorAbortController.signal,
      process.platform === "win32"
        ? WINDOWS_TREE_MONITOR_REFRESH_DELAY_MS
        : ADOPTED_PROCESS_POLL_INTERVAL_MS,
    );
    if (adoptedProcesses.get(serviceId) !== record || record.stopping) {
      return;
    }

    let status: Awaited<ReturnType<typeof classifyRegisteredProcess>>;
    try {
      const ownership = await findProcessOwnership(
        record.workspaceRoot,
        "service",
        serviceId,
      );
      if (!ownership) {
        throw new Error(
          `Process ownership is missing for adopted service "${serviceId}".`,
        );
      }
      status = await classifyRegisteredProcess(ownership, {
        deadlineMs: Date.now() + WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS,
        signal: record.monitorAbortController.signal,
      });
    } catch {
      // Process inspection can fail transiently; retain durable ownership and retry.
      continue;
    }

    if (status === "owned") {
      try {
        await refreshAdoptedProcessTreeMembers(record, {
          deadlineMs: Date.now() + WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS,
          signal: record.monitorAbortController.signal,
        });
      } catch {
        // Retain the last verified tree snapshot and retry process inspection.
      }
      continue;
    }
    if (status === "not_running" || status === "identity_mismatch") {
      await finalizeAdoptedProcessExit(record);
      return;
    }
  }
}

export async function beginManagedProcessStop(
  serviceId: string,
  deadlineMs?: number,
): Promise<boolean> {
  const record = managedProcesses.get(serviceId);
  if (record) {
    if (deadlineMs !== undefined) {
      const priorDeadlineExpired =
        record.stopDeadlineMs !== null &&
        remainingProcessControlMs(record.stopDeadlineMs) <= 0;
      record.stopDeadlineMs =
        priorDeadlineExpired && record.treeTerminationPromise === null
          ? deadlineMs
          : Math.min(record.stopDeadlineMs ?? deadlineMs, deadlineMs);
    }
    record.stopping = true;
    record.treeMonitorAbortController.abort();
    // This monitor only maintains a best-effort tree snapshot. Its in-flight
    // native inspection has its own timeout, so waiting for it here could
    // consume the caller-owned deadline before authoritative termination starts.
    if (record.workspaceRoot && !record.stoppingPersisted) {
      await withProcessControlDeadline(
        async () =>
          await transitionProcessOwnership(
            record.workspaceRoot as string,
            "service",
            serviceId,
            "stopping",
            undefined,
            record.child.pid,
          ),
        { deadlineMs: record.stopDeadlineMs ?? deadlineMs },
      );
      record.stoppingPersisted = true;
    }
    return true;
  }

  const adopted = adoptedProcesses.get(serviceId);
  if (adopted) {
    adopted.stopping = true;
    adopted.monitorAbortController.abort();
    // As above, cancellation requests monitor quiescence without allowing a
    // best-effort inspection to spend the stop operation's deadline.
    if (!adopted.stoppingPersisted) {
      await withProcessControlDeadline(
        async () =>
          await transitionProcessOwnership(
            adopted.workspaceRoot,
            "service",
            serviceId,
            "stopping",
            undefined,
            adopted.pid,
          ),
        { deadlineMs },
      );
      adopted.stoppingPersisted = true;
    }
    return true;
  }

  return false;
}

export async function adoptManagedProcess(
  options: AdoptManagedProcessOptions,
): Promise<ManagedProcessHandle> {
  observeFixtureStartupPath("action", "adopt", options.service.manifest.id);
  try {
    const result = await adoptManagedProcessInternal(options);
    observeFixtureStartupPath("outcome", "adopted", options.service.manifest.id);
    return result;
  } catch (error) {
    observeFixtureStartupPath("outcome", "failed", options.service.manifest.id);
    throw error;
  }
}

async function adoptManagedProcessInternal(options: AdoptManagedProcessOptions): Promise<ManagedProcessHandle> {
  const { service, pid, startedAt, command, workspaceRoot } = options;
  const serviceId = service.manifest.id;

  const priorFinalizer = managedProcessFinalizers.get(serviceId);
  if (priorFinalizer) {
    await waitForManagedProcessFinalization(serviceId);
  }

  if (managedProcesses.has(serviceId) || adoptedProcesses.has(serviceId)) {
    throw new Error(`Service "${serviceId}" already has a managed process.`);
  }

  const status = await reconcileRegisteredProcess(
    workspaceRoot,
    "service",
    serviceId,
  );
  if (status !== "owned") {
    throw new Error(
      `Cannot adopt service "${serviceId}" process ${pid}: persisted owner status is ${status}.`,
    );
  }
  const ownership = await findProcessOwnership(
    workspaceRoot,
    "service",
    serviceId,
  );
  if (!ownership?.identity || ownership.pid !== pid) {
    throw new Error(
      `Cannot adopt service "${serviceId}" process ${pid}: verified ownership evidence is missing.`,
    );
  }

  const record: AdoptedProcessRecord = {
    service,
    pid,
    startedAt,
    command,
    stopping: false,
    stoppingPersisted: false,
    workspaceRoot,
    rootIdentity: ownership.identity,
    processGroup: ownership.processGroup,
    knownTreeMembers: [],
    excludedTreeMemberPids: new Set<number>(),
    monitorAbortController: new AbortController(),
  };
  observeFixtureStartupPath("enrollment", "adopted", serviceId);
  observeFixtureRecord(record);
  await refreshAdoptedProcessTreeMembers(record);
  adoptedProcesses.set(serviceId, record);
  trackManagedProcessFinalizer(
    serviceId,
    pid,
    monitorAdoptedProcess(record),
    workspaceRoot,
  );

  return {
    pid,
    startedAt,
    command,
    logs: getServiceRuntimeLogPaths(
      service.serviceRoot,
      buildServiceRuntimeLogRunId(startedAt),
    ),
  };
}

export async function startManagedProcess(
  options: StartProcessOptions,
): Promise<ManagedProcessHandle> {
  const {
    service,
    executionPlan,
    sharedGlobalEnv,
    resolvedPorts,
    secureEnv,
    variableResolution,
    workspaceRoot,
    runtimeGenerationId,
    runtimeInstanceId,
    allocationRevision,
    onExit,
  } = options;
  const serviceId = service.manifest.id;

  const priorFinalizer = managedProcessFinalizers.get(serviceId);
  if (priorFinalizer) {
    await waitForManagedProcessFinalization(serviceId);
  }

  if (managedProcesses.has(serviceId) || adoptedProcesses.has(serviceId)) {
    throw new Error(`Service "${serviceId}" already has a managed process.`);
  }
  if (workspaceRoot) {
    const persistedStatus = await reconcileRegisteredProcess(
      workspaceRoot,
      "service",
      serviceId,
    );
    if (persistedStatus === "owned") {
      throw new Error(
        `Service "${serviceId}" already has a verified process in the workspace ownership registry.`,
      );
    }
    if (persistedStatus === "unknown_owner") {
      throw new Error(
        `Service "${serviceId}" has an unverifiable persisted process owner; refusing to launch a replacement.`,
      );
    }
  }

  const { executable, args, workingDirectory, environment } =
    resolveManagedProcessLaunch(
      service,
      executionPlan,
      sharedGlobalEnv,
      resolvedPorts,
      secureEnv,
      variableResolution,
    );
  const command = buildCommandString(executable, args);
  const startedAt = new Date().toISOString();
  const { paths: logPaths, streams: logStreams } =
    await prepareRuntimeLogStreams(service.serviceRoot, startedAt);
  const terminalConfig = serviceTerminalConfig(service);
  let terminalOwner: TerminalOwner | null = null;
  if (terminalConfig && workspaceRoot && runtimeGenerationId) {
    // Provenance is captured before the native helper starts. Unproven embedded
    // callers retain their legacy attachment behavior and receive no v2 grant.
    try {
      const serviceRoot = await realpath(service.serviceRoot);
      const directory = await lstat(serviceRoot);
      if (directory.isDirectory() && !directory.isSymbolicLink()) terminalOwner = {
        workspaceRoot: await realpath(workspaceRoot), serviceRoot,
        serviceRootIdentity: `${directory.dev}:${directory.ino}`, generation: runtimeGenerationId,
      };
    } catch { /* The v2 route fails closed when owner provenance is unavailable. */ }
  }
  const terminalHelper = terminalConfig ? (await resolvePtyHelper()) ?? "" : "";
  if (terminalConfig && !terminalHelper) {
    await closeRuntimeLogStreams(logStreams);
    throw new ManagedProcessStartError(
      "launch_state_creation",
      new Error("No PTY helper is available for a service with terminal.enabled. Set SERVICE_LASSO_PTY_HELPER or ship the bundled native/pty helper for this platform."),
    );
  }
  const spawnExecutable = terminalConfig ? terminalHelper : executable;
  const spawnArgs = terminalConfig
    ? [
        "--rows",
        String(terminalConfig.rows),
        "--cols",
        String(terminalConfig.cols),
        "--cwd",
        workingDirectory,
        "--",
        executable,
        ...args,
      ]
    : args;
  const stdinEnabled = serviceEnablesStdin(service) || Boolean(terminalConfig);

  let approvedLaunchFiles: readonly ManagedLaunchFileBinding[] = [];
  try {
    approvedLaunchFiles = (await options.verifyBeforeSpawn?.()) ?? [];
  } catch (error) {
    let failure = error;
    await closeRuntimeLogStreams(logStreams).catch((closeError) => {
      failure = new AggregateError(
        [error, closeError],
        "Prelaunch verification and runtime log closure failed.",
      );
    });
    throw new ManagedProcessStartError("prelaunch_verification", failure);
  }
  const useWindowsManagedLauncher =
    process.platform === "win32" && Boolean(workspaceRoot) && !terminalConfig;
  let windowsManagedLaunchState: WindowsManagedLaunchState | null = null;
  try {
    windowsManagedLaunchState = useWindowsManagedLauncher
      ? await createWindowsManagedLaunchState(
          executable,
          args,
          workingDirectory,
          environment,
          approvedLaunchFiles,
          workspaceRoot as string,
          options.guardedExecutableLaunch === true ||
            options.verifyBeforeSpawn !== undefined,
        )
      : null;
    await managedProcessLaunchStateCreatedHook?.();
  } catch (error) {
    let failure = error;
    await closeRuntimeLogStreams(logStreams).catch((closeError) => {
      failure = new AggregateError(
        [error, closeError],
        "Launch state creation and runtime log closure failed.",
      );
    });
    throw new ManagedProcessStartError("launch_state_creation", failure);
  }
  let child: ManagedChildHandle | null = null;
  let exitPromise: Promise<{
    exitCode: number | null;
    signal: NodeJS.Signals | null;
  }> | null = null;
  try {
    if (windowsManagedLaunchState) {
      await verifyWindowsManagedLauncherIntegrity(
        windowsManagedLaunchState.launcherExecutable,
      );
      child = managedProcessSpawner(
        windowsManagedLaunchState.launcherExecutable,
        [],
        {
          cwd: workingDirectory,
          env: windowsManagedLaunchState.environment,
          stdio: [stdinEnabled ? "pipe" : "ignore", "pipe", "pipe"],
          // Keep the bootstrap out of libuv's kill-on-close job. That job allows
          // silent breakaway, so a runtime crash would kill only the bootstrap
          // and orphan its managed chain. Detached, the whole chain survives
          // like a detached POSIX service and recovery can adopt or stop it.
          detached: true,
          windowsHide: true,
        },
      );
    } else {
      child = managedProcessSpawner(spawnExecutable, spawnArgs, {
        cwd: workingDirectory,
        env: environment,
        stdio: [stdinEnabled ? "pipe" : "ignore", "pipe", "pipe"],
        detached: process.platform !== "win32",
        windowsHide: true,
      });
    }

    const spawnedChild = child;
    exitPromise = new Promise<{
      exitCode: number | null;
      signal: NodeJS.Signals | null;
    }>((resolve) => {
      // `close` reports that stdio streams have closed, which is not a
      // process-ownership boundary for detached POSIX services.  A managed
      // service may close or replace its inherited streams while its verified
      // root PID remains live.  Only the child `exit` event can authorize
      // lifecycle finalization and process-tree cleanup.
      spawnedChild.once("exit", (exitCode, signal) => {
        resolve({
          exitCode: typeof exitCode === "number" ? exitCode : null,
          signal,
        });
      });
    });

    await waitForManagedProcessSpawn(spawnedChild);
  } catch (error) {
    const cleanupErrors: unknown[] = [];
    await containUnenrolledManagedProcessWrapper(child, exitPromise).catch(
      (cleanupError) => cleanupErrors.push(cleanupError),
    );
    await closeRuntimeLogStreams(logStreams).catch((cleanupError) =>
      cleanupErrors.push(cleanupError),
    );
    await removeWindowsManagedLaunchState(windowsManagedLaunchState).catch(
      (cleanupError) => cleanupErrors.push(cleanupError),
    );
    throw new ManagedProcessStartError(
      "wrapper_spawn",
      cleanupErrors.length > 0
        ? new AggregateError(
            [error, ...cleanupErrors],
            "Managed process wrapper spawn and cleanup failed.",
          )
        : error,
    );
  }

  if (!child || !exitPromise) {
    throw new Error(
      "Managed process wrapper spawn completed without a child handle.",
    );
  }

  const rootPid = child.pid ?? 0;
  const processGroup = windowsManagedLaunchState
    ? { kind: "windows-job" as const, id: String(rootPid) }
    : createSpawnProcessGroup(rootPid);
  const rootInspection =
    rootPid > 0 && !workspaceRoot
      ? await managedProcessRootInspector(rootPid)
      : null;
  let rootIdentity =
    rootInspection?.status === "running" ? rootInspection.identity : null;

  const record: ManagedProcessRecord = {
    child,
    service,
    startedAt,
    command,
    stopping: false,
    stoppingPersisted: false,
    exitCode: null,
    exitSignal: null,
    logs: logPaths,
    logStreams,
    stdoutBuffer: "",
    stderrBuffer: "",
    launcherProgressToken: windowsManagedLaunchState?.progressToken ?? null,
    launcherProgressPhase: null,
    launcherPayloadFailureBoundary: null,
    launcherPayloadDiagnosticCount: 0,
    launcherPayloadDiagnosticInvalid: false,
    variableCapturePromise: Promise.resolve(),
    workspaceRoot: workspaceRoot ?? null,
    rootIdentity,
    processGroup,
    knownTreeMembers: [],
    excludedTreeMemberPids: new Set<number>(),
    treeMonitorPromise: Promise.resolve(),
    treeMonitorAbortController: new AbortController(),
    treeTerminationPromise: null,
    stopDeadlineMs: null,
    exitPromise,
    logCapturePromise: Promise.resolve(),
    finalizePromise: Promise.resolve(),
  };
  observeFixtureStartupPath("enrollment", "managed", serviceId);
  observeFixtureRecord(record);
  if (terminalConfig) {
    attachTerminalCapture(record, terminalConfig, terminalOwner);
  } else {
    attachRuntimeLogCapture(record);
  }

  let managedRecordActivated = false;
  const activateManagedRecord = () => {
    if (managedRecordActivated) {
      return;
    }
    managedRecordActivated = true;
    managedProcesses.set(serviceId, record);
    record.treeMonitorPromise = managedProcessTreeMonitor(record).catch(
      () => undefined,
    );
    const logFinalizePromise = record.logCapturePromise;
    const lifecycleFinalizePromise = exitPromise.then(
      async ({ exitCode, signal }) => {
        const finalizationDeadlineMs =
          record.stopDeadlineMs !== null &&
          remainingProcessControlMs(record.stopDeadlineMs) > 0
            ? record.stopDeadlineMs
            : processControlDeadline(
                UNEXPECTED_PROCESS_FINALIZATION_TIMEOUT_MS,
              );
        await terminateManagedProcessTree(
          record,
          UNEXPECTED_PROCESS_FINALIZATION_TIMEOUT_MS,
          true,
          true,
          finalizationDeadlineMs,
        );
        await new Promise<void>((resolve) => setImmediate(resolve));
        record.exitCode = exitCode;
        record.exitSignal = signal;

        const finalizeLifecycle = async () => {
          if (record.workspaceRoot) {
            await transitionProcessOwnership(
              record.workspaceRoot,
              "service",
              serviceId,
              "stopped",
              "not_running",
              child.pid,
            );
          }

          const current = managedProcesses.get(serviceId);
          if (current?.child === child) {
            managedProcesses.delete(serviceId);
            closeTerminalSession(serviceId);
          }

          if (onExit) {
            await onExit({
              service,
              exitCode,
              signal,
              wasStopping: record.stopping,
            });
          }
        };
        if (record.workspaceRoot) {
          await withSerializedWorkspaceFinalization(
            record.workspaceRoot,
            finalizeLifecycle,
          );
        } else {
          await finalizeLifecycle();
        }
      },
    );
    record.finalizePromise = Promise.all([
      logFinalizePromise,
      lifecycleFinalizePromise,
    ]).then(() => undefined);
    trackManagedProcessFinalizer(
      serviceId,
      child.pid ?? null,
      record.finalizePromise,
      workspaceRoot ?? null,
    );
  };

  if (workspaceRoot) {
    let startFailurePhase: ManagedProcessStartFailurePhase =
      "ownership_enrollment";
    try {
      startFailurePhase = "ownership_enrollment";
      await managedProcessEnrollmentHook?.enroll?.(child);
      const network = buildServiceNetwork(
        service,
        sharedGlobalEnv,
        resolvedPorts,
      );
      startFailurePhase = "ownership_recording";
      const ownership = await recordProcessOwnership(workspaceRoot, {
        ownerType: "service",
        ownerId: serviceId,
        serviceId,
        generationId: runtimeGenerationId,
        runtimeInstanceId,
        pid: child.pid ?? 0,
        ownerRoot: service.serviceRoot,
        allocationRevision,
        ports: resolvedPorts,
        endpoints: network.endpoints
          .filter(
            (endpoint): endpoint is typeof endpoint & { url: string } =>
              typeof endpoint.url === "string",
          )
          .map((endpoint) => ({ name: endpoint.label, url: endpoint.url })),
        lifecycleState: "launching",
        source: "spawn",
        processGroup,
        verifyInspectedProcess: (identity) => {
          if (probeManagedChildHandle(child) !== "owned") {
            return false;
          }
          rootIdentity = identity;
          record.rootIdentity = identity;
          retainFixtureMembers(record, [identity]);
          return true;
        },
      });
      if (!ownership.identity) {
        throw new Error(
          `Cannot start managed process "${serviceId}": verified ownership identity is missing.`,
        );
      }
      rootIdentity = ownership.identity;
      record.rootIdentity = ownership.identity;
      if (process.platform !== "win32" || probeManagedChildHandle(child) === "owned") {
        retainFixtureMembers(record, [ownership.identity]);
      }
      if (process.platform === "win32") {
        startFailurePhase = "initial_tree_inspection";
        const initialTree = await inspectFixtureTree(record,
          ownership.identity,
          {
            deadlineMs: Date.now() + WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS,
          },
        );
        record.verifiedMembersOnly ||= initialTree.verifiedMembersOnly;
        record.knownTreeMembers = restrictControlMembers(record, initialTree.members);
        if (
          initialTree.rootStatus !== "owned" ||
          probeManagedChildHandle(child) !== "owned"
        ) {
          throw new Error(
            `Cannot start managed process "${serviceId}": root exited during ownership enrollment.`,
          );
        }
        retainFixtureMembers(record, initialTree.members);
        if (windowsManagedLaunchState) {
          startFailurePhase = "launch_file_binding";
          try {
            await bindWindowsManagedLauncherFiles(
              child,
              windowsManagedLaunchState,
              async (deadlineMs) => {
                if (probeManagedChildHandle(child) !== "owned") {
                  // This is deliberately only the log/parser receipt. The
                  // lifecycle finalizer can include registry and containment
                  // work, so awaiting it here would turn a bounded launcher
                  // diagnostic into an unbounded lifecycle wait.
                  await settleWindowsManagedLauncherStderr(child, deadlineMs);
                  await withProcessControlDeadline(
                    async () => await record.logCapturePromise,
                    { deadlineMs },
                  );
                }
                return {
                  phase: record.launcherProgressPhase,
                  payloadFailureBoundary:
                    managedLauncherPayloadDiagnostic(record) ?? "unknown",
                };
              },
            );
          } finally {
            // A native payload rejection can publish its one authenticated
            // terminal record after the launcher handle has transitioned out
            // of the owned state. Keep the in-memory authentication token
            // until the already-attached stderr capture has reached its
            // terminal boundary, otherwise a delayed final chunk is reduced
            // to an indistinguishable untrusted record. A live launcher does
            // not retain the token past file binding.
            if (probeManagedChildHandle(child) === "owned") {
              record.launcherProgressToken = null;
            } else {
              void record.logCapturePromise.finally(() => {
                record.launcherProgressToken = null;
              });
            }
            windowsManagedLaunchState.progressToken = "";
            delete windowsManagedLaunchState.environment
              .SERVICE_LASSO_MANAGED_LAUNCH_PROGRESS_TOKEN;
          }
          startFailurePhase = "binding_revalidation";
          const confirmedLaunchFiles =
            (await options.verifyBeforeSpawn?.()) ?? [];
          if (
            !sameManagedLaunchFileBindings(
              approvedLaunchFiles,
              confirmedLaunchFiles,
            )
          ) {
            throw new Error(
              `Cannot start managed process "${serviceId}": executable bindings changed during enrollment.`,
            );
          }
          startFailurePhase = "target_acknowledgement";
          await continueWindowsManagedLauncher(
            child,
            windowsManagedLaunchState,
          );
          startFailurePhase = "post_release_hook";
          await managedProcessAfterReleaseHook?.();
        }
        startFailurePhase = "stabilization_delay";
        await adoptedProcessPollDelay(undefined);
        startFailurePhase = "stabilized_tree_inspection";
        const stabilizedTree = await inspectFixtureTree(record,
          ownership.identity,
          {
            deadlineMs: Date.now() + WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS,
          },
        );
        record.verifiedMembersOnly ||= stabilizedTree.verifiedMembersOnly;
        const excluded = record.excludedTreeMemberPids;
        record.knownTreeMembers = restrictControlMembers(record, mergeProcessFingerprints(
          initialTree.members,
          stabilizedTree.members,
        ).filter((member) => !excluded.has(member.pid)));
        if (
          stabilizedTree.rootStatus !== "owned" ||
          probeManagedChildHandle(child) !== "owned"
        ) {
          throw new Error(
            `Cannot start managed process "${serviceId}": root exited during ownership enrollment.`,
          );
        }
        retainFixtureMembers(record, record.knownTreeMembers);
        startFailurePhase = "launch_state_cleanup";
        await removeWindowsManagedLaunchState(windowsManagedLaunchState);
        windowsManagedLaunchState = null;
      }
    } catch (error) {
      const earlyPayloadFailureBoundary =
        managedLauncherPayloadDiagnostic(record);
      const startError =
        error instanceof ManagedProcessStartError
          ? error
          : new ManagedProcessStartError(
              earlyPayloadFailureBoundary
                ? "launcher_payload_validation"
                : startFailurePhase,
              error,
              earlyPayloadFailureBoundary,
            );
      const classifiedStartFailurePhase =
        managedProcessStartFailurePhase(startError) ?? startFailurePhase;
      let containmentError: unknown = null;
      if (rootIdentity) {
        const verifiedRootIdentity = rootIdentity;
        if (
          process.platform === "win32" &&
          record.knownTreeMembers.length === 0
        ) {
          const emergencyTree = await inspectFixtureTree(record,
            verifiedRootIdentity,
            {
              deadlineMs:
                Date.now() + WINDOWS_TREE_MONITOR_INSPECTION_TIMEOUT_MS,
            },
          ).catch(() => null);
          if (emergencyTree) {
            record.verifiedMembersOnly ||= emergencyTree.verifiedMembersOnly;
            if (emergencyTree.rootStatus === "owned" && probeManagedChildHandle(child) === "owned") {
              retainFixtureMembers(record, emergencyTree.members);
            }
            record.knownTreeMembers = restrictControlMembers(record, emergencyTree.members);
          }
        }
        const rootStatus = probeManagedChildHandle(child);
        try {
          const containmentDeadlineMs = processControlDeadline(5_000);
          await withProcessControlDeadline(
            async (signal) => {
              const dependencies: Parameters<
                typeof terminateOwnedProcessTree
              >[2] = {
                deadlineMs: containmentDeadlineMs,
                signal,
              };
              if (
                process.platform === "win32" &&
                record.knownTreeMembers.length > 0
              ) {
                const snapshot = await inspectKnownWindowsTreeMembers(
                  verifiedRootIdentity,
                  record.knownTreeMembers,
                  containmentDeadlineMs,
                  signal,
                  record.verifiedMembersOnly,
                  {
                    inspectTree: (root, options) => inspectFixtureTree(record, root, options),
                    excludedMemberPids: record.excludedTreeMemberPids,
                  },
                );
                record.verifiedMembersOnly ||= snapshot.verifiedMembersOnly;
                retainFixtureMembers(record, snapshot.members);
                record.knownTreeMembers = restrictControlMembers(record, snapshot.members);
                dependencies.inspectProcess = snapshot.inspectProcess;
              }
              const target: Parameters<typeof managedProcessTreeTerminator>[0] =
                {
                  rootPid,
                  rootIdentity: verifiedRootIdentity,
                  processGroup,
                  knownMembers: record.knownTreeMembers,
                  verifiedMembersOnly: record.verifiedMembersOnly,
                  rootExitObserved: rootStatus === "exited",
                  rootOwnershipProbe: () => probeManagedChildHandle(child),
                  forceImmediately: process.platform === "win32",
                  preferFastWindowsRootIdentity: process.platform === "win32",
                };
              if (
                process.platform !== "win32" ||
                !windowsManagedLaunchState ||
                classifiedStartFailurePhase !== "target_acknowledgement"
              ) {
                return await managedProcessTreeTerminator(
                  target,
                  remainingProcessControlMs(containmentDeadlineMs),
                  dependencies,
                );
              }

              // This verified launcher exits through job containment before releasing
              // approved files. A slow taskkill must not obscure that completion.
              await observeNativeAcknowledgementContainment({
                signal,
                nativeObservationMs: Math.floor(
                  remainingProcessControlMs(containmentDeadlineMs) / 2,
                ),
                exit: exitPromise,
                terminate: (helperSignal) =>
                  managedProcessTreeTerminator(
                    target,
                    remainingProcessControlMs(containmentDeadlineMs),
                    { ...dependencies, signal: helperSignal },
                  ),
                verifyStopped: async () =>
                  await verifyNativeAcknowledgementFinalContainment(
                    record,
                    verifiedRootIdentity,
                    containmentDeadlineMs,
                    signal,
                  ),
              });
            },
            { deadlineMs: containmentDeadlineMs },
          );
        } catch (cleanupError) {
          containmentError = cleanupError;
        }
      } else if (child.exitCode === null && child.signalCode === null) {
        if (!child.kill("SIGKILL")) {
          containmentError = new Error(
            "Managed launch wrapper could not be terminated after ownership enrollment failed.",
          );
        }
      }
      const launchStateCleanupErrors: unknown[] = [];
      await removeWindowsManagedLaunchState(windowsManagedLaunchState).catch(
        (cleanupError) => {
          launchStateCleanupErrors.push(cleanupError);
        },
      );
      windowsManagedLaunchState = null;
      if (!containmentError) {
        try {
          const exitDeadlineMs = processControlDeadline(5_000);
          await withProcessControlDeadline(async () => await exitPromise, {
            deadlineMs: exitDeadlineMs,
          });
          await withProcessControlDeadline(
            async () => await record.finalizePromise,
            { deadlineMs: exitDeadlineMs },
          );
        } catch (exitError) {
          containmentError = exitError;
        }
      }
      if (containmentError) {
        activateManagedRecord();
        throw new ManagedProcessEnrollmentContainmentError(
          [startError, containmentError, ...launchStateCleanupErrors],
          `Cannot start managed process "${serviceId}": ownership enrollment and containment both failed.`,
          {
            pid: child.pid ?? 0,
            startedAt,
            command,
            logs: logPaths,
          },
          classifiedStartFailurePhase,
        );
      }
      await transitionProcessOwnership(
        workspaceRoot,
        "service",
        serviceId,
        "stopped",
        "not_running",
        rootPid,
      );
      if (launchStateCleanupErrors.length > 0) {
        throw new ManagedProcessStartError(
          classifiedStartFailurePhase,
          new AggregateError(
            [startError, ...launchStateCleanupErrors],
            `Cannot start managed process "${serviceId}": launch-state cleanup also failed.`,
          ),
        );
      }
      throw startError;
    }
  }

  activateManagedRecord();

  return {
    pid: child.pid ?? 0,
    startedAt,
    command,
    logs: logPaths,
  };
}

async function inspectFixtureTree(
  record: ManagedProcessRecord | AdoptedProcessRecord,
  ...args: Parameters<typeof inspectWindowsProcessTree>
): Promise<Awaited<ReturnType<typeof inspectWindowsProcessTree>>> {
  // Inspection is provisional. Only the caller's accepted assignment may
  // augment fixture authority, after native/root/held-child/lifetime checks.
  const inspection = await managedWindowsTreeInspector(...args);
  record.verifiedMembersOnly ||= inspection.verifiedMembersOnly;
  // These are native control restrictions, independent of fixture observers.
  // Persist them before every caller can assign or assemble a control target.
  for (const pid of inspection.excludedMemberPids ?? []) record.excludedTreeMemberPids.add(pid);
  record.knownTreeMembers = record.knownTreeMembers.filter(member => !record.excludedTreeMemberPids.has(member.pid));
  const allowedMembers = inspection.members.filter(member => !record.excludedTreeMemberPids.has(member.pid));
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS === "1" || record.fixtureCustodyMembers) {
    record.fixtureExcludedMemberPids ??= new Set();
    for (const pid of inspection.excludedMemberPids ?? []) record.fixtureExcludedMemberPids.add(pid);
  }
  return { ...inspection, members: allowedMembers,
    excludedMemberPids: [...record.excludedTreeMemberPids] };
}

function restrictControlMembers(
  record: ManagedProcessRecord | AdoptedProcessRecord,
  members: ProcessFingerprint[],
): ProcessFingerprint[] {
  if (process.platform !== "win32") return members;
  return members.filter(member => !record.excludedTreeMemberPids.has(member.pid)).map(member => {
    const expected = record.knownTreeMembers.find(prior => prior.pid === member.pid);
    // Reject replacement authority for a conflicting lifetime. Keep the prior
    // expected fingerprint so the next actual signal-time probe must refuse a
    // recycled PID. This is control expectation, never a fresh running receipt.
    return expected && classifyProcessIdentity(expected, { status: "running", identity: member }, process.platform) !== "owned"
      ? expected : member;
  });
}

function retainFixtureMembers(
  record: ManagedProcessRecord | AdoptedProcessRecord,
  members: ProcessFingerprint[],
): void {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS === "1" || record.fixtureCustodyMembers) {
    const accepted = members.filter((member) => !record.excludedTreeMemberPids.has(member.pid) &&
      !record.fixtureExcludedMemberPids?.has(member.pid));
    const prior = unionProcessFingerprints(record.fixtureCustodyMembers ?? record.fixtureAcceptedMembers ?? [],
      record.rootIdentity ? [record.rootIdentity] : []);
    // A rejected fingerprint never acquires authority. Earlier accepted
    // lifetimes survive both production exclusion and record deletion.
    const nonconflicting = accepted.filter((member) => !prior.some((expected) => expected.pid === member.pid &&
      classifyProcessIdentity(expected, { status: "running", identity: member }, process.platform) !== "owned"));
    // A conflicting A cannot discard independently accepted B. Earlier A stays
    // in private history; the rejected new A never acquires authority.
    record.fixtureAcceptedMembers = unionProcessFingerprints(prior, nonconflicting).map((member) => ({ ...member }));
    if (record.fixtureCustodyMembers) {
      record.fixtureCustodyMembers = unionProcessFingerprints(record.fixtureCustodyMembers, nonconflicting)
        .map((member) => ({ ...member }));
    }
  }
}

function observeFixtureRecord(record: ManagedProcessRecord | AdoptedProcessRecord): void {
  const observer = managedProcessEnrollmentHook?.custody;
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1" || !observer) return;
  record.fixtureCustodyMembers = record.rootIdentity ? [{ ...record.rootIdentity }] : [];
  // Observers must not change enrollment, compensation or production control.
  // The fixture's failure callback makes teardown fail closed without exposing
  // the observer exception or interrupting production compensation.
  try {
    observer(record.service.manifest.id,
      () => (record.fixtureCustodyMembers ?? []).map((member) => ({ ...member })));
  } catch {
    try { managedProcessEnrollmentHook?.custodyFailure?.(); } catch {
      // Both callbacks are observational; runtime enrollment continues.
    }
  }
}

// Test-only private history. Each authoritative assignment has already appended
// to this union; the reader retains that history across replacement/deletion.
export function retainManagedProcessCustodyForTest(serviceId: string): () => ProcessFingerprint[] {
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error("Managed custody test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
  }
  const record = managedProcesses.get(serviceId) ?? adoptedProcesses.get(serviceId);
  if (record) {
    record.fixtureCustodyMembers ??= [];
    // A late reader can activate the last accepted fixture snapshot, never a
    // provisional production assignment that a caller later rejected.
    retainFixtureMembers(record, record.fixtureAcceptedMembers ?? []);
  }
  return () => record ? (record.fixtureCustodyMembers ?? []).map((member) => ({ ...member })) : [];
}

export async function stopManagedProcess(
  serviceId: string,
  timeoutMs = DEFAULT_MANAGED_PROCESS_STOP_TIMEOUT_MS,
  options: { newWindowsInspectionEpisode?: boolean } = {},
): Promise<{ exitCode: number | null; signal: NodeJS.Signals | null } | null> {
  const record = managedProcesses.get(serviceId);
  if (!record) {
    return await stopAdoptedProcess(serviceId, timeoutMs, options);
  }

  const deadlineMs = processControlDeadline(timeoutMs);
  await beginManagedProcessStop(serviceId, deadlineMs);
  await terminateManagedProcessTree(
    record,
    timeoutMs,
    false,
    false,
    deadlineMs,
    options,
  );
  const result = await withProcessControlDeadline(
    async () => await record.exitPromise,
    { deadlineMs },
  );
  await waitForManagedProcessFinalization(serviceId, deadlineMs);

  return result;
}

async function waitForAdoptedProcessExit(
  record: AdoptedProcessRecord,
  timeoutMs: number,
): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const ownership = await findProcessOwnership(
      record.workspaceRoot,
      "service",
      record.service.manifest.id,
    );
    if (!ownership) {
      return true;
    }
    const status = await classifyRegisteredProcess(ownership);
    if (status === "not_running" || status === "identity_mismatch") {
      return true;
    }
    if (status === "unknown_owner") {
      throw new Error(
        `Cannot verify adopted service "${record.service.manifest.id}" process owner during stop.`,
      );
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  return false;
}

async function stopAdoptedProcess(
  serviceId: string,
  timeoutMs: number,
  options: { newWindowsInspectionEpisode?: boolean } = {},
): Promise<{ exitCode: number | null; signal: NodeJS.Signals | null } | null> {
  const record = adoptedProcesses.get(serviceId);
  if (!record) {
    return null;
  }

  const deadlineMs = processControlDeadline(timeoutMs);
  const finalizer = managedProcessFinalizers.get(serviceId);
  await beginManagedProcessStop(serviceId, deadlineMs);
  let terminationTarget = adoptedProcessTreeTarget(record);
  const terminationDependencies: Parameters<
    typeof terminateOwnedProcessTree
  >[2] = { deadlineMs };
  if (process.platform !== "win32") {
    // POSIX process-group signaling needs this fresh registry check before it
    // targets a numeric group. Windows uses one native full-tree snapshot below
    // as the immediate pre-taskkill root and member classification.
    const ownership = await withProcessControlDeadline(
      async () =>
        await findProcessOwnership(record.workspaceRoot, "service", serviceId),
      { deadlineMs },
    );
    const status = ownership
      ? await withProcessControlDeadline(
          async (signal) =>
            await classifyRegisteredProcess(ownership, { deadlineMs, signal }),
          { deadlineMs },
        )
      : "not_running";
    if (status === "unknown_owner") {
      throw new Error(
        `Cannot stop service "${serviceId}" because its adopted process owner is unverifiable.`,
      );
    }
    if (status !== "owned") {
      terminationTarget = {
        ...terminationTarget,
        processGroup: { kind: "none" as const, id: null },
      };
    }
  } else if (record.knownTreeMembers.length > 0 || options.newWindowsInspectionEpisode) {
    await withProcessControlDeadline(
      async (signal) => {
        const snapshot = await inspectKnownWindowsTreeMembers(
          record.rootIdentity,
          record.knownTreeMembers,
          deadlineMs,
          signal,
          record.verifiedMembersOnly,
          {
            inspectTree: (root, options) => inspectFixtureTree(record, root, options),
            excludedMemberPids: record.excludedTreeMemberPids,
          },
        );
        record.verifiedMembersOnly ||= snapshot.verifiedMembersOnly;
        retainFixtureMembers(record, snapshot.members);
        record.knownTreeMembers = restrictControlMembers(record, snapshot.members);
        terminationTarget = adoptedProcessTreeTarget(record);
        terminationDependencies.signal = signal;
        terminationDependencies.inspectProcess = snapshot.inspectProcess;
        terminationDependencies.classifyWindowsProcessIdentityFast = async (
          identity,
        ) =>
          classifyProcessIdentity(
            identity,
            await snapshot.inspectProcess(identity.pid),
            "win32",
          );
      },
      { deadlineMs },
    );
  }
  const termination = await managedProcessTreeTerminator(
    terminationTarget,
    remainingProcessControlMs(deadlineMs),
    terminationDependencies,
  );

  // Tree-control success proves only that the exact control operation
  // returned.  Retained ownership may become stopped only after a new
  // inspection classifies every root/member lifetime absent; a live, reused,
  // unknown, or uninspectable member keeps the durable record for recovery.
  if (!await adoptedProcessTreeIsFreshlyAbsent(record, deadlineMs)) {
    throw new Error(
      `Cannot mark adopted service "${serviceId}" stopped until its retained process tree is absent.`,
    );
  }

  await withProcessControlDeadline(
    async () =>
      await withSerializedWorkspaceFinalization(
        record.workspaceRoot,
        async () => {
          await transitionProcessOwnership(
            record.workspaceRoot,
            "service",
            serviceId,
            "stopped",
            "not_running",
            record.pid,
          );
          adoptedProcesses.delete(serviceId);
        },
      ),
    { deadlineMs },
  );
  if (finalizer) {
    await waitForManagedProcessFinalization(serviceId, deadlineMs);
  }
  return termination.forced
    ? { exitCode: null, signal: "SIGKILL" }
    : { exitCode: 0, signal: null };
}

async function adoptedProcessTreeIsFreshlyAbsent(
  record: AdoptedProcessRecord,
  deadlineMs: number,
): Promise<boolean> {
  const finalMembers = unionProcessFingerprints(
    record.rootIdentity ? [record.rootIdentity] : [],
    record.knownTreeMembers,
  );
  for (const member of finalMembers) {
    const inspection = await withProcessControlDeadline(
      async (signal) =>
        await managedProcessRootInspector(member.pid, { deadlineMs, signal }),
      { deadlineMs },
    );
    if (inspection.status !== "not_running") return false;
  }
  return true;
}

export async function waitForManagedProcessExit(
  serviceId: string,
  timeoutMs = 5_000,
): Promise<{ exitCode: number | null; signal: NodeJS.Signals | null } | null> {
  const record = managedProcesses.get(serviceId);
  if (!record) {
    const adopted = adoptedProcesses.get(serviceId);
    if (!adopted) {
      return null;
    }
    const finalizer = managedProcessFinalizers.get(serviceId);
    await beginManagedProcessStop(serviceId);
    const exited = await waitForAdoptedProcessExit(adopted, timeoutMs);
    if (!exited) {
      return null;
    }
    const termination = await managedProcessTreeTerminator(
      {
        ...adoptedProcessTreeTarget(adopted),
        processGroup: { kind: "none", id: null },
      },
      timeoutMs,
    );
    await withSerializedWorkspaceFinalization(
      adopted.workspaceRoot,
      async () => {
        await transitionProcessOwnership(
          adopted.workspaceRoot,
          "service",
          serviceId,
          "stopped",
          "not_running",
          adopted.pid,
        );
        adoptedProcesses.delete(serviceId);
      },
    );
    if (finalizer) {
      await waitForManagedProcessFinalization(serviceId);
    }
    return termination.forced
      ? { exitCode: null, signal: "SIGKILL" }
      : { exitCode: 0, signal: null };
  }

  await beginManagedProcessStop(serviceId);

  let timeout: NodeJS.Timeout | undefined;
  const timeoutPromise = new Promise<null>((resolve) => {
    timeout = setTimeout(() => resolve(null), timeoutMs);
    timeout.unref?.();
  });

  const result = await Promise.race([record.exitPromise, timeoutPromise]);
  if (timeout) {
    clearTimeout(timeout);
  }
  if (!result) {
    return null;
  }

  await waitForManagedProcessFinalization(serviceId);
  if (record.workspaceRoot) {
    await transitionProcessOwnership(
      record.workspaceRoot,
      "service",
      serviceId,
      "stopped",
      "not_running",
      record.child.pid,
    );
  }

  return result;
}

/**
 * Stdio MCP clients close stdin and then force-kill the runtime about two
 * seconds later, which is shorter than the serialized Windows ownership-checked
 * stop. On Windows each managed service's direct child is the native launcher,
 * whose job object is KILL_ON_JOB_CLOSE, so terminating that owned child takes
 * the whole launcher tree down at once. The ordinary stop still runs afterwards
 * and observes those exits. Adopted processes are not our children and are
 * left to the ordinary stop.
 */
export function terminateOwnedWindowsLauncherRoots(): number {
  if (process.platform !== "win32") return 0;
  let terminated = 0;
  for (const record of managedProcesses.values()) {
    record.stopping = true;
    const child = record.child;
    if (child.exitCode !== null || child.signalCode !== null) continue;
    try {
      if (child.kill("SIGKILL")) terminated += 1;
    } catch {
      // The ordinary stop reports any service that is still running.
    }
  }
  return terminated;
}

export async function stopAllManagedProcesses(): Promise<void> {
  const MAX_FINALIZATION_PASSES = 8;
  // Quiesce every monitor synchronously before any tree termination starts.
  // Persist the shared ownership-registry transitions serially so concurrent
  // atomic writes cannot race each other on Windows. Tree termination and each
  // service's independent finalizer remain parallel below.
  const stopOne = async (
    serviceId: string,
  ): Promise<ManagedProcessFinalizationFailure[]> => {
    const pid =
      managedProcesses.get(serviceId)?.child.pid ??
      adoptedProcesses.get(serviceId)?.pid ??
      managedProcessFinalizers.get(serviceId)?.pid ??
      null;
    try {
      await stopManagedProcess(serviceId);
      await waitForManagedProcessFinalization(serviceId);
      return [];
    } catch (error) {
      if (error instanceof ManagedProcessFinalizationError) {
        if (error.failures.length > 0) {
          return error.failures;
        }
        return [
          {
            serviceId,
            pid,
            phase: "finalize",
            code: "FINALIZER_FAILED",
          },
        ];
      }
      return [
        {
          serviceId,
          pid,
          phase: "stop",
          code: safeFinalizationErrorCode(error, "STOP_FAILED"),
        },
      ];
    }
  };

  const unresolvedFailures = new Map<
    string,
    ManagedProcessFinalizationFailure[]
  >();
  for (let pass = 1; pass <= MAX_FINALIZATION_PASSES; pass += 1) {
    const activeServiceIds = [
      ...new Set([...managedProcesses.keys(), ...adoptedProcesses.keys()]),
    ].reverse();
    const serviceIds = [
      ...activeServiceIds,
      ...[...managedProcessFinalizers.keys()].filter(
        (serviceId) => !activeServiceIds.includes(serviceId),
      ),
    ];
    await Promise.all(
      [...managedProcessShutdownQuiescers].map((quiescer) =>
        quiescer(new Set(serviceIds)),
      ),
    );
    if (serviceIds.length === 0) {
      await new Promise<void>((resolve) => setImmediate(resolve));
      if (
        managedProcesses.size === 0 &&
        adoptedProcesses.size === 0 &&
        managedProcessFinalizers.size === 0
      ) {
        for (const [serviceId, failures] of unresolvedFailures) {
          if (failures.every((failure) => failure.phase === "stop")) {
            unresolvedFailures.delete(serviceId);
          }
        }
        break;
      }
      continue;
    }

    for (const serviceId of activeServiceIds) {
      const record =
        managedProcesses.get(serviceId) ?? adoptedProcesses.get(serviceId);
      if (record) record.stopping = true;
    }
    for (const serviceId of activeServiceIds) {
      try {
        await beginManagedProcessStop(serviceId);
      } catch {
        // The stop phase retries and reports this service with safe diagnostics.
      }
    }

    // Windows process-tree ownership inspection uses CIM/WMI. Running one
    // pipeline per service concurrently can exhaust that provider, so keep
    // each bounded convergence pass serialized on Windows.
    const passResults: Array<{
      serviceId: string;
      failures: ManagedProcessFinalizationFailure[];
    }> = [];
    if (process.platform === "win32") {
      for (const serviceId of serviceIds) {
        passResults.push({ serviceId, failures: await stopOne(serviceId) });
      }
    } else {
      const failures = await Promise.all(serviceIds.map(stopOne));
      passResults.push(
        ...serviceIds.map((serviceId, index) => ({
          serviceId,
          failures: failures[index] ?? [],
        })),
      );
    }
    for (const { serviceId, failures } of passResults) {
      if (failures.length === 0) {
        unresolvedFailures.delete(serviceId);
      } else {
        unresolvedFailures.set(serviceId, failures);
      }
    }

    await new Promise<void>((resolve) => setImmediate(resolve));
    const stillTracked = new Set([
      ...managedProcesses.keys(),
      ...adoptedProcesses.keys(),
      ...managedProcessFinalizers.keys(),
    ]);
    for (const [serviceId, failures] of unresolvedFailures) {
      if (
        !stillTracked.has(serviceId) &&
        failures.every((failure) => failure.phase === "stop")
      ) {
        unresolvedFailures.delete(serviceId);
      }
    }
    if (
      pass === MAX_FINALIZATION_PASSES &&
      (managedProcesses.size > 0 ||
        adoptedProcesses.size > 0 ||
        managedProcessFinalizers.size > 0)
    ) {
      for (const serviceId of new Set([
        ...managedProcesses.keys(),
        ...adoptedProcesses.keys(),
        ...managedProcessFinalizers.keys(),
      ])) {
        const priorFailures = unresolvedFailures.get(serviceId) ?? [];
        unresolvedFailures.set(serviceId, [
          ...priorFailures,
          {
            serviceId,
            pid:
              managedProcesses.get(serviceId)?.child.pid ??
              adoptedProcesses.get(serviceId)?.pid ??
              managedProcessFinalizers.get(serviceId)?.pid ??
              null,
            phase: "finalize",
            code: "FINALIZATION_DID_NOT_CONVERGE",
          },
        ]);
      }
    }
  }
  const failures = [...unresolvedFailures.values()].flat();

  if (failures.length > 0) {
    throw new ManagedProcessFinalizationError(failures);
  }
}
