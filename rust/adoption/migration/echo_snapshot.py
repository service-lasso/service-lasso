"""Checks for generated, stopped Echo process snapshots. Never uses a live root."""
import json


def observe(folder, request, url, pid):
    path = folder / "state.json"
    assert request(url + "/action/write-state", {"message": "generated"})["ok"]
    value = json.loads(path.read_bytes())
    assert value["pid"] == pid and value["service"] == "echo-service"


def capture_legacy(root, migrate):
    path = root / "legacy/state.json"
    backup = root / "backup/echo-observation-legacy.json"
    original = path.read_bytes()
    command = "archive-echo-legacy"
    path.write_bytes(b'{"pid":1}')
    migrate(command, "unsupported Echo snapshot")
    path.unlink()
    path.symlink_to(root / "REHEARSAL")
    migrate(command, "redirected member")
    path.unlink()
    path.write_bytes(original)
    assert not backup.exists()
    for _ in range(2):
        assert migrate(command) == {"archived": True, "owner": "legacy"}
    assert backup.read_bytes() == original and backup.stat().st_mode & 0o077 == 0
    backup.write_bytes(b"conflicting")
    migrate(command, "retired Echo snapshot drift")
    assert backup.read_bytes() == b"conflicting"
    backup.write_bytes(original)
    return original


def capture_native(root, migrate, original, runtime):
    backup = root / "backup/echo-observation-native.json"
    for _ in range(2):
        assert migrate("archive-echo-native") == {"archived": True, "owner": "native"}
    assert backup.stat().st_mode & 0o077 == 0
    assert backup.read_bytes() == (runtime / "state.json").read_bytes() != original
    assert (root / "legacy/state.json").read_bytes() == original
    assert (root / "backup/echo-observation-legacy.json").read_bytes() == original
    assert not (root / "return/state.json").exists()
