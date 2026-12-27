"""One private extraction across real REST, viewer, HTTP and stdio SDK journeys."""
import json
from pathlib import Path
import sys

from installed_http import exercise_http, verify_http
from installed_linux import native
from installed_sdk import HERE, decode, read, require, run, same, validate


def verify_all(receipt, identity, reference):
    require(isinstance(receipt, dict) and isinstance(receipt.get("sdk"), dict), "missing SDK")
    verify_http(receipt.get("http"))
    validate(receipt["sdk"], identity, reference)
    rest = decode(read(HERE / "installed_rest.json", 65536))
    rest["referenceDigest"] = identity["reference"]
    observed = {key: sorted(reference[key]) for key in ("tools", "resources", "templates")}
    expected = dict(scope=f"{native().target}-installed-transports", qualified=False,
                    sdk=receipt["sdk"], rest=rest, http=receipt["http"],
                    viewer=dict(ok=True, launches=3, viewer=True, simultaneousReplayDenied=True,
                                expiredDenied=True, disabledByDefault=True),
                    stdio=dict(transport="stdio", ok=True, observed=observed,
                               **{k: len(v) for k, v in observed.items()}))
    require(same(receipt, expected), "installed transport observations")


def journeys(sdk, observe, identity, reference):
    receipt = dict(scope=f"{native().target}-installed-transports", qualified=False, sdk=sdk,
                   http=exercise_http(observe), rest=observe("http.mjs", "--focused"), viewer=observe("ingress.mjs"),
                   stdio=observe("../api/tests/stdio.mjs", "--installed-observations"))
    verify_all(receipt, identity, reference)
    return receipt


if __name__ == "__main__":
    require(len(sys.argv) == 2, "development pins required")
    print(json.dumps(run(decode(read(Path(sys.argv[1]), 65536)), additional_journeys=journeys), sort_keys=True))
