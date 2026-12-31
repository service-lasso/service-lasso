"""Use an independently pinned historical producer for a clean native TUI candidate."""
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import zipfile

import installed_windows_candidate as candidate
import installed_windows_inputs as inputs


def require(value, reason):
    if not value:
        raise ValueError(reason)


def git(root, *args):
    return subprocess.check_output(["git", "--no-replace-objects", "-C", str(root), *args],
                                   text=True, timeout=30).strip()


def verify_source(root, revision, tree):
    require(root.is_absolute() and root.is_dir() and not root.is_symlink(), "producer source path")
    require(git(root, "rev-parse", "HEAD") == revision
            and git(root, "rev-parse", "HEAD^{tree}") == tree
            and not git(root, "status", "--porcelain", "--untracked-files=all"), "producer source identity")


def verify_builder(root):
    verify_source(root, candidate.BUILDER, candidate.BUILDER_TREE)
    script = root / "rust/packaging/native_archive.py"
    require(script.is_file() and not script.is_symlink(), "producer script")
    raw = script.read_bytes()
    tracked = subprocess.check_output(["git", "--no-replace-objects", "-C", str(root), "show",
                                       "HEAD:rust/packaging/native_archive.py"], timeout=30)
    require(hashlib.sha256(tracked).hexdigest() == candidate.BUILDER_SHA256, "producer script")
    if raw == tracked:
        materialization = "exact"
    elif tracked.replace(b"\n", b"\r\n") == raw:
        materialization = "crlf-only"
    else:
        raise ValueError("producer script materialization")
    return tracked, materialization


def execute_identity(binary, version, revision, root):
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR") if k in os.environ}
    env.update(PATH="", HOME=str(root), USERPROFILE=str(root), TEMP=str(root), TMP=str(root), TERM="xterm-256color")
    rows = []
    for prefix in ([], ["--rust"]):
        for arg in ("--version", "--help"):
            output = subprocess.check_output([str(binary), *prefix, arg], cwd=root, env=env, timeout=20)
            require(0 < len(output) <= 65536, "producer execution output")
            if arg == "--version":
                require(output == f"{version} {revision}\n".encode(), "producer execution identity")
            else:
                require(b"service-lasso-tui" in output, "producer execution help")
            rows.append(hashlib.sha256(output).hexdigest())
    return rows


def build(builder, source, output, target_dir, host):
    require(host in ("win32-x64", "win32-arm64"), "producer host")
    builder, source, output, target_dir = map(Path, (builder, source, output, target_dir))
    producer_blob, materialization = verify_builder(builder)
    verify_source(source, candidate.TUI, candidate.TUI_TREE)
    require(output.is_absolute() and target_dir.is_absolute() and not output.exists() and not target_dir.exists()
            and not output.resolve().is_relative_to(source.resolve())
            and not target_dir.resolve().is_relative_to(source.resolve())
            and not output.resolve().is_relative_to(builder.resolve())
            and not target_dir.resolve().is_relative_to(builder.resolve()), "producer destination")
    # Execute only the verified Git blob, never the materialized checkout copy.
    # The historical script expects a three-level packaging path for __file__.
    with tempfile.TemporaryDirectory(prefix="tui374-producer-code-", dir=output.parent) as code_root:
        script = Path(code_root) / "rust/packaging/native_archive.py"
        script.parent.mkdir(parents=True)
        script.write_bytes(producer_blob)
        require(hashlib.sha256(script.read_bytes()).hexdigest() == candidate.BUILDER_SHA256, "producer script")
        module = runpy.run_path(str(script), run_name="windows_development_producer")
        function = module["build"]
        # Only isolated Python globals are redirected; neither checkout is changed.
        function.__globals__["ROOT"] = source
        captured = io.StringIO()
        with contextlib.redirect_stdout(captured):
            function(output, target_dir, host.replace("x64", "amd64"))
    row = json.loads(captured.getvalue())
    expected = {"classification", "target", "revision", "version", "sha256", "binarySha256", "path", "members"}
    require(type(row) is dict and set(row) == expected and row["classification"] == "development-only"
            and row["target"] == host.replace("x64", "amd64") and row["revision"] == candidate.TUI
            and row["version"] == "0.1.0-dev." + candidate.TUI[:12]
            and row["members"] == ["service-lasso-tui.exe"]
            and Path(row["path"]).parent == output, "producer receipt")
    archive = Path(row["path"])
    pin = {key: row[key] for key in ("path", "sha256", "version", "revision", "binarySha256")}
    require(inputs.client(pin, host, "tui") == row["binarySha256"], "producer archive")
    built = target_dir / "release/service-lasso-tui-rs.exe"
    require(built.is_file() and not built.is_symlink()
            and hashlib.sha256(built.read_bytes()).hexdigest() == row["binarySha256"], "producer executable")
    with tempfile.TemporaryDirectory(prefix="tui374-producer-") as temp:
        temp = Path(temp)
        with zipfile.ZipFile(archive) as package:
            extracted = temp / "service-lasso-tui.exe"
            extracted.write_bytes(package.read("service-lasso-tui.exe"))
        require(execute_identity(built, row["version"], candidate.TUI, temp)
                == execute_identity(extracted, row["version"], candidate.TUI, temp), "producer output mismatch")
    final_blob, final_materialization = verify_builder(builder)
    require(final_blob == producer_blob and final_materialization == materialization, "producer source drift")
    verify_source(source, candidate.TUI, candidate.TUI_TREE)
    return row, materialization
