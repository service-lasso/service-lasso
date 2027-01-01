"""The native trial retains only its two closed receipts."""
from pathlib import Path
import re
import unittest

WORKFLOW = Path(__file__).resolve().parents[2] / '.github/workflows/windows-cargo-linker-2740.yml'
EXPECTED = {'${{ runner.temp }}/cargo-linker.json', '${{ runner.temp }}/cargo-linker-diagnostic.json',
            '${{ runner.temp }}/cargo-artifact-detail.json', '${{ runner.temp }}/cargo-layout.json'}


def validate(text):
    marker = 'uses: actions/upload-artifact@'
    if text.count(marker) != 1: raise ValueError('workflow unavailable')
    match = re.search(r'(?m)^          path: \|\n((?:            [^\n]+\n)+)', text.split(marker, 1)[1])
    if not match: raise ValueError('workflow unavailable')
    paths = [line.strip() for line in match.group(1).splitlines()]
    if len(paths) != len(EXPECTED) or set(paths) != EXPECTED: raise ValueError('workflow unavailable')
    if ('windows-latest, target: win32-x64' not in text or 'windows-11-arm, target: win32-arm64' not in text
            or 'timeout-minutes: 120' not in text or 'persist-credentials: false' not in text):
        raise ValueError('workflow unavailable')


class Workflow(unittest.TestCase):
    def test_only_closed_receipts_and_both_hosts(self):
        text = WORKFLOW.read_text(encoding='utf-8'); validate(text)
        for changed in (text.replace('cargo-linker.json', 'private.json'),
                        text.replace('win32-arm64', 'wrong-host'),
                        text.replace('timeout-minutes: 120', 'timeout-minutes: 25')):
            with self.assertRaises(ValueError): validate(changed)


if __name__ == '__main__': unittest.main()
