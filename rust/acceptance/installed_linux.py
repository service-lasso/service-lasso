"""Linux installed trials derive every target fact from the executing kernel."""
from dataclasses import dataclass
import os


@dataclass(frozen=True)
class Linux:
    arch: str
    machine: int
    target: str
    manifest: str
    triple: str

    def image(self, data):
        return (len(data) >= 64 and data[:6] == b"\x7fELF\x02\x01"
                and int.from_bytes(data[16:18], "little") in (2, 3)
                and int.from_bytes(data[18:20], "little") == self.machine)


def resolve(system, cpu):
    profiles = {"x86_64": ("x64", 62), "aarch64": ("arm64", 183)}
    if system != "Linux" or cpu not in profiles:
        raise ValueError("unsupported installed host")
    arch, machine = profiles[cpu]
    return Linux(arch, machine, "linux-" + arch, "linux-" + cpu, cpu + "-unknown-linux-gnu")


def native():
    if not hasattr(os, "uname"):
        raise ValueError("Linux required")
    kernel = os.uname()
    return resolve(kernel.sysname, kernel.machine)
