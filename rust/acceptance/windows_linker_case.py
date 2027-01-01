"""Run one generated rustc case and optionally hold the exact bundled linker process."""
import os
import hashlib
from contextlib import ExitStack
from pathlib import Path

import windows_tool_lifetime as lifetime
from windows_owned_members import observe, image, member, ImageQueryFailure
from windows_linker_timing import TimedJob, elapsed_ms
from windows_signed_cargo_identity import HeldPath, hold_directory_chain


def live_image(item, diagnostic=None):
    """An exited held member cannot become a linker witness."""
    try:
        return image(item.handle)
    except ValueError as error:
        category = error.category if isinstance(error, ImageQueryFailure) else "unavailable"
        try:
            exited = item.exited(0)
        except BaseException:
            if diagnostic is not None:
                diagnostic["imageDetail"] = ("unavailable", category)
            raise
        if exited:
            return None
        if diagnostic is not None:
            diagnostic["imageDetail"] = ("live", category)
        raise


def run(profile, host, compiler, root, source_revision, run_id, attempt, expected_linker, expected_handle, diagnostic=None):
    if profile not in {"default", "lld-link"}:
        raise ValueError("linker profile")
    original_job, original_collect = lifetime.OwnedJob, lifetime.collect
    witness = []
    source_custody = ExitStack()
    timing = {}
    close_failed = []
    observed_inputs = {}
    def job(argv, **kwargs):
        if not argv or Path(argv[0]) != Path(compiler):
            raise ValueError("compiler command")
        selected = list(argv)
        if len(selected) < 3 or "-o" not in selected:
            raise ValueError("compiler command")
        source = Path(selected[-1]); output = Path(selected[selected.index("-o") + 1])
        if source != root / "tool-lifetime-fixture/probe.rs" or output != root / "tool-lifetime-fixture/probe.exe" or output.exists():
            raise ValueError("generated paths")
        _, source_chain = hold_directory_chain(source_custody, source.parent)
        source_handle = source_custody.enter_context(HeldPath(source, False))
        raw = source.read_bytes()
        if raw != b"fn main() {}\n": raise ValueError("generated source")
        for item in (*source_chain, source_handle): item.verify()
        def finish_source():
            try:
                for item in (*source_chain, source_handle): item.verify()
                if source.read_bytes() != raw: raise ValueError("generated source drift")
            finally:
                source_custody.close()
        if profile == "lld-link": selected.extend(["-C", "linker-flavor=lld-link"])
        observed_inputs.update(sourceSha=hashlib.sha256(raw).hexdigest(), output=output,
                               environment=dict(kwargs["env"]),
                               command=["@SOURCE" if value == str(source) else "@OUTPUT" if value == str(output) else value
                                        for value in selected])
        return TimedJob(original_job(selected, **kwargs), timing, lambda: witness, finish_source)
    def collect(current_job, classes):
        stage = "member-observe"
        held = []
        try:
            held, observation = observe(current_job)
            classes.update(observation["basenameClasses"])
            for item in held:
                keep = False
                try:
                    stage = "member-check"
                    if profile == "lld-link" and not witness and not item.exited(0) and member(item.handle, current_job):
                        stage = "member-image"
                        first = live_image(item, diagnostic)
                        stage = "member-check"
                        if (first is not None and os.path.normcase(os.path.normpath(first)) == os.path.normcase(os.path.normpath(str(expected_linker)))
                                and not item.exited(0) and member(item.handle, current_job)):
                            stage = "member-image"
                            if live_image(item, diagnostic) == first:
                                stage = "linker-identity"
                                expected_handle.verify()
                                witness.append(item); keep = True
                finally:
                    if not keep:
                        try:
                            item.close()
                        except BaseException:
                            stage = "member-close"
                            close_failed.append(True)
                            raise
        except BaseException:
            # Keep the original exception and cleanup semantics; record only the
            # first fixed operation boundary for the separate diagnostic.
            if diagnostic is not None and "stage" not in diagnostic:
                diagnostic["stage"] = stage
            for item in held:
                if item not in witness and item.handle is not None:
                    try: item.close()
                    except BaseException: close_failed.append(True)
            raise
    try:
        lifetime.OwnedJob = job
        lifetime.collect = collect
        row = lifetime.run(host, compiler, root, source_revision, run_id, attempt)
        if close_failed: raise ValueError("linker observer cleanup")
        status = "unavailable"
        if witness and row["cleanup"] in {"natural-empty", "abort-verified"}:
            expected_handle.verify()
            if witness[0].exited(0): status = "verified"
        return row, status, observed_inputs, elapsed_ms(timing)
    finally:
        lifetime.OwnedJob, lifetime.collect = original_job, original_collect
        try:
            for item in witness: item.close()
        finally:
            source_custody.close()
