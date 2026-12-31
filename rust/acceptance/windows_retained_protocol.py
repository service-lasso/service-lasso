"""Bounded binary frames for the generated retained terminal controller."""
import json


def write_marker(stream, marker):
    if marker not in ("READY", "LOSS"):
        raise ValueError("retained frame marker")
    stream.write(marker.encode("ascii") + b"\n"); stream.flush()


def write_result(stream, result):
    raw = json.dumps(result, separators=(",", ":"), sort_keys=True).encode("utf-8")
    if not raw or len(raw) > 4095 or b"\r" in raw or b"\n" in raw:
        raise ValueError("retained frame size")
    stream.write(raw + b"\n"); stream.flush()


def validate(raw):
    if type(raw) is not bytes or not 1 < len(raw) <= 4096 or not raw.endswith(b"\n"):
        raise ValueError("retained terminal framing-malformed")
    if b"\r" in raw:
        raise ValueError("retained terminal framing-crlf")
    if b"\n" in raw[:-1]:
        raise ValueError("retained terminal framing-malformed")
    return raw
