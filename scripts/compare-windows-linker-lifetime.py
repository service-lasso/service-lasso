"""Compare generated native MSVC-target linker lifetimes; never run outputs."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

RECIPE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
PHASE = "input"
CAUSES = []
LINKER_SIZE = None
FIXTURE = "not-created"


def run(host, baseline_path, alternative_path, comparison_path):
    global PHASE, FIXTURE, LINKER_SIZE
    import windows_linker_case
    import windows_linker_provenance
    import windows_linker_diagnostic
    import windows_linker_case_receipt
    import windows_linker_comparison_receipt as receipt
    from windows_linker_provenance import file_bytes
    source_revision = os.environ["TEST_SOURCE_SHA"]
    run_id, attempt = os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"]
    def git(*args):
        return subprocess.check_output(["git", "--no-replace-objects", "-C", str(RECIPE), *args], text=True).strip()
    def source_clean():
        return git("rev-parse", "HEAD") == source_revision and not git("status", "--porcelain", "--untracked-files=all")
    PHASE = "source"
    if not source_clean(): raise ValueError("source identity")
    PHASE = "host"
    host_module = runpy.run_path(str(RECIPE / "scripts/installed-windows-host.py"))
    host_module["verify"](host)
    PHASE = "compiler-selection"
    compiler = Path(subprocess.check_output(["rustup", "which", "rustc"], text=True, timeout=20).strip())
    if not compiler.is_absolute(): raise ValueError("compiler identity")
    tool_env = {key: value for key, value in os.environ.items()
                if not key.upper().startswith(("SERVICE_LASSO_", "LASSO_", "CARGO_BIN_EXE_"))}
    PHASE = "tool-provenance"
    import windows_linker_size
    def observe(linker):
        global LINKER_SIZE
        LINKER_SIZE = windows_linker_size.measure(linker)
    tools, provenance = windows_linker_provenance.acquire(compiler, host, RECIPE, tool_env, observe)
    pending = None; failed = False
    try:
        root = Path(tempfile.mkdtemp(prefix="linker-comparison-", dir=os.environ["RUNNER_TEMP"])).resolve()
        FIXTURE = "ephemeral-not-exported"
        baseline_root = root / "baseline"; baseline_root.mkdir(mode=0o700)
        PHASE = "baseline"
        baseline, _, baseline_inputs, baseline_upper = windows_linker_case.run("default", host, compiler, baseline_root,
                source_revision, run_id, attempt, provenance["linker"], provenance["linkerHandle"])
        PHASE = "baseline-receipt"
        baseline_case = windows_linker_case_receipt.make(host, source_revision, run_id, attempt, "default",
            provenance["compilerSha"], provenance["linkerSha"], baseline_inputs.get("sourceSha", "unavailable"),
            baseline, baseline_upper, "not-applicable")
        windows_linker_case_receipt.write(baseline_path, baseline_case)
        PHASE = "baseline-custody"
        if baseline["cleanup"] not in {"natural-empty", "abort-verified"} or baseline["fixtureDisposition"] != "removed":
            raise ValueError("baseline cleanup unverified")
        baseline_root.rmdir()
        alternative_root = root / "alternative"; alternative_root.mkdir(mode=0o700)
        PHASE = "alternative"
        observation = {}
        alternate, witness, alternate_inputs, alternate_upper = windows_linker_case.run("lld-link", host, compiler, alternative_root,
                source_revision, run_id, attempt, provenance["linker"], provenance["linkerHandle"], observation)
        PHASE = "alternative-receipt"
        alternative_case = windows_linker_case_receipt.make(host, source_revision, run_id, attempt, "lld-link",
            provenance["compilerSha"], provenance["linkerSha"], alternate_inputs.get("sourceSha", "unavailable"),
            alternate, alternate_upper, witness)
        windows_linker_case_receipt.write(alternative_path, alternative_case)
        if alternate["failure"] == "observation":
            import windows_linker_observation
            row = windows_linker_observation.make(host, source_revision, run_id, attempt, alternate,
                                                   observation.get("stage", "unavailable"))
            windows_linker_observation.write(Path(os.environ["RUNNER_TEMP"]) / "linker-observation.json", row)
            if row["stage"] == "member-image":
                state, error = observation.get("imageDetail", ("unavailable", "unavailable"))
                detail = windows_linker_observation.make_image_detail(row, state, error)
                windows_linker_observation.write_image_detail(Path(os.environ["RUNNER_TEMP"]) / "linker-image-detail.json", detail)
        if alternate["cleanup"] not in {"natural-empty", "abort-verified"} or alternate["fixtureDisposition"] != "removed":
            raise ValueError("alternative cleanup unverified")
        alternative_root.rmdir()
        PHASE = "comparison"
        for item in provenance["handles"]: item.verify()
        if (file_bytes(provenance["compiler"], host) != provenance["compilerBytes"]
                or file_bytes(provenance["linker"], host, linker=True) != provenance["linkerBytes"] or not source_clean()):
            raise ValueError("tool or source drift")
        if set(baseline_inputs) != {"sourceSha", "output", "environment", "command"} or set(alternate_inputs) != set(baseline_inputs):
            raise ValueError("comparison input unavailable")
        source_same = baseline_inputs["sourceSha"] == alternate_inputs["sourceSha"]
        environment_same = baseline_inputs["environment"] == alternate_inputs["environment"]
        outputs_distinct = baseline_inputs["output"] != alternate_inputs["output"]
        only_delta = alternate_inputs["command"] == baseline_inputs["command"] + ["-C", "linker-flavor=lld-link"]
        if not (source_same and environment_same and outputs_distinct and only_delta):
            raise ValueError("comparison input mismatch")
        try: root.rmdir(); FIXTURE = "removed"
        except OSError: pass
        baseline_30, alternative_30 = receipt.within_30(baseline, baseline_upper), receipt.within_30(alternate, alternate_upper)
        pending = dict(qualified=False, scope=host + "-generated-linker-comparison", host=host,
                   testSourceRevision=source_revision, runId=run_id, runAttempt=attempt,
                   rustcImage=provenance["compilerSha"], rustcRelease=provenance["release"],
                   rustcCommit=provenance["commit"], rustcHost=provenance["host"],
                   rustLldImage=provenance["linkerSha"], rustLldVersion=provenance["linkerVersion"],
                   sourceImage=baseline_inputs["sourceSha"], sourceBytesSame=True, environmentSame=True, outputPathsDistinct=True, onlyArgumentDelta=True,
                   baseline=baseline, alternative=alternate, baselineWithin30Seconds=baseline_30,
                   alternativeWithin30Seconds=alternative_30, baselineExitUpperMs=baseline_upper,
                   alternativeExitUpperMs=alternate_upper, gateTiming="last-live-to-job-empty-upper-bound",
                   naturalTiming="post-output-observation", bundledLinkerObserved=witness,
                   bundledLinkerExited=witness, favorableAlternative=alternative_30 and witness == "verified",
                   loadedSectionIdentity=False, cDependencyExercised=False, abiQualified=False,
                   productionQualified=False, fixtureDisposition=FIXTURE)
    except BaseException as error:
        CAUSES.append(windows_linker_diagnostic.cause(PHASE, error)); failed = True
    finally:
        try: tools.close()
        except BaseException as error:
            CAUSES.append(windows_linker_diagnostic.cause("cleanup", error)); failed = True
    if failed: raise ValueError("comparison failed")
    PHASE = "comparison-receipt"
    receipt.write(comparison_path, pending)
    PHASE = "gate"
    if not (baseline_30 and alternative_30 and witness == "verified"):
        raise ValueError("comparison does not meet both exit gates")


if __name__ == "__main__":
    if len(sys.argv) != 6:
        raise SystemExit("native target and four fresh receipts required")
    try:
        run(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]), Path(sys.argv[4]))
    except BaseException as error:
        try:
            import windows_linker_diagnostic as diagnostic
            if not CAUSES: CAUSES.append(diagnostic.cause(PHASE, error))
            row = diagnostic.project(sys.argv[1], os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                                     os.environ["GITHUB_RUN_ATTEMPT"], CAUSES, FIXTURE)
            diagnostic.write(Path(sys.argv[5]), row)
            if (len(CAUSES) == 1 and CAUSES[0].get("toolStage") == "linker-chain"
                    and CAUSES[0].get("toolDetail") == "over-limit" and LINKER_SIZE is not None):
                import windows_linker_size
                windows_linker_size.write(Path(os.environ["RUNNER_TEMP"]) / "linker-size.json",
                    sys.argv[1], os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                    os.environ["GITHUB_RUN_ATTEMPT"], LINKER_SIZE)
        except BaseException:
            pass
        print("Generated native linker comparison incomplete; see closed receipts.", file=sys.stderr)
        raise SystemExit(1)
