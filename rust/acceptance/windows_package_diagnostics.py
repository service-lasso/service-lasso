"""Closed phase and cause projection for native package trials."""
import hashlib
import json
import subprocess

import windows_owned_build

PHASES = {"build-core", "build-cli", "build-tui-producer", "build-prior", "cold-cli", "cold-tui",
          "installed-journey", "signed-update", "interrupted-update", "supervised-gateway", "supervised-validation", "supervised-receipt"}
DETAILS = {"producer host", "producer source path", "producer source identity", "producer script",
           "producer script materialization", "producer source drift", "producer destination", "producer receipt",
           "producer archive", "producer executable", "producer execution output", "producer execution identity",
           "producer execution help", "producer output mismatch", "builder target", "CLI revision", "Core revision",
           "archive name", "archive digest", "CLI provenance", "wrong or dirty core", "wrong or dirty cli", "wrong or dirty tui",
           "retained terminal readiness", "retained terminal loss", "retained terminal response", "retained terminal result",
           "retained terminal exit", "retained terminal reader", "retained terminal output",
           "retained terminal framing-crlf", "retained terminal framing-malformed", "retained terminal lifetime", "retained endpoint",
           "supervised replay capture", "supervised replay identity", "supervised exact replay", "supervised replay terminal",
           "supervised post-shutdown replay effect", "signed source revalidation unavailable",
           "signed fixture revalidation unavailable", "signed receipt write unavailable", "signed test directory not-found", "signed test directory denied", "signed test directory sharing",
           "signed test directory invalid", "signed test directory not-directory", "signed test directory other",
           "signed test image unavailable", "signed recovery image unavailable", "partial receipt"}

DETAILS |= {"retained terminal reason " + reason for reason in {
    "origin", "token", "initial request", "loss command", "resume command", "loss unobserved", "resume unobserved",
    "terminal lifetime", "relay shutdown", "launcher exited before terminal identity", "native terminal identity unavailable",
    "terminal exited before observation", "terminal capture limit", "terminal credential disclosure", "terminal deadline demo",
    "terminal deadline current", "terminal deadline predicate", "terminal exit deadline", "terminal exit or restoration",
    "ConPTY reader did not join", "OSError", "KeyError", "AssertionError", "TimeoutError", "other"}}


def project(phase, error):
    if phase not in PHASES:
        raise ValueError("diagnostic phase")
    if isinstance(error, windows_owned_build.BuildFailure):
        fields = ((error.stage, windows_owned_build.STAGES), (error.disposition, windows_owned_build.DISPOSITIONS),
                  (error.root_exit, windows_owned_build.EXIT_STATES), (error.remaining, windows_owned_build.COUNTS),
                  (error.builder_stage, windows_owned_build.BUILDER_STAGES),
                  (error.stderr_class, windows_owned_build.STDERR_CLASSES))
        if any(type(value) is not str or value not in allowed for value, allowed in fields):
            raise ValueError("owned build diagnostic")
        windows_owned_build.BuildFailure(error.disposition, error.stage, error.root_exit, error.remaining,
                                        error.builder_stage, error.stderr_class, error.member_observation, error.member_exit)
        return dict(phase=phase, reason="BuildFailure", fixtureDisposition="ephemeral-not-exported",
                    ownedStage=error.stage, disposition=error.disposition, rootExitBeforeCleanup=error.root_exit,
                    remainingMembersBeforeCleanup=error.remaining, builderStageHint=error.builder_stage, stderrClass=error.stderr_class,
                    membersBeforeCleanup=error.member_observation, observedMembersAfterCleanup=error.member_exit)
    kinds = {"CalledProcessError", "TimeoutExpired", "ValueError", "OSError", "Empty"}
    kind = type(error).__name__ if type(error).__name__ in kinds else "other"
    if isinstance(error, OSError) and kind == "other":
        kind = "OSError"
    elif isinstance(error, KeyError):
        kind = "KeyError"
    row = dict(phase=phase, reason=kind, fixtureDisposition="ephemeral-not-exported")
    if isinstance(error, json.JSONDecodeError):
        row["detail"] = "invalid-builder-json"
    elif isinstance(error, ValueError):
        row["detail"] = str(error) if str(error) in DETAILS else "unclassified"
    if isinstance(error, subprocess.CalledProcessError):
        raw = error.stdout or b""
        if isinstance(raw, str):
            raw = raw.encode("utf-8", "replace")
        row["capturedOutputSha256"] = hashlib.sha256(raw).hexdigest()
    return row
