"""Optional pinned Linux catalog keyboard child; original controller owns lifecycle."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import select
import subprocess

SOURCE = "ca4e58ba50fc448d81941c22ea3746a8b9366848"
FILES = {"catalog_terminal.py": "3033ff2bcb64e371d0e4e240880a5361168d602f43951cc523ddfbc9116c9003",
         "native_terminal_custody.py": "aa46b0ac43ea2053b4fa2d66e95b280b81e1f98465dc5744935eada235e4c974",
         "terminal.py": "84e975a697e5c767f36637063662fc5c9136b507a6dc08e55ad5781fc7d14b39"}
TUI_SOURCE = "07e75052543adc6c50afa51e7dff56582d7265d9"
TUI_SHA = "dc343883a1b8a7c260f5cc0a99ce54b247197e6e60d0965162bfaf57600dcb9b"


def require(value):
    if not value:
        raise ValueError("catalog keyboard custody refused")


def digest(path):
    with Path(path).open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def pins(bundle, binary):
    require(bundle.is_absolute() and binary.is_absolute() and not bundle.is_symlink() and not binary.is_symlink())
    for name, expected in FILES.items():
        file = bundle / name
        require(file.is_file() and not file.is_symlink() and file.stat().st_size < 1024 * 1024 and digest(file) == expected)
    require(digest(binary) == TUI_SHA)


def run(args):
    bundle, binary, scratch = Path(args.bundle), Path(args.binary), Path(args.scratch)
    pins(bundle, binary)
    require(not scratch.exists() and args.pid > 1)
    scratch.mkdir(mode=0o700)
    (scratch / "generated-catalog-ui").write_bytes(b"generated-catalog-ui-v1\n")
    pidfd = os.pidfd_open(args.pid)
    try:
        with open(f"/proc/{args.pid}/exe", "rb") as image:
            initial = os.fstat(image.fileno())
            image_sha = hashlib.file_digest(image, "sha256").hexdigest()
            require(not select.select([pidfd], [], [], 0)[0])
            result = scratch / "result.json"
            env = dict(PATH="", TERMINAL_UI_TEST_ORIGIN=os.environ["TERMINAL_UI_TEST_ORIGIN"],
                       TERMINAL_UI_TEST_ADMIN_TOKEN=os.environ["TERMINAL_UI_TEST_ADMIN_TOKEN"],
                       TERMINAL_UI_TEST_SERVICE="echo-tui", TERMINAL_UI_TEST_SCRATCH=str(scratch))
            subprocess.run(["/usr/bin/python3", "-B", bundle / "catalog_terminal.py", "--binary", binary,
                            "--sha256", TUI_SHA, "--revision", TUI_SOURCE, "--result", result],
                           env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=180, check=True)
            require(not select.select([pidfd], [], [], 0)[0])
            current = os.stat(f"/proc/{args.pid}/exe")
            require((initial.st_dev, initial.st_ino) == (current.st_dev, current.st_ino))
            image.seek(0)
            require(hashlib.file_digest(image, "sha256").hexdigest() == image_sha)
        pins(bundle, binary)
        require(result.is_file() and not result.is_symlink() and result.stat().st_size <= 16384)
        receipt = json.loads(result.read_bytes())
        require(receipt["scope"] == "generated-linux-catalog-echo-terminal-ui" and receipt["tuiSource"] == TUI_SOURCE and receipt["tuiSha256"] == TUI_SHA)
        for name in ["qualified", "inputEffectVerified", "serviceProcessIdentityVerifiedByChild", "coreCustodyVerifiedByChild", "otherHostsVerified", "sshVerified"]:
            require(receipt[name] is False)
        require(len(receipt["cases"]) == 2)
        for case, geometry in zip(receipt["cases"], [(80, 24), (120, 36)]):
            require((case["cols"], case["rows"]) == geometry)
            for name in ["nativeEchoCells", "readOnly", "explicitEnable", "coreGeometryReadback", "disabled", "sameAvailableSessionAfterDetach", "ownTuiExited", "terminalRestored"]:
                require(case[name] is True)
        return {"qualified": False, "driverSource": SOURCE, "driverFiles": FILES, "sameNativePidfdStayedLive": True,
                "heldNativeImageSha256": image_sha, "keyboard": receipt}
    finally:
        os.close(pidfd)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ["bundle", "binary", "scratch"]:
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--pid", type=int, required=True)
    print(json.dumps(run(parser.parse_args())))
