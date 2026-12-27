"""Generated client probes in the temporary, immutable-revision TUI extraction."""
import hashlib
import os
from pathlib import Path
import secrets
import subprocess
import sys

SUITES = ("certificates", "http-history")


def identities(paths):
    result = {}
    for name, path in paths.items():
        if path.is_symlink() or not path.is_file():
            raise ValueError("missing dashboard proof artifact")
        with path.open("rb") as file:
            before = os.fstat(file.fileno())
            digest = hashlib.file_digest(file, "sha256").hexdigest()
            after = os.fstat(file.fileno())
            if ((before.st_size, before.st_mtime_ns, before.st_ctime_ns) !=
                    (after.st_size, after.st_mtime_ns, after.st_ctime_ns)
                    or not os.path.samestat(before, path.lstat())):
                raise ValueError("dashboard participant changed during read")
        result[name] = (before.st_dev, before.st_ino, before.st_mtime_ns, digest)
    return result


def trial(suite, root, binary, inputs, revision):
    before = identities(inputs)
    challenge = secrets.token_hex(32)
    command = ["node", inputs["driver"], binary, inputs["client"]]
    if suite == "http-history":
        command.append(inputs["host"])
    reply = subprocess.run(command, env=dict(os.environ, LASSO_CLIENT_CHALLENGE=challenge),
                           cwd=root, check=True, timeout=180, stdout=subprocess.PIPE)
    if (reply.stdout != f"{suite} verified {challenge}\n".encode()
            or identities(inputs) != before):
        raise ValueError("invalid current dashboard receipt")
    return dict(revision=revision, suite=suite, qualified=False,
                participants={k: v[-1] for k, v in before.items()})


def exercise(suite, root, binary, work, revision):
    if suite not in SUITES:
        raise ValueError("unknown dashboard journey")
    here = Path(root) / "rust/acceptance"
    tree = Path(work) / "service-lasso-tui"
    target = tree / "target"
    name = suite + "-client"
    source = here / (name + ".rs")
    example = tree / "rust/crates/lasso-core/examples" / source.name
    inputs = {key: Path(binary) / key for key in ("lasso-api", "lasso-gateway", "lasso-process-custodian")}
    inputs.update(driver=here / (suite + ".mjs"), source=source,
                  reference=here / "http-reference.mjs", fixtures=here / "http-fixtures.mjs",
                  lock=tree / "rust/Cargo.lock")
    if suite == "http-history":
        inputs["listener"] = here / "http-history-host.rs"
    before = identities(inputs)
    with example.open("xb") as output:
        output.write(source.read_bytes())
    env = dict(os.environ, CARGO_TARGET_DIR=str(target))
    subprocess.run(["cargo", "build", "--locked", "--offline", "--manifest-path", "rust/Cargo.toml",
                    "-p", "lasso-core", "--example", name], cwd=tree, check=True, env=env,
                   stdout=sys.stderr, timeout=900)
    if suite == "http-history":
        host = target / "debug/http-history-host"
        subprocess.run(["rustc", "--edition=2024", inputs["listener"], "-o", host],
                       cwd=tree, check=True, env=env, timeout=120)
    if before != identities(inputs) or example.read_bytes() != source.read_bytes():
        raise ValueError("dashboard sources changed")
    inputs.update(client=target / "debug/examples" / name, example=example)
    if suite == "http-history":
        inputs["host"] = host
    return trial(suite, root, binary, inputs, revision)
