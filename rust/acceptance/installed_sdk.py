"""Run real SDK clients against verified development archive members on Linux x64."""
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

from installed_rust import COMPONENTS, LIMIT, decode, digest, read, require, same, verify

HERE = Path(__file__).resolve().parent
HELPERS = {"lasso-process-fixture", "examples/log-emitter", "examples/update-http-fixture"}
DENIALS = {
    "service_lasso_audit_search",
    "service_lasso_cancel_operation",
    "service_lasso_check_updates",
    "service_lasso_config_drift",
    "service_lasso_download_update",
    "service_lasso_install_service",
    "service_lasso_install_update",
    "service_lasso_list_operations",
    "service_lasso_list_routes",
    "service_lasso_list_services",
    "service_lasso_logs_summary",
    "service_lasso_operation_status",
    "service_lasso_recovery_status",
    "service_lasso_restart_service",
    "service_lasso_run_setup_step",
    "service_lasso_runtime_status",
    "service_lasso_set_autostart",
    "service_lasso_start_all",
    "service_lasso_start_service",
    "service_lasso_stop_service",
    "service_lasso_update_status",
}


def inputs(pins):
    require(sys.platform == "linux" and platform.machine() == "x86_64", "host")
    require(pins.keys() == {"pair", "helpers"} and pins["helpers"].keys() == HELPERS, "inputs")
    files = verify(pins["pair"])
    images = {name: files[name] for name in COMPONENTS}
    for name, pin in pins["helpers"].items():
        require(pin.keys() == {"path", "sha256"}, "helper fields")
        data = read(Path(pin["path"]), LIMIT)
        require(data[:6] == b"\x7fELF\x02\x01" and data[18:20] == b"\x3e\x00"
                and digest(data) == pin["sha256"], "helper identity")
        images[name] = data
    hashes = {k: digest(v) for k, v in images.items()}
    require(len(set(hashes.values())) == len(images), "duplicate executable")
    reference = read(HERE / "reference.json", 2**20)
    identity = dict(scope="linux-x64-installed-sdk", qualified=False,
                    archives={k: v["sha256"] for k, v in pins["pair"].items()},
                    components={k: hashes[k] for k in COMPONENTS},
                    helpers={k: hashes[k] for k in HELPERS}, reference=digest(reference))
    return images, identity, decode(reference)


def validate(receipt, identity, reference):
    require(same({k: v for k, v in receipt.items() if k != "observed"}, identity), "identity")
    observed = receipt["observed"]
    require(observed.keys() == {"tools", "resources", "templates", "denied"}, "SDK fields")
    for key, names in observed.items():
        require(isinstance(names, list) and names and all(isinstance(n, str) and n for n in names)
                and names == sorted(set(names)), "invalid SDK observations")
        if key == "denied":
            require(DENIALS == set(names) <= set(reference["tools"]), "missing or unknown denial")
        else:
            require(names == sorted(reference[key]), "incomplete or unexpected SDK inventory")


def run(pins, *, additional_journeys=None):
    images, identity, reference = inputs(pins)
    root = Path(tempfile.mkdtemp(prefix="installed-sdk-")).resolve()
    try:
        (root / "examples").mkdir(mode=0o700)
        for name, data in images.items():
            with (root / name).open("xb") as stream:
                stream.write(data)
            (root / name).chmod(0o500)
        def check_images():
            for name, data in images.items():
                require(read(root / name, LIMIT) == data, "executable changed")

        def observe(script, *args):
            check_images()
            result = subprocess.run(["node", HERE / script, root, *args], cwd=HERE.parents[1],
                                    env=dict(os.environ, TMPDIR=str(root)), check=True,
                                    stdout=subprocess.PIPE, timeout=180)
            check_images()
            require(len(result.stdout) <= 65536, "receipt size")
            return decode(result.stdout)

        version = "--installed-version=" + pins["pair"]["core"]["version"]
        receipt = dict(identity, observed=observe("mcp.mjs", version))
        validate(receipt, identity, reference)
        if additional_journeys is not None:
            receipt = additional_journeys(receipt, observe, identity, reference)
    except BaseException:
        print("Retained private SDK trial at", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    return receipt


if __name__ == "__main__":
    require(len(sys.argv) == 2, "development pins required")
    print(json.dumps(run(decode(read(Path(sys.argv[1]), 65536))), sort_keys=True))
