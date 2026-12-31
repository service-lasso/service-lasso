"""Run the pinned native Windows signed-update test using packaged Core images.

This is supplemental direct-gateway evidence, not the installed channel,
operator-continuity or interrupted-upgrade qualification.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess

import windows_signed_diagnostic
from windows_signed_cargo_identity import BindingError, bind, receipt, write_receipt
from windows_owned_job import OwnedJob
from windows_process_handles import Held

TEST = "signed_notification_activation_rollback_and_offline_recovery_preserve_service"
STAGES = ["ready", "available", "activated", "available", "rolled_back", "available", "activated",
          "recovered", "recovered", "rolled_back"]


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def bind_cargo_test(test, target, output, build_env):
    try:
        return bind(test, target, build_env)
    except BindingError as error:
        (output / "signed-diagnostic.json").write_text(json.dumps(dict(
            primary=dict(stage="build-binding", reason=str(error)), cleanup=["no-job-created"],
            observation=windows_signed_diagnostic.project(b"", b"", None), layout=error.layout,
            fixtureDisposition="ephemeral-not-exported")), encoding="utf-8")
        raise ValueError(str(error)) from None


def run(home, output, sources, pin, host, inputs):
    core = sources / "core"
    target = output / "drivers"
    build_env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target))
    subprocess.run(["cargo", "build", "--locked", "--manifest-path",
                    str(core / "rust/api/tests/windows_update/Cargo.toml"), "--target-dir", str(target)],
                   cwd=core, env=build_env, check=True, timeout=1200)
    built = subprocess.run(["cargo", "test", "--locked", "--manifest-path", str(core / "rust/api/Cargo.toml"),
                            "--test", "windows_update", "--no-run", "--message-format=json", "--target-dir", str(target)],
                           cwd=core, env=build_env, check=True, capture_output=True, timeout=1200)
    candidates = []
    for line in built.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        target_info = message.get("target", {})
        if (message.get("reason") == "compiler-artifact" and target_info.get("name") == "windows_update"
                and "test" in target_info.get("kind", []) and message.get("executable")):
            candidates.append(Path(message["executable"]))
    require(len(candidates) == 1 and candidates[0].is_file(), "signed test binary")
    test = candidates[0]
    inputs.native(test.read_bytes(), host)
    hashes = inputs.core(pin["core"], host)
    archive = Path(pin["core"]["path"]).read_bytes()
    require(hashlib.sha256(archive).hexdigest() == pin["core"]["sha256"], "signed Core archive")
    held = inputs.files(archive)
    names = ("lasso-api.exe", "lasso-gateway.exe", "lasso-process-custodian.exe")
    for name in names:
        destination = target / "debug" / name
        destination.write_bytes(held[name][0])
        require(digest(destination) == hashes[name], "signed staged image")
    fixture = target / "debug/lasso-process-fixture.exe"
    recovery = target / "debug/update-recovery-worker.exe"
    for path in (fixture, recovery):
        require(path.is_file(), "signed fixture missing")
        inputs.native(path.read_bytes(), host)
    cargo_stack, cargo_held, layout = bind_cargo_test(test, target, output, build_env)
    try:
        inputs.native(test.read_bytes(), host)
        fixture_sha, recovery_sha, test_sha = digest(fixture), digest(recovery), digest(test)
        cargo_receipt = receipt(layout, host, os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                                os.environ["GITHUB_RUN_ATTEMPT"], test_sha, "not-observed")
        write_receipt(output / "signed-build-layout.json", cargo_receipt)
    except BaseException:
        cargo_stack.close()
        raise
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
    env.update(PATH="", HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home))
    try:
        job = OwnedJob([str(test), "--exact", TEST, "--nocapture"], cwd=home, env=env,
                       stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    except BaseException:
        cargo_stack.close()
        raise
    proc = job.process
    owner = None
    primary = None
    job_empty = False
    observation = windows_signed_diagnostic.project(b"", b"", None)
    try:
        owner = Held(proc.pid, test, test_sha)
        stdout, stderr = proc.communicate(timeout=240)
        observation = windows_signed_diagnostic.project(stdout, stderr, proc.returncode)
        require(windows_signed_diagnostic.succeeded(stdout, stderr, proc.returncode), "signed native test")
        stages = []
        for line in stderr.splitlines():
            marker = b"Windows signed update: "
            if line.startswith(marker):
                value = json.loads(line[len(marker):])
                stages.append(value["event"])
        require(stages == STAGES, "signed update stage order")
        job.wait_empty([owner], 15)
        job.close(); job = None; job_empty = True
        for name in names:
            require(digest(target / "debug" / name) == hashes[name], "changed signed image")
        try:
            for held_path in cargo_held:
                held_path.verify()
        except OSError:
            raise ValueError("signed cargo identity unavailable post") from None
        require(digest(fixture) == fixture_sha and digest(recovery) == recovery_sha and digest(test) == test_sha,
                "changed signed fixture")
        cargo_receipt = receipt(layout, host, os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                                os.environ["GITHUB_RUN_ATTEMPT"], test_sha, "verified")
        write_receipt(output / "signed-build-layout.json", cargo_receipt)
        return dict(qualified=False, scope=host + "-packaged-gateway-signed-update", source=pin["core"]["revision"],
                    coreArchive=pin["core"]["sha256"],
                    testPath="drivers/debug/deps/" + test.name, testSha256=test_sha, fixture=fixture_sha,
                    cargoLayout=layout, recoveryFixture=recovery_sha, stages=stages,
                    remaining=["signed-channel-operator-continuity", "interrupted-upgrade", "worker-handle-custody"])
    except BaseException as error:
        allowed = {"signed native test", "signed update stage order", "changed signed image", "changed signed fixture",
                   "signed cargo identity unavailable post", "signed cargo identity changed"}
        reason = (str(error) if isinstance(error, ValueError) and str(error) in allowed
                  else "test-timeout" if isinstance(error, subprocess.TimeoutExpired) else "other")
        primary = dict(stage="test-execution", reason=reason)
        raise
    finally:
        cleanup = ["verified-job-empty"] if primary is not None and job_empty else []
        if job is not None:
            try:
                job.abort([owner] if owner else [])
                cleanup.append("forced-job-cleanup")
            except BaseException:
                cleanup.append("forced-cleanup-unconfirmed")
        if owner:
            try:
                owner.close()
            except OSError:
                cleanup.append("handle-close-failed")
        try:
            cargo_stack.close()
        except OSError:
            cleanup.append("cargo-handle-close-failed")
        if primary is not None or cleanup:
            diagnostic = dict(primary=primary, cleanup=cleanup, observation=observation, layout=layout,
                              fixtureDisposition="ephemeral-not-exported")
            (output / "signed-diagnostic.json").write_text(json.dumps(diagnostic), encoding="utf-8")
        if primary is None and cleanup:
            raise ValueError("owned signed test cleanup failed")
