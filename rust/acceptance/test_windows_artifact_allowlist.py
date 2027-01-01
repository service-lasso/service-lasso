"""Verify only closed path-free evidence is uploaded by the Windows workflow."""
from pathlib import Path
import re
import unittest

WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/installed-windows-preflight.yml"
EXPECTED = [
    {"${{ runner.temp }}/packages/package-diagnostic.json", "${{ runner.temp }}/packages/core-linker-provenance.json", "${{ runner.temp }}/packages/launcher-diagnostic.json",
     "${{ runner.temp }}/packages/keyboard-diagnostic.json", "${{ runner.temp }}/packages/interrupted-diagnostic.json",
     "${{ runner.temp }}/packages/interrupted-substage.json", "${{ runner.temp }}/packages/relay-proof.json",
     "${{ runner.temp }}/packages/signed-diagnostic.json", "${{ runner.temp }}/packages/signed-build-substage.json", "${{ runner.temp }}/packages/keyboard-progress.json",
     "${{ runner.temp }}/packages/signed-partial.json", "${{ runner.temp }}/packages/signed-build-layout.json",
     "${{ runner.temp }}/packages/signed-release-observation.json",
     "${{ runner.temp }}/packages/interrupted-partial.json",
     "${{ runner.temp }}/packages/supervised-partial.json"},
    {"${{ runner.temp }}/packages.json", "${{ runner.temp }}/packages/core-linker-provenance.json", "${{ runner.temp }}/packages/relay-proof.json", "${{ runner.temp }}/packages/keyboard-progress.json",
     "${{ runner.temp }}/packages/signed-partial.json", "${{ runner.temp }}/packages/signed-build-layout.json",
     "${{ runner.temp }}/packages/signed-release-observation.json",
     "${{ runner.temp }}/packages/interrupted-partial.json",
     "${{ runner.temp }}/packages/supervised-partial.json"},
]


def validate(text):
    blocks = text.split("uses: actions/upload-artifact@")
    if len(blocks) != 3:
        raise ValueError("artifact action count")
    for block, expected in zip(blocks[1:], EXPECTED):
        match = re.search(r"(?m)^          path: \|\n((?:            [^\n]+\n)+)", block)
        if not match:
            raise ValueError("artifact path shape")
        paths = [line.strip() for line in match.group(1).splitlines()]
        if len(paths) != len(expected) or set(paths) != expected:
            raise ValueError("artifact path allowlist")


class ArtifactAllowlist(unittest.TestCase):
    def test_current_workflow_and_mutated_upload_refused(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        validate(text)
        for altered in (text.replace("${{ runner.temp }}/packages.json", "${{ runner.temp }}/packages/pins.json"),
                        text.replace("${{ runner.temp }}/packages.json", "${{ runner.temp }}/packages.json\n            ${{ runner.temp }}/packages/pins.json")):
            with self.assertRaises(ValueError):
                validate(altered)


if __name__ == "__main__":
    unittest.main()
