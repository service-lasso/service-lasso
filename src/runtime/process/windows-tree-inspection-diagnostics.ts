const nativeFailureReasons: Record<number, string> = {
  10: "snapshot_create", 11: "snapshot_enumerate", 12: "snapshot_close", 30: "changed_ancestry",
};
for (const [subject, offset] of [["root", 0], ["descendant", 100]] as const) {
  for (const [stage, code] of [["open", 20], ["identity", 21], ["time", 22], ["image", 23], ["parent", 24],
    ["command_size", 25], ["command_query", 26], ["command_bounds", 27], ["command_empty", 28],
    ["handle_close", 29], ["open_denied", 31], ["command_denied", 32],
    ["command_length_changed", 33], ["command_unsupported", 34], ["command_native_failure", 35], ["command_result_length", 36],
    ["command_buffer_small", 37], ["command_partial_copy", 38], ["command_terminating", 39],
    ["command_unsuccessful", 40], ["command_buffer_overflow", 41]] as const) {
    nativeFailureReasons[offset + code] = `${subject}_${stage}`;
  }
}
export function windowsNativeInspectionFailure(exitCode: number | null): string | null {
  return Number.isInteger(exitCode) && Object.hasOwn(nativeFailureReasons, exitCode as number)
    ? nativeFailureReasons[exitCode as number] : null;
}
const phases = new Set(["queue_wait", "native_snapshot", "retry_delay"]);
const retryReasons = new Set([
  "helper_failed", "malformed", "incomplete", "invalid_ancestry", "inconsistent_root",
  "ancestry_invalid_parent", "ancestry_predates_root", "ancestry_cycle",
  "ancestry_missing_parent", "ancestry_predates_parent",
  "ancestry_predates_parent_before_root", "ancestry_predates_parent_within_root",
  ...Object.values(nativeFailureReasons),
]);
const parentBirthRelations = new Set([
  "parent_before_root",
  "parent_at_or_after_root",
]);
const childBirthRelations = new Set(["child_before_root"]);
const depthBuckets = new Set(["one", "two_to_four", "five_plus"]);
const commandQueryHeldHandleStates = new Set(["still_active_or_259", "exit_query_failed"]);
const commandQueryArchitectureRelations = new Set(["same", "cross", "unknown"]);

// SPEC-002 AC-4BH.3: common fourteen keys plus exactly one reason-bound group.
// The output type is closed as well as the runtime projection: new fields require
// explicit contract review rather than an unrestricted string index signature.
type WindowsTreeInspectionMetadataKey =
  | "windowsTreeInspectionPhase" | "windowsTreeInspectionAttempts" | "windowsTreeInspectionRetries"
  | "windowsTreeInspectionQueueMs" | "windowsTreeInspectionNativeMs" | "windowsTreeInspectionLastRetry"
  | "windowsTreeInspectionNativeHelperSpawned" | "windowsTreeInspectionNativeHelperExited"
  | "windowsTreeInspectionNativeHelperStdioClosed" | "windowsTreeInspectionNativeResultCompleted"
  | "windowsTreeInspectionNativeSpawnWaitMs" | "windowsTreeInspectionNativeWorkMs"
  | "windowsTreeInspectionNativeStdioCloseMs" | "windowsTreeInspectionNativeResultCompletionMs"
  | "windowsTreeInspectionParentBirthRelation" | "windowsTreeInspectionChildBirthRelation"
  | "windowsTreeInspectionRootFingerprintMatch" | "windowsTreeInspectionAncestryDepthBucket"
  | "windowsTreeInspectionCommandQueryHeldHandleState" | "windowsTreeInspectionCommandQueryArchitectureRelation"
  | "windowsTreeInspectionPreviousCompletedAttempt" | "windowsTreeInspectionPreviousCompletedReason"
  | "windowsTreeInspectionPreviousCompletedHeldHandleState" | "windowsTreeInspectionPreviousCompletedArchitectureRelation";
export type WindowsTreeInspectionMetadata = Partial<Record<WindowsTreeInspectionMetadataKey, string | number | boolean | null>>;

const boundedInteger = (value: unknown, maximum: number): number | null =>
  typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= maximum ? value : null;

