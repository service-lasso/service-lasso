import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class OverlayScratch(unittest.TestCase):
    def test_source_directory_respects_tmpdir(self):
        with tempfile.TemporaryDirectory() as root:
            env = dict(os.environ, TMPDIR=root)
            script = 'import queue_phase_overlay; print(queue_phase_overlay.create_overlay().parent)'
            result = subprocess.run([sys.executable, '-c', script], env=env, cwd=Path(__file__).parent, capture_output=True, text=True, check=True)
            self.assertEqual(Path(result.stdout.strip()), Path(root))


if __name__ == '__main__':
    unittest.main()
