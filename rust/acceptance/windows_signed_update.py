"""Run the unmodified signed-update test against the verified packaged Core images.

This is supplemental direct-gateway evidence, not installed-channel or
interrupted-upgrade qualification.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess

import windows_signed_diagnostic
import windows_signed_build_diagnostic
import windows_signed_release
import windows_signed_result
import windows_job_images
from windows_signed_cargo_identity import BindingError, receipt, write_receipt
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


def run(home, output, sources, pin, host, inputs, core_handles):
    try:
        stack, prepared = windows_signed_release.prepare(output, sources, pin["core"], host, inputs, core_handles)
    except BindingError as error:
        diagnostic = dict(
            primary=dict(stage="build-binding", reason=str(error)), cleanup=error.cleanup,
            observation=windows_signed_diagnostic.project(b"", b"", None), layout=error.layout,
            fixtureDisposition="ephemeral-not-exported")
        (output / "signed-diagnostic.json").write_text(json.dumps(diagnostic), encoding="utf-8")
        if hasattr(error, 'owned_build'):
            try:
                windows_signed_build_diagnostic.write(output / 'signed-build-substage.json', diagnostic,
                    error.owned_build, error.owned_stage, host, os.environ['TEST_SOURCE_SHA'],
                    os.environ['GITHUB_RUN_ID'], os.environ['GITHUB_RUN_ATTEMPT'])
            except BaseException as observation_error:
                raise ValueError(str(error)) from observation_error
        raise ValueError(str(error)) from None
    try:
        staged = windows_signed_release.stage(output, prepared, stack, host, inputs)
        keyboard_fixture = output / "drivers/debug/lasso-process-fixture.exe"
        keyboard_sha = digest(keyboard_fixture)
        layout = prepared["layout"]
        cargo_receipt = receipt(layout, host, os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                                os.environ["GITHUB_RUN_ATTEMPT"], staged["testSha256"], "not-observed")
        write_receipt(output / "signed-build-layout.json", cargo_receipt)
    except BaseException:
        stack.close()
        (output / "signed-diagnostic.json").write_text(json.dumps(dict(
            primary=dict(stage="build-binding", reason="signed preparation refused"),
            cleanup=["verified-build-jobs-empty-no-test"],
            observation=windows_signed_diagnostic.project(b"", b"", None), layout=prepared["layout"],
            fixtureDisposition="ephemeral-not-exported")), encoding="utf-8")
        raise
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
    env.update(PATH="", HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home))
    try:
        job = OwnedJob([str(staged["test"]), "--exact", TEST, "--nocapture"], cwd=home, env=env,
                       stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    except BaseException:
        stack.close()
        raise
    proc = job.process
    owner = None
    observed = None
    primary = None
    job_empty = False
    observation = windows_signed_diagnostic.project(b"", b"", None)
    try:
        owner = Held(proc.pid, staged["test"], staged["testSha256"])
        observed = windows_job_images.Images(job, {name: (path, prepared["hashes"][name + ".exe"])
                                                   for name, path in prepared["componentPaths"].items()})
        stdout, stderr = proc.communicate(timeout=240)
        observation = windows_signed_diagnostic.project(stdout, stderr, proc.returncode)
        require(windows_signed_diagnostic.succeeded(stdout, stderr, proc.returncode), "signed native test")
        stages = []
        for line in stderr.splitlines():
            marker = b"Windows signed update: "
            if line.startswith(marker):
                stages.append(json.loads(line[len(marker):])["event"])
        require(stages == STAGES, "signed update stage order")
        job.wait_empty([owner], 15)
        observed.finish()
        require(prepared["compilerWitness"], "signed compile witness unavailable")
        observed.close(); observed = None
        job.close(); job = None; job_empty = True
        for held in prepared["handles"]:
            held.verify()
        hashes = inputs.core(pin["core"], host)
        require(hashes == prepared["hashes"], "changed signed image")
        for name, path in prepared["componentPaths"].items():
            require(path.read_bytes() == prepared["archiveFiles"][name + ".exe"][0]
                    and digest(path) == hashes[name + ".exe"], "changed signed image")
        custodian = output / "core-build-current" / prepared["triple"] / "release/lasso-process-custodian.exe"
        require(custodian.read_bytes() == prepared["archiveFiles"]["lasso-process-custodian.exe"][0]
                and digest(custodian) == hashes["lasso-process-custodian.exe"], "changed signed image")
        for name in ("test", "fixture", "recovery"):
            expected = staged[{"test": "testSha256", "fixture": "fixtureSha256", "recovery": "recoverySha256"}[name]]
            require(digest(staged[name]) == expected and digest(prepared[name]) == expected, "changed signed fixture")
        require(digest(keyboard_fixture) == keyboard_sha, "changed signed fixture")
        cargo_receipt = receipt(layout, host, os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                                os.environ["GITHUB_RUN_ATTEMPT"], staged["testSha256"], "verified")
        write_receipt(output / "signed-build-layout.json", cargo_receipt)
        return windows_signed_result.completed(host, pin["core"], staged, keyboard_sha, layout, stages)
    except BaseException as error:
        allowed = {"signed native test", "signed update stage order", "changed signed image", "changed signed fixture",
                   "signed cargo identity changed", "signed compile witness unavailable", "job images not observed",
                   "job images still live"}
        reason = (str(error) if isinstance(error, ValueError) and str(error) in allowed
                  else "test-timeout" if isinstance(error, subprocess.TimeoutExpired) else "other")
        primary = dict(stage="test-execution", reason=reason)
        raise
    finally:
        cleanup = ["verified-job-empty"] if primary is not None and job_empty else []
        if observed is not None:
            try:
                observed.close()
            except BaseException:
                cleanup.append("image-observer-cleanup-failed")
        if job is not None:
            try:
                job.abort([owner] if owner else [])
                cleanup.append("abort-verified")
            except BaseException:
                cleanup.append("forced-cleanup-unconfirmed")
        if owner:
            try:
                owner.close()
            except OSError:
                cleanup.append("handle-close-failed")
        try:
            stack.close()
        except OSError:
            cleanup.append("cargo-handle-close-failed")
        if primary is not None or cleanup:
            (output / "signed-diagnostic.json").write_text(json.dumps(dict(
                primary=primary, cleanup=cleanup, observation=observation, layout=layout,
                fixtureDisposition="ephemeral-not-exported")), encoding="utf-8")
        if primary is None and cleanup:
            raise ValueError("owned signed test cleanup failed")
