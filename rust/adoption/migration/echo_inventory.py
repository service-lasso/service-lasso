"""Negative controls on real, stopped generated stores only."""


def challenge(migrate, command, owner, backup, target, returning):
    output = target / "echo.sqlite"
    proof = backup / ("echo-observation-native.json" if returning else "echo-observation-legacy.json")
    prior = proof.read_bytes()
    original = (owner / "echo.sqlite").read_bytes()
    log = owner / "echo.log"
    before = log.read_bytes() if log.exists() else None

    def refused(reason):
        migrate(command, reason)
        assert not output.exists()
        assert (owner / "echo.sqlite").read_bytes() == original

    unknown = owner / "foreign.db"
    unknown.write_bytes(b"foreign")
    refused("unmapped Echo member")
    assert unknown.read_bytes() == b"foreign"
    unknown.unlink()
    redirect = target / ("state.json" if returning else "echo.sqlite")
    redirect.symlink_to(proof)
    migrate(command, "unmapped Echo member" if returning else "redirected member")
    assert redirect.is_symlink() and proof.read_bytes() == prior
    redirect.unlink()
    proof.write_bytes(b"conflict")
    refused("retired Echo snapshot drift")
    assert proof.read_bytes() == b"conflict"
    proof.write_bytes(prior)
    foreign = backup / "other"
    foreign.mkdir()
    refused("unmapped Echo member")
    foreign.rmdir()
    assert (log.read_bytes() if log.exists() else None) == before
    if not returning:
        output.write_bytes(b"foreign")
        migrate(command, "divergent database destination")
        assert output.read_bytes() == b"foreign" and not (backup / "echo.sqlite").exists()
        output.unlink()
        pending = target / "echo.migration-pending"
        pending.write_bytes(b"foreign pending")
        migrate(command, "divergent pending restore")
        assert pending.read_bytes() == b"foreign pending" and not (backup / "echo.sqlite").exists()
        pending.unlink()
        return 6
    retained_backup = (backup / "echo.sqlite").read_bytes()
    output.write_bytes(b"foreign return")
    migrate(command, "divergent database destination")
    assert output.read_bytes() == b"foreign return"
    assert (backup / "echo.sqlite").read_bytes() == retained_backup
    assert (owner / "echo.sqlite").read_bytes() == original
    output.unlink()
    pending = target / "echo.migration-pending"
    pending.write_bytes(b"foreign pending return")
    migrate(command, "divergent pending restore")
    assert pending.read_bytes() == b"foreign pending return" and not output.exists()
    assert (backup / "echo.sqlite").read_bytes() == retained_backup
    assert (owner / "echo.sqlite").read_bytes() == original
    pending.unlink()
    return 6
