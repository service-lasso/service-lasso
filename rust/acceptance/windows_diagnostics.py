"""Closed, non-sensitive readiness and cleanup diagnostic projection."""
import queue

STAGES = {"startup", "clients", "keyboard-recovery", "gateway-crash", "reopen"}
REASONS = {"readiness-eof", "readiness frame", "readiness endpoint", "gateway ownership", "HTTP response",
           "terminal recovery readiness", "old worker exit", "worker replacement", "old gateway exit",
           "prior gateway event reader", "reopen readiness eof", "unverified reopen unexpectedly ready", "reopen readiness frame", "reopen endpoint", "reopened gateway ownership",
           "reopened health", "reopened data or replay"}
CLEANUP = {"owner-exit-nonzero", "owner-exit-unconfirmed", "tree-exit-unconfirmed", "forced-job-cleanup",
           "forced-cleanup-unconfirmed", "reader-exit-unconfirmed", "handle-close-failed", "snapshot-unconfirmed", "snapshot-changed"}
STDERR = {"oversize", "other", "generic-refusal", "empty", "unavailable"}


def primary(stage, error):
    if stage not in STAGES:
        raise ValueError("diagnostic stage")
    reason = ("readiness-timeout" if isinstance(error, queue.Empty) and stage in ("startup", "reopen")
              else "stage-timeout" if isinstance(error, queue.Empty)
              else str(error) if isinstance(error, ValueError) and str(error) in REASONS else "other")
    return dict(stage=stage, reason=reason)


def receipt(failure, cleanup, owner_exit_code, stderr_class):
    if failure is not None:
        if (type(failure) is not dict or set(failure) != {"stage", "reason"} or failure["stage"] not in STAGES
                or failure["reason"] not in REASONS | {"readiness-timeout", "stage-timeout", "other"}):
            raise ValueError("diagnostic failure")
    if (type(cleanup) is not list or any(type(item) is not str or item not in CLEANUP for item in cleanup)
            or (owner_exit_code is not None and type(owner_exit_code) is not int) or stderr_class not in STDERR):
        raise ValueError("diagnostic cleanup")
    return dict(primary=failure, cleanup=cleanup, ownerExitCode=owner_exit_code, stderrClass=stderr_class,
                fixtureDisposition="ephemeral-not-exported")
