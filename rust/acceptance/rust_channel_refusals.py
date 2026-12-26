"""Replay negative admissions against the same trusted candidate input file."""
from copy import deepcopy
from pathlib import Path
import sys
from unittest.mock import patch

from installed_rust import decode, read, require
from rust_channel import FIXTURES, exercise


def refusals(pins):
    cases = []
    for path in [("archives", "core"), ("archives", "cli"), ("tui",),
                 *(("fixtures", name) for name in sorted(FIXTURES))]:
        bad = deepcopy(pins)
        row = bad
        for part in path:
            row = row[part]
        row["sha256"] = "0" * 64
        cases.append(bad)
    bad = deepcopy(pins)
    bad["fixtures"].pop("examples/unstable")
    cases.append(bad)
    bad = deepcopy(pins)
    bad["tui"] = bad["fixtures"]["lasso-process-fixture"]
    cases.append(bad)
    bad = deepcopy(pins)
    bad["archives"]["cli"]["revision"] = "0" * 40
    cases.append(bad)
    with patch("rust_channel.subprocess.run", side_effect=AssertionError("unexpected launch")):
        for candidate in cases:
            try:
                exercise(candidate)
            except ValueError:
                continue
            raise AssertionError("accepted invalid candidate")
    return len(cases)


if __name__ == "__main__":
    require(len(sys.argv) == 2, "expected trusted pin file")
    print("candidate admission refusals", refusals(decode(read(Path(sys.argv[1]), 65536))))
