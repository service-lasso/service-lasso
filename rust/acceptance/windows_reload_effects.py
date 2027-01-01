"""Fail closed unless the generated append-only effect count is exact."""


def require_effect(data, count):
    if type(count) is not int or not 0 <= count <= 3:
        raise ValueError("effect count unavailable")
    path = data / "effects"
    if path.is_symlink():
        raise ValueError("effect count unavailable")
    if count == 0:
        if path.exists(): raise ValueError("effect count unavailable")
        return
    if not path.is_file() or path.stat().st_size != count:
        raise ValueError("effect count unavailable")
    with path.open("rb") as stream:
        value = stream.read(count + 1)
    if value != b"x" * count:
        raise ValueError("effect count unavailable")
