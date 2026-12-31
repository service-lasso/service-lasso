"""Build only an isolated, source-bound gateway overlay; never a product artifact."""
import hashlib
import io
import os
from pathlib import Path
import subprocess
import shutil
import sys
import tarfile
import tempfile

def create_overlay():
    return Path(tempfile.mkdtemp(prefix="queue-phase-source-"))


def main():
    if len(sys.argv) != 5:
        raise SystemExit("expected source revision, target directory, hook and recipe SHA-256")
    revision, target, hook_pin, recipe_pin = sys.argv[1:]
    root = Path(__file__).resolve().parents[2]
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    if revision != head or len(revision) != 40 or any(c not in "0123456789abcdef" for c in revision):
        raise SystemExit("source binding refused")
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=no"], cwd=root):
        raise SystemExit("tracked source changed")
    archive = subprocess.check_output(["git", "archive", "--format=tar", revision], cwd=root)
    overlay = create_overlay()
    try:
        with tarfile.open(fileobj=io.BytesIO(archive)) as contents:
            contents.extractall(overlay, filter="data")
        gateway = overlay / "rust/api/src/bin/lasso-gateway.rs"
        source = gateway.read_text()
        for old, new in [
            ("async fn main() -> Result<()> {", "async fn main() -> Result<()> {\n    queue_phase_hook::initialize()?;"),
            ("        if broker_profile && supervised.is_some() && continuation.is_none() {\n            rt.prepare_supervised_broker_checkpoint()?;", "        rt.observe(queue_phase_hook::observe);\n        if broker_profile && supervised.is_some() && continuation.is_none() {\n            rt.prepare_supervised_broker_checkpoint()?;"),
        ]:
            if source.count(old) != 1:
                raise SystemExit("gateway insertion refused")
            source = source.replace(old, new, 1)
        hook = (root / "rust/acceptance/queue_phase_hook.rs").read_bytes()
        recipe = Path(__file__).read_bytes()
        if hashlib.sha256(hook).hexdigest() != hook_pin or hashlib.sha256(recipe).hexdigest() != recipe_pin:
            raise SystemExit("observer or recipe binding refused")
        source = "#[path = \"queue_phase_hook.rs\"]\nmod queue_phase_hook;\n" + source
        (gateway.parent / "queue_phase_hook.rs").write_bytes(hook)
        gateway.write_text(source)
        env = os.environ.copy()
        env.update(CARGO_TARGET_DIR=str(Path(target).resolve()), CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_BUILD_JOBS="2")
        subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(overlay / "rust/api/Cargo.toml"), "--bin", "lasso-gateway"], cwd=overlay, env=env, check=True)
        image = Path(target).resolve() / "debug/lasso-gateway"
        print("source=" + revision, "hook_sha256=" + hook_pin, "recipe_sha256=" + recipe_pin, "overlay_sha256=" + hashlib.sha256(source.encode()).hexdigest(), "gateway_sha256=" + hashlib.sha256(image.read_bytes()).hexdigest())
    finally:
        shutil.rmtree(overlay)


if __name__ == "__main__":
    main()
