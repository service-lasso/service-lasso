"""Independent installed comparison and live continuity expectations."""
import re
import secrets

from continuity import TRIALS
from installed_sdk import HERE, decode, read, require, same

COMPARISONS = ("discovery", "config", "diagnostics-bundle")
CONTINUITY = ("current-logs", "resume", "mcp-http-continuity",
              "http-capacity-1", "http-capacity-2", "http-capacity-3")


def verify_http(report):
    expected = decode(read(HERE / "installed_comparisons.json", 65536))
    require(isinstance(expected, dict) and expected.keys() == set(COMPARISONS), "comparison inventory")
    require(isinstance(report, dict) and report.keys() == {"comparisons", "continuity", "outside"},
            "installed HTTP fields")
    require(same(report["comparisons"], expected) and report["outside"] == ["broker-event-pages"],
            "installed HTTP comparisons")
    rows = report["continuity"]
    require(isinstance(rows, dict) and rows.keys() == set(CONTINUITY), "continuity inventory")
    seen = set()
    for name, row in rows.items():
        challenge = row.get("trial") if isinstance(row, dict) else None
        require(isinstance(challenge, str) and re.fullmatch(r"[a-f0-9]{32}", challenge)
                and challenge not in seen, "missing or repeated trial")
        seen.add(challenge)
        require(same(row, dict(TRIALS[name][1], ok=True, trial=challenge)), "continuity result")


def exercise_http(observe):
    comparisons = {name: observe(name + ".mjs") for name in COMPARISONS}
    rows = {}
    for name in CONTINUITY:
        script, fields = TRIALS[name]
        challenge = secrets.token_hex(16)
        row = observe("../" + script, challenge)
        require(same(row, dict(fields, ok=True, trial=challenge)), "unexpected live response")
        rows[name] = row
    report = dict(comparisons=comparisons, continuity=rows, outside=["broker-event-pages"])
    verify_http(report)
    return report
