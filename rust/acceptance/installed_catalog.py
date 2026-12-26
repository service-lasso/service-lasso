"""Exercise active Rust clients through the installed catalog launcher on Linux."""
import json
from pathlib import Path
import sys
import shutil
import tempfile

from installed_rust import LIMIT, decode, digest, read, rehearse, require
from installed_suite import stage


def run(pins):
    require(pins.keys() == {"releases", "tui", "fixtures"}, "trusted pin fields")
    fixture = pins["fixtures"]["lasso-process-fixture"]
    data = read(Path(fixture["path"]), LIMIT)
    require(digest(data) == fixture["sha256"], "process fixture pin")
    tmp = tempfile.mkdtemp(prefix="live-operators-")
    try:
        program = Path(tmp) / "lasso-process-fixture"
        program.write_bytes(data)
        program.chmod(0o500)
        tui = stage(pins["tui"], Path(tmp))
        result = rehearse(pins["releases"], program, Path(tui["path"]), tui["sha256"],
                          catalog_tui=pins["tui"])
        require(read(program, LIMIT) == data, "changed process fixture")
        prior, current, returned = result["runs"]
        require(prior == returned and current["catalogLaunch"] == {
            "cli": pins["releases"]["current"]["cli"]["sha256"], "tui": pins["tui"]["sha256"]},
            "missing catalog transition")
    except BaseException:
        print("Retained private catalog inputs", tmp, file=sys.stderr)
        raise
    shutil.rmtree(tmp)
    return result


if __name__ == "__main__":
    require(len(sys.argv) == 2, "trusted pin file required")
    print(json.dumps(run(decode(read(Path(sys.argv[1]), 65536)))))
