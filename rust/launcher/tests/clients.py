"""Disposable, no-PATH client launches. Generated artifacts never assert release identity."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("--cli", type=Path)
parser.add_argument("--tui", type=Path)
parser.add_argument("--published", action="store_true")
args = parser.parse_args()
assert args.binary.is_absolute()
assert not (bool(args.cli) ^ bool(args.tui))
assert not (args.published and args.cli)
source = Path(__file__).resolve().parents[3] / "services"
root = Path(tempfile.mkdtemp(prefix="sl2405-")).resolve()
services = root / "services"
workspace = root / "workspace"
cache = workspace / ".service-lasso-operators"
env = {"HOME": str(root), "PATH": "", "TERM": "xterm-256color",
       "LASSO_BROKER_STATUS_TOKEN": "private-test-canary", "LASSO_MCP_READ_TOKEN": "private-test-canary"}
for id_ in ("@cli", "@tui"):
    (services / id_).mkdir(parents=True)
    shutil.copyfile(source / id_ / "service.json", services / id_ / "service.json")

def run(*words, code=0, extra=None):
    result = subprocess.run([args.binary, *words], env={**env, **(extra or {})}, cwd=root,
                            stdin=subprocess.DEVNULL, capture_output=True, timeout=150)
    assert result.returncode == code, (words[0], result.returncode, code)
    assert b"private-test-canary" not in result.stderr + result.stdout
    return result.stdout

def digest(path):
    with path.open("rb") as f:
        return sha256(f.read()).hexdigest()

def provision(id_, exe):
    filename = "service-lassoctl" if id_ == "@cli" else "service-lasso-tui"
    provider = services / id_ / "service.json"
    m = json.loads(provider.read_bytes())
    platform = "linux-x64"
    d = m["artifact"]["platforms"][platform]
    repo = m["artifact"]["source"]["repo"]
    version = "2026.12.26-fixture"
    asset = filename + "-" + version + ".tar.gz"
    archive = root / asset
    with tarfile.open(archive, "w:gz", compresslevel=1,format=tarfile.USTAR_FORMAT) as bundle:
        bundle.add(exe, arcname=filename)
    sha = digest(archive)
    url = f"https://github.com/{repo}/releases/download/{version}/{asset}"
    m["version"] = m["artifact"]["source"]["tag"] = version
    d.update(assetName=asset, assetUrl=url, sha256=sha)
    provider.write_text(json.dumps(m))
    sel = dict(service_id=id_, version=version, host=dict(platform="linux", arch="x64"),
               platform_key=platform,repo=repo,tag=version,asset_name=asset,archive_type="tar.gz",
               asset_url=url,sha256=sha,checksum_asset=d["checksum"]["assetName"],command=d["command"],args=[])
    key = sha256(json.dumps(sel,separators=(",",":")).encode()).hexdigest()
    active = cache / key
    payload = active / "payload"
    payload.mkdir(parents=True)
    cache.chmod(0o700)
    command = payload / filename
    shutil.copy2(exe,command)
    command.chmod(0o700)
    archive.rename(active / "source.archive")
    receipt = dict(selection=sel,sha256=sha,size=(active / "source.archive").stat().st_size,
                   root=str(payload),command=str(command),args=[],reused=False,files={filename:digest(command)})
    (active / "receipt.json").write_text(json.dumps(receipt))
    return active

def trial():
    for client in ("cli","tui"):
        run(client,"--help",code=1)
        run(client,code=1)
    run("cli","--core-url","http://remote.invalid","instance","status",code=1,extra={"SERVICE_LASSO_CORE_TOKEN":"private-test-canary"})
    run("tui","--api=https://u@example.invalid",code=1)
    run("cli","--core-url",code=1)
    assert not workspace.exists()
    if args.published:
        assert b".service-lasso-cli" in run("cli","--core-url","http://127.0.0.1:1","config","path")
        assert len(list(cache.glob("*/receipt.json"))) == 1
        run("tui","--demo",code=1)  # no terminal attached
        assert len(list(cache.glob("*/receipt.json"))) == 2
        for client in ("cli","tui"):
            m=json.loads((services/("@"+client)/"service.json").read_bytes())
            assert m["version"].encode() in run(client,"--version")
            assert b"service-lasso" in run(client,"--help").lower()
        print("PASS published catalog acquisition and verified reuse, language qualification excluded")
        return
    if not args.cli:
        src = root / "client.rs"
        src.write_text('''fn main(){
            assert!(std::env::var_os("LASSO_BROKER_STATUS_TOKEN").is_none());
            assert!(std::env::var_os("LASSO_MCP_READ_TOKEN").is_none());
            let args=std::env::args().skip(1).collect::<Vec<_>>();
            if args.len()>1{
                assert_eq!(std::env::var("SELECTED_TOKEN").unwrap(),"user-chosen");
                assert_eq!(args.last().unwrap(),"a;$(no shell)");
                std::process::exit(23);
            }
            println!("rust fixture");
        }''')
        subprocess.run(["rustc",src,"-o",root/"fixture"],check=True,timeout=90)
    cli = provision("@cli",args.cli or root/"fixture")
    provision("@tui",args.tui or root/"fixture")
    for client in ("cli","tui"):
        assert (b"service-lasso" if args.cli else b"rust fixture") in run(client,"--help").lower()
    if not args.cli:
        run("tui","--demo","--token-env","SELECTED_TOKEN","a;$(no shell)",code=23,extra={"SELECTED_TOKEN":"user-chosen"})
    provider = services/"@cli"/"service.json"
    original=provider.read_bytes()
    for field in ("repo","command","pin","channel","disabled","duplicate"):
        m=json.loads(original)
        d=m["artifact"]["platforms"]["linux-x64"]
        if field=="repo": m["artifact"]["source"]["repo"]="other/repo"
        if field=="command": d["command"]="../other"
        if field=="pin": del d["sha256"]
        if field=="channel": m["artifact"]["source"]["channel"]="latest"
        if field=="disabled": m["enabled"]=False
        provider.write_bytes(b'{"id":"@cli",'+original[1:] if field=="duplicate" else json.dumps(m).encode())
        run("cli","--version",code=1)
    provider.write_bytes(original)
    path=cli/"receipt.json"
    receipt=json.loads(path.read_bytes())
    command=Path(receipt["command"])
    with command.open("ab") as f: f.write(b"modified")
    receipt["files"][command.name]=digest(command)
    path.write_text(json.dumps(receipt))
    run("cli","--help",code=1)
    print("PASS generated offline client launches and refusal cases", "actual Rust clients" if args.cli else "fixture only")

try:
    trial()
except BaseException:
    print("Retained isolated launcher directory", root)
    raise
else:
    shutil.rmtree(root)
