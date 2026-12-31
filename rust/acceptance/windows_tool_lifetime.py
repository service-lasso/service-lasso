"""Separate generated native rustc lifetime observation, not product qualification."""
from contextlib import ExitStack
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import time

import installed_windows_inputs as inputs
from windows_owned_job import OwnedJob
from windows_owned_members import observe
from windows_process_handles import Held
from windows_signed_cargo_identity import HeldPath

LIMIT = 64 * 1024 * 1024


def collect(job, classes):
    held, observation = observe(job)
    try:
        classes.update(observation["basenameClasses"])
    finally:
        for item in held: item.close()


def run(host, compiler, root, source_revision, run_id, attempt):
    triple = {"win32-x64": "x86_64-pc-windows-msvc", "win32-arm64": "aarch64-pc-windows-msvc"}[host]
    compiler = Path(compiler)
    data = compiler.read_bytes(); inputs.native(data, host)
    compiler_sha = hashlib.sha256(data).hexdigest()
    scratch = root / "tool-lifetime-fixture"
    scratch.mkdir(mode=0o700)
    source = scratch / "probe.rs"
    with source.open("x", encoding="utf-8", newline="\n") as stream:
        stream.write("fn main() {}\n")
    output = scratch / "probe.exe"
    classes = set(); lifetime = ExitStack()
    job = owner = None; held = []
    initial = dict(state="not-attempted", count="unavailable", basenameClasses=[])
    member_exit = "not-attempted"; cleanup = "unknown"; natural = False; elapsed_ms = "unavailable"
    root_exit = "unavailable"; failure = "none"; fixture = "ephemeral-not-exported"; compiled_image = "unavailable"
    try:
        env = {key: value for key, value in os.environ.items()
               if not key.upper().startswith(("SERVICE_LASSO_", "LASSO_", "CARGO_BIN_EXE_"))}
        job = OwnedJob([str(compiler), "--edition=2021", "--crate-name", "generated_probe", "--target", triple,
                        "-o", str(output), str(source)], cwd=scratch, env=env, stdin=subprocess.DEVNULL,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        owner = Held(job.process.pid, compiler, compiler_sha)
        root_deadline = time.monotonic() + 300
        while job.process.poll() is None and time.monotonic() < root_deadline:
            collect(job, classes)
            time.sleep(.02)
        code = job.process.poll()
        if code is None:
            failure = "root-timeout"
        else:
            root_exit = "zero" if code == 0 else "nonzero"
            if code != 0:
                failure = "compile-failed"
            if not owner.exited(0):
                raise ValueError("root exit unavailable")
            if code == 0:
                try:
                    held_output = lifetime.enter_context(HeldPath(output, False))
                    with output.open("rb") as stream:
                        compiled = stream.read(LIMIT + 1)
                    if not compiled or len(compiled) > LIMIT:
                        raise ValueError("generated image size")
                    inputs.native(compiled, host); held_output.verify()
                    compiled_image = hashlib.sha256(compiled).hexdigest()
                except (OSError, ValueError):
                    failure = "observation"
            started = time.monotonic()
            held, initial = observe(job)
            deadline = started + 120
            while time.monotonic() < deadline:
                if job.active() == 0 and owner.exited(0) and all(item.exited(0) for item in held):
                    natural = True
                    break
                collect(job, classes)
                time.sleep(.05)
            elapsed_ms = int((time.monotonic() - started) * 1000)
        if natural:
            job.wait_empty([owner, *held], 5)
            job.close(); job = None; cleanup = "natural-empty"
        else:
            if root_exit != "unavailable" and failure == "none":
                failure = "natural-timeout"
            job.abort(([owner] if owner is not None else []) + held)
            job = None; cleanup = "abort-verified"
        if initial["state"] != "not-attempted":
            member_exit = "observed-exited" if held else "none-observed"
    except BaseException:
        if failure == "none": failure = "observation"
        if job is not None:
            try:
                job.abort(([owner] if owner is not None else []) + held)
                job = None; cleanup = "abort-verified"
                if initial["state"] != "not-attempted":
                    member_exit = "observed-exited" if held else "none-observed"
            except BaseException:
                cleanup = "unknown"
                if initial["state"] != "not-attempted": member_exit = "unknown"
    finally:
        for item in held:
            try: item.close()
            except BaseException: cleanup = "unknown"; member_exit = "unknown"; failure = "cleanup"
        if owner is not None:
            try: owner.close()
            except BaseException:
                cleanup = "unknown"; failure = "cleanup"
                if initial["state"] != "not-attempted": member_exit = "unknown"
        try: lifetime.close()
        except BaseException:
            cleanup = "unknown"; failure = "cleanup"
            if initial["state"] != "not-attempted": member_exit = "unknown"
    if cleanup != "unknown":
        try:
            shutil.rmtree(scratch)
            fixture = "removed"
        except OSError:
            pass
    return dict(qualified=False, scope=host + "-generated-rustc-lifetime", host=host,
                testSourceRevision=source_revision, runId=run_id, runAttempt=attempt, rustcImage=compiler_sha,
                rootExit=root_exit, compiledImage=compiled_image, compileSampling="best-effort",
                classesDuringCompile=sorted(classes), initialMembers=initial,
                naturalJobExit=natural and cleanup == "natural-empty", elapsedMs=elapsed_ms, cleanup=cleanup,
                heldMembersAfterCleanup=member_exit, linkImage="unavailable",
                vctipImage="unavailable", sameToolDirectory="unavailable",
                matchOriginalBuild="unavailable", loadedSectionIdentity=False, cDependencyExercised=False,
                fixtureDisposition=fixture, failure=failure)
