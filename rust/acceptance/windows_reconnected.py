"""Original post-recovery data, client and catalog checks for an owned gateway."""
import hashlib
from pathlib import Path



def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def current_files(root):
    return {str(path.relative_to(root)): digest(path) for path in root.rglob("*") if path.is_file()}


def verify(request, data, home, launcher, cli_file, tui_file, pin, env, token, origin, baseline):
    require(request("/api/health")["status"] == "ok", "reopened health")
    snapshot = request("/api/services")["services"]
    demo, = [row for row in snapshot if row["id"] == "demo"]
    require(demo["lifecycle"]["running"] is False and (data / "first").read_bytes() == b"ok"
            and (data / "effects").read_bytes() == b"x", "reopened data or replay")
    cache, catalog = home / "workspace/.service-lasso-operators", home / "services"
    require(current_files(cache) == baseline["cache"], "cold client cache changed")
    require(current_files(catalog) == baseline["catalog"], "cold client catalog changed")
    require(digest(cli_file) == pin["cli"]["binarySha256"] and digest(tui_file) == pin["tui"]["binarySha256"],
            "reopened client identity")
    import windows_installed_cli
    cli_reopened = windows_installed_cli.exercise(home, launcher, digest(launcher), cli_file,
                                                  pin["cli"]["binarySha256"], origin, env, token, denied=False)
    require(current_files(cache) == baseline["cache"], "cold client cache changed after reconnect")
    require(current_files(catalog) == baseline["catalog"], "cold client catalog changed after reconnect")
    return cli_reopened
