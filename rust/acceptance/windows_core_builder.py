"""Build the unchanged current Core producer in an isolated native Job."""
import json
import os
from pathlib import Path
import sys
import hashlib

import windows_owned_build
import windows_build_environment
import windows_core_linker
import installed_windows_inputs as inputs
from windows_signed_cargo_identity import HeldPath, hold_directory_chain


def build(recipe, sources, output, host, custody):
    revision = recipe["REVISIONS"]["core"]
    version = "0.1.0-dev." + revision[:8]
    destination = output / "core"
    target = output / "core-build-current"
    if target.exists() or destination.exists():
        raise ValueError("current build target not fresh")
    env = windows_build_environment.clean(target)
    selection = None
    receipt_handle = None
    receipt_raw = None
    if host == 'win32-arm64':
        selection = windows_core_linker.Selection(output / 'core-linker-current', sources / 'core', env, revision)
        custody.callback(selection.close)
        env = selection.env
        receipt = output / 'core-linker-provenance.json'
        receipt_raw = windows_core_linker.write(receipt, selection.row)
        receipt_handle = custody.enter_context(HeldPath(receipt, False))
        selection.verify(); receipt_handle.verify()
    args = [str(Path(sys.executable).resolve()), "-B", str(sources / "core/rust/launcher/packaging/build.py"),
            "--output", str(destination), "--version", version, "--target-dir", str(target),
            "--expected-target", host, "--source-revision", revision]
    primary = None
    try:
        raw_result = windows_owned_build.run(args, cwd=sources / "core", env=env, timeout=3600)
    except BaseException as error:
        primary = error
        raise
    finally:
        if selection is not None:
            try:
                selection.verify(); receipt_handle.verify()
                if receipt.read_bytes() != receipt_raw: raise ValueError('Core linker receipt changed')
            except BaseException as cleanup:
                if primary is not None: raise primary from cleanup
                raise
    triple = {"win32-x64": "x86_64-pc-windows-msvc", "win32-arm64": "aarch64-pc-windows-msvc"}[host]
    parent, chain = hold_directory_chain(custody, target / triple / "release")
    handles = list(chain)
    if selection is not None:
        handles.extend((selection, receipt_handle))
    for name in ("lasso-api.exe", "lasso-gateway.exe", "lasso-process-custodian.exe"):
        handles.append(custody.enter_context(HeldPath(target / triple / "release" / name, False)))
    row = json.loads(raw_result)
    if row.get("target") != host or row.get("version") != version or row.get("sourceRevision") != revision:
        raise ValueError("builder identity")
    name = row.get("archive")
    if not isinstance(name, str) or Path(name).name != name:
        raise ValueError("archive name")
    result = recipe["pin"](destination / name)
    if result["sha256"] != row.get("sha256"):
        raise ValueError("archive digest")
    pin = dict(result, version=version, revision=revision)
    hashes = inputs.core(pin, host)
    archive = Path(pin["path"]).read_bytes()
    if hashlib.sha256(archive).hexdigest() != pin["sha256"]:
        raise ValueError("archive digest")
    files = inputs.files(archive)
    for name in ("lasso-api.exe", "lasso-gateway.exe", "lasso-process-custodian.exe"):
        path = target / triple / "release" / name
        data = path.read_bytes()
        if data != files[name][0] or hashlib.sha256(data).hexdigest() != hashes[name]:
            raise ValueError("held Core component mismatch")
    for held in handles:
        held.verify()
    return pin, handles