// This is a closed projection, never a serialization of an exception or helper result.
export function projectWindowsTreeInspectionMetadata(value: unknown): WindowsTreeInspectionMetadata {
  try {
    if (!value || typeof value !== "object") return {};
    const metadata = value as Record<string, unknown>;
    const phase = metadata.windowsTreeInspectionPhase;
    if (typeof phase !== "string" || !phases.has(phase)) return {};
    const reason = metadata.windowsTreeInspectionLastRetry;
    const nativeResultCompleted = metadata.windowsTreeInspectionNativeResultCompleted;
    const result: WindowsTreeInspectionMetadata = {
      windowsTreeInspectionPhase: phase,
      windowsTreeInspectionAttempts: boundedInteger(metadata.windowsTreeInspectionAttempts, 1000),
      windowsTreeInspectionRetries: boundedInteger(metadata.windowsTreeInspectionRetries, 1000),
      windowsTreeInspectionQueueMs: boundedInteger(metadata.windowsTreeInspectionQueueMs, 600000),
      windowsTreeInspectionNativeMs: boundedInteger(metadata.windowsTreeInspectionNativeMs, 600000),
      windowsTreeInspectionLastRetry: typeof reason === "string" && retryReasons.has(reason) ? reason : null,
      windowsTreeInspectionNativeHelperSpawned: metadata.windowsTreeInspectionNativeHelperSpawned === true,
      windowsTreeInspectionNativeHelperExited: metadata.windowsTreeInspectionNativeHelperExited === true,
      windowsTreeInspectionNativeHelperStdioClosed: metadata.windowsTreeInspectionNativeHelperStdioClosed === true,
      windowsTreeInspectionNativeResultCompleted: nativeResultCompleted === true,
      windowsTreeInspectionNativeSpawnWaitMs: boundedInteger(metadata.windowsTreeInspectionNativeSpawnWaitMs, 600000),
      windowsTreeInspectionNativeWorkMs: boundedInteger(metadata.windowsTreeInspectionNativeWorkMs, 600000),
      windowsTreeInspectionNativeStdioCloseMs: boundedInteger(metadata.windowsTreeInspectionNativeStdioCloseMs, 600000),
      windowsTreeInspectionNativeResultCompletionMs: boundedInteger(metadata.windowsTreeInspectionNativeResultCompletionMs, 600000),
    };
    const parentBirthRelation = metadata.windowsTreeInspectionParentBirthRelation;
    const childBirthRelation = metadata.windowsTreeInspectionChildBirthRelation;
    const rootFingerprintMatch = metadata.windowsTreeInspectionRootFingerprintMatch;
    const depthBucket = metadata.windowsTreeInspectionAncestryDepthBucket;
    if (
      typeof reason === "string" &&
      (reason === "ancestry_predates_parent_before_root" ||
        reason === "ancestry_predates_parent_within_root") &&
      typeof parentBirthRelation === "string" && parentBirthRelations.has(parentBirthRelation) &&
      typeof childBirthRelation === "string" && childBirthRelations.has(childBirthRelation) &&
      typeof rootFingerprintMatch === "boolean" &&
      typeof depthBucket === "string" && depthBuckets.has(depthBucket)
    ) {
      result.windowsTreeInspectionParentBirthRelation = parentBirthRelation;
      result.windowsTreeInspectionChildBirthRelation = childBirthRelation;
      result.windowsTreeInspectionRootFingerprintMatch = rootFingerprintMatch;
      result.windowsTreeInspectionAncestryDepthBucket = depthBucket;
    }
    const commandQueryHeldHandleState = metadata.windowsTreeInspectionCommandQueryHeldHandleState;
    const commandQueryArchitectureRelation = metadata.windowsTreeInspectionCommandQueryArchitectureRelation;
    // Optional as a pair: the producer omits stale receipts. Reprojection must
    // never reconstruct them from a historical last-retry category.
    if (
      (reason === "root_command_partial_copy" || reason === "descendant_command_partial_copy") &&
      typeof commandQueryHeldHandleState === "string" && commandQueryHeldHandleStates.has(commandQueryHeldHandleState) &&
      typeof commandQueryArchitectureRelation === "string" && commandQueryArchitectureRelations.has(commandQueryArchitectureRelation)
    ) {
      result.windowsTreeInspectionCommandQueryHeldHandleState = commandQueryHeldHandleState;
      result.windowsTreeInspectionCommandQueryArchitectureRelation = commandQueryArchitectureRelation;
    }
    try {
      const previousAttempt = boundedInteger(metadata.windowsTreeInspectionPreviousCompletedAttempt, 1000);
      const previousReason = metadata.windowsTreeInspectionPreviousCompletedReason;
      const previousHeld = metadata.windowsTreeInspectionPreviousCompletedHeldHandleState;
      const previousArchitecture = metadata.windowsTreeInspectionPreviousCompletedArchitectureRelation;
      const attempts = result.windowsTreeInspectionAttempts;
      if (phase === "native_snapshot" && nativeResultCompleted === false &&
          previousAttempt !== null && previousAttempt > 0 && typeof attempts === "number" && previousAttempt < attempts &&
          (previousReason === "root_command_partial_copy" || previousReason === "descendant_command_partial_copy") &&
          typeof previousHeld === "string" && commandQueryHeldHandleStates.has(previousHeld) &&
          typeof previousArchitecture === "string" && commandQueryArchitectureRelations.has(previousArchitecture)) {
        result.windowsTreeInspectionPreviousCompletedAttempt = previousAttempt;
        result.windowsTreeInspectionPreviousCompletedReason = previousReason;
        result.windowsTreeInspectionPreviousCompletedHeldHandleState = previousHeld;
        result.windowsTreeInspectionPreviousCompletedArchitectureRelation = previousArchitecture;
      }
    } catch {
      // Optional diagnostics cannot erase the terminal projection.
    }
    return result;
  } catch {
    return {};
  }
}

export function windowsTreeInspectionFailureMetadata(error: unknown): WindowsTreeInspectionMetadata {
  try {
    const pending = [{ error, depth: 0 }];
    const seen = new Set<object>();
    for (let index = 0; index < pending.length && index < 16; index += 1) {
      const entry = pending[index];
      if (!entry.error || typeof entry.error !== "object" || seen.has(entry.error)) continue;
      seen.add(entry.error);
      const current = entry.error as { windowsTreeInspection?: unknown; cause?: unknown; errors?: unknown };
      const metadata = projectWindowsTreeInspectionMetadata(current.windowsTreeInspection);
      if (metadata.windowsTreeInspectionPhase) return metadata;
      if (entry.depth >= 3) continue;
      const children = [current.cause];
      if (Array.isArray(current.errors)) children.push(...current.errors.slice(0, 16));
      for (const child of children) {
        if (pending.length >= 16) break;
        if (child && typeof child === "object") pending.push({ error: child, depth: entry.depth + 1 });
      }
    }
  } catch {
    // Diagnostic property access must never replace the original failure.
  }
  return {};
}
