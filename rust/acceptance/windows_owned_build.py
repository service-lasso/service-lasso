"""Run one generated native build under a suspended-start owned Windows Job."""
import hashlib
from pathlib import Path
import re
import subprocess
import tempfile

STAGES = {"input", "spawn", "owner-bind", "root-wait", "job-empty", "job-close", "exit-status", "output-read", "owner-close"}
DISPOSITIONS = {"no-job-created", "verified-job-empty", "forced-job-cleanup", "unknown"}
COUNTS = {"zero", "nonzero", "unavailable"}
EXIT_STATES = COUNTS | {"live"}
BUILDER_STAGES = {"process", "api", "launcher", "api-output", "gateway-output", "custodian-output",
                  "launcher-output", "ambiguous", "unavailable"}
STDERR_CLASSES = {"cargo-link", "cargo-compile", "cargo-download", "builder-source", "builder-image",
                  "builder-version", "builder-file-missing", "builder-sharing", "builder-permission", "builder-python",
                  "unclassified", "unavailable"}


def stderr_projection(raw):
    lowered = re.sub(rb"/+", b"/", raw.lower().replace(b"\\", b"/"))
    failure_lines = b"\n".join(line for line in lowered.splitlines() if b"calledprocesserror" in line)
    names = [label for label, path in (("process", b"rust/process/cargo.toml"),
                                       ("api", b"rust/api/cargo.toml"),
                                       ("launcher", b"rust/launcher/cargo.toml")) if path in failure_lines]
    missing_lines = b"\n".join(line for line in lowered.splitlines() if b"filenotfounderror" in line)
    outputs = [label for label, suffix in (("api-output", b"/release/lasso-api.exe"),
               ("gateway-output", b"/release/lasso-gateway.exe"),
               ("custodian-output", b"/release/lasso-process-custodian.exe"),
               ("launcher-output", b"/release/service-lasso.exe")) if suffix in missing_lines]
    hints = names + outputs
    builder_stage = hints[0] if len(hints) == 1 else "ambiguous" if hints else "unavailable"
    patterns = (("cargo-link", (b"error: linking with", b"linker `")),
                ("cargo-compile", (b"error: could not compile",)),
                ("cargo-download", (b"failed to download", b"failed to get successful http response")),
                ("builder-source", (b"clean_exact_source_required",)),
                ("builder-image", (b"foreign_native_image", b"truncated_native_image")),
                ("builder-version", (b"compiled_version_mismatch",)),
                ("builder-file-missing", (b"filenotfounderror",)),
                ("builder-permission", (b"permissionerror",)),
                ("builder-python", (b"traceback (most recent call last)",)))
    category = next((name for name, terms in patterns if any(term in lowered for term in terms)), "unclassified")
    if category == "builder-permission" and b"winerror 32" in lowered:
        category = "builder-sharing"
    return builder_stage, category


class BuildFailure(ValueError):
    def __init__(self, disposition, stage="input", root_exit="unavailable", remaining="unavailable",
                 builder_stage="unavailable", stderr_class="unavailable"):
        super().__init__("owned build failed")
        if (disposition not in DISPOSITIONS or stage not in STAGES or root_exit not in EXIT_STATES or remaining not in COUNTS
                or builder_stage not in BUILDER_STAGES or stderr_class not in STDERR_CLASSES):
            raise ValueError("owned build diagnostic")
        self.disposition, self.stage, self.root_exit, self.remaining = disposition, stage, root_exit, remaining
        self.builder_stage, self.stderr_class = builder_stage, stderr_class


def run(argv, *, cwd, env, timeout, limit=32 * 1024 * 1024, capture_stderr=False):
    from windows_owned_job import OwnedJob
    from windows_process_handles import Held
    executable = Path(argv[0])
    if not executable.is_absolute() or not executable.is_file():
        raise BuildFailure("no-job-created")
    with executable.open("rb") as stream:
        image_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    job = owner = None
    disposition = "unknown"
    phase = "spawn"
    root_exit = remaining = "unavailable"
    builder_stage = stderr_class = "unavailable"
    failure = None
    output = None
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        try:
            job = OwnedJob(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr)
            phase = "owner-bind"
            owner = Held(job.process.pid, executable, image_sha)
            phase = "root-wait"
            code = job.process.wait(timeout=timeout)
            root_exit = "zero" if code == 0 else "nonzero"
            phase = "job-empty"
            job.wait_empty([owner], 30)
            remaining = "zero"
            phase = "job-close"
            job.close(); job = None
            disposition = "verified-job-empty"
            phase = "exit-status"
            if code != 0:
                raise ValueError("owned build exit")
            phase = "output-read"
            stdout.seek(0); stderr.seek(0)
            out, err = stdout.read(limit + 1), stderr.read(limit + 1)
            if len(out) > limit or len(err) > limit:
                raise ValueError("owned build output size")
            output = (out, err) if capture_stderr else out
        except BaseException:
            failure = True
            if job is not None:
                try:
                    code = job.process.poll()
                    root_exit = "live" if code is None else "zero" if code == 0 else "nonzero"
                    remaining = "zero" if job.active() == 0 else "nonzero"
                except BaseException:
                    remaining = "unavailable"
                try:
                    job.abort([owner] if owner is not None else [])
                    disposition = "forced-job-cleanup"
                except BaseException:
                    disposition = "unknown"
        finally:
            if owner is not None:
                try:
                    owner.close()
                except BaseException:
                    disposition = "unknown"
                    phase = "owner-close"
                    failure = True
        if failure and disposition in {"verified-job-empty", "forced-job-cleanup"}:
            try:
                stderr.seek(0, 2); size = stderr.tell(); stderr.seek(max(0, size - 2 * 1024 * 1024))
                builder_stage, stderr_class = stderr_projection(stderr.read(2 * 1024 * 1024))
            except OSError:
                pass
    if failure:
        raise BuildFailure(disposition, phase, root_exit, remaining, builder_stage, stderr_class) from None
    return output
