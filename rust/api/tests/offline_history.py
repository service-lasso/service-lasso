"""Only generated, closed direct-stdin roots are eligible for destructive controls."""
import copy
import json
import subprocess


def prove(binary, work):
    base = work / ".service-lasso/native-state"
    paths = [base / name for name in ("state.json", "accepted.json")]
    original = [path.read_bytes() for path in paths]
    state = json.loads(original[0])
    assert state == json.loads(original[1])
    saved = state["documents"]["lifecycle-v1"]
    segment = base / ("audit-" + saved["history"]["sealed"][0] + ".jsonl")
    payload = segment.read_bytes()

    def inventory():
        return {p.relative_to(base): p.read_bytes() for p in base.rglob("*") if p.is_file()}

    def probe(ok):
        before = inventory()
        result = subprocess.run([binary / "lasso-gateway", "--inspect-stopped-history", work],
                                timeout=10, env={"PATH": ""}, capture_output=True)
        assert inventory() == before
        if ok:
            assert result.returncode == 0 and not result.stderr, result.stderr[:100]
            assert json.loads(result.stdout) == dict(
                scope="operator-workflow-command-doctor-update-accounting-history-v6",
                generation=state["generation"], minimumReaderVersion=state.get("minimumReaderVersion", 1),
                queuePresent=False, metricsPresent=False, selectionAuthorized=False)
        else:
            assert result.returncode == 1 and not result.stdout and result.stderr == b"Error: history refused\n"

    def change_input(row):
        item = next(i for i in row["audit"] if i["action"] == "service.stdin.write" and i["ok"])
        item["metadata"]["byteLength"] += 1

    probe(True)
    try:
        segment.write_bytes(payload + b" ")
        probe(False)
        segment.unlink()
        probe(False)
    finally:
        segment.write_bytes(payload)
        segment.chmod(0o600)
    try:
        for mutate in (change_input, lambda row: row["audit"].pop(),
                       lambda row: row["history"].update(head="0"*64),
                       lambda row: row.update(retired_segments=["0"*64])):
            bad = copy.deepcopy(state)
            mutate(bad["documents"]["lifecycle-v1"])
            for path in paths:
                path.write_text(json.dumps(bad))
            probe(False)
    finally:
        for path, data in zip(paths, original):
            path.write_bytes(data)
    probe(True)
