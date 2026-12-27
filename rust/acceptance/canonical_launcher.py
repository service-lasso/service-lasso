"""Generated installed archive routing; no release, default-install or live-source grant."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def execute(args):
    spec = importlib.util.spec_from_file_location("canonical_archive_verifier", ROOT / "rust/launcher/packaging/qualify.py")
    verifier = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(verifier)
    require(sys.platform == "linux", "Linux installed routing qualification only")
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() == args.source_revision, "exact source required")
    require(not subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT), "clean source required")
    held = verifier.verify(args.directory, args.version, args.source_revision, "linux-x64", args.archive_sha256)
    root = Path(tempfile.mkdtemp(prefix="canonical-installed-", dir=Path.home())).resolve()
    try:
        (root / ".generated-canonical-routing").write_bytes(b"generated-canonical-installed-v1\n")
        installed = root / "installed"
        installed.mkdir(mode=0o700)
        fixtures = root / "fixtures"
        fixtures.mkdir(mode=0o700)
        for name, (raw, mode) in held.items():
            with (installed / name).open("xb") as output:
                output.write(raw)
            (installed / name).chmod(mode)
        env = {"PATH": "", "HOME": str(root), "USERPROFILE": str(root), "TMPDIR": str(fixtures)}
        launcher = installed / "service-lasso"
        version = subprocess.run([launcher, "--version"], cwd=root, env=env, capture_output=True, timeout=10, check=True)
        require(version.stdout.decode().strip() == args.version, "compiled identity")
        before = {name: digest((installed / name).read_bytes()) for name in held}
        reports = {}
        commands = {
            "release": ["release-process.mjs", launcher, args.reference / "runtime/release/manifest-verification.js", args.reference / "cli.js", ROOT / "services", "--launcher"],
            "template": ["template-command.mjs", launcher, args.reference / "cli.js", ROOT / "services"],
        }
        for name, command in commands.items():
            result = subprocess.run([args.node, ROOT / "rust/acceptance" / command[0], *command[1:]], cwd=ROOT, env={**env, "PATH": os.defpath}, capture_output=True, timeout=180)
            (root / (name + ".stdout")).write_bytes(result.stdout)
            (root / (name + ".stderr")).write_bytes(result.stderr)
            require(result.returncode == 0 and len(result.stdout) <= 65536, "canonical comparison failed")
            reports[name] = verifier.decode(result.stdout)
            require(reports[name]["sourceRevision"] == args.source_revision, "driver source changed")
        for command in ["readiness", "diagnostics"]:
            result = subprocess.run([launcher, command], cwd=root, env=env, capture_output=True, timeout=10)
            require(result.returncode == 2 and not result.stdout and result.stderr == b"native command unavailable\n", "unavailable observation admitted")
        require(not (root / "workspace").exists() and not (root / "services").exists(), "runtime materialized")
        require({p.name for p in installed.iterdir()} == set(held), "installed inventory changed")
        require({name: digest((installed / name).read_bytes()) for name in held} == before, "installed bytes changed")
        receipt = dict(classification="generated-linux-installed-canonical-routing", sourceRevision=args.source_revision,
                       version=args.version, archiveSha256=args.archive_sha256, installedFiles=before,
                       reports=reports, unavailableObservations=2, productPathEmpty=True,
                       generatedSourcesOnly=True, installedDefault=False, releaseAuthority=False,
                       liveReader=False, productionAdmission=False, qualified=False)
    except BaseException:
        print("Retained generated installed routing trial at", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    return receipt


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--source-revision", required=True)
    parser.add_argument("--archive-sha256", required=True)
    parser.add_argument("--node", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    print(json.dumps(execute(parser.parse_args()), sort_keys=True))
