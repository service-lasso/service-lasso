import tempfile
import unittest
from pathlib import Path
from windows_reload_effects import require_effect


class Effects(unittest.TestCase):
    def test_cumulative_counts_and_repeated_or_late_effect(self):
        with tempfile.TemporaryDirectory() as root:
            data=Path(root);path=data/'effects'
            require_effect(data,0)
            for count in (1,2,3):
                with path.open('ab') as stream: stream.write(b'x')
                require_effect(data,count)
                with self.assertRaises(ValueError): require_effect(data,count-1)
            with path.open('ab') as stream: stream.write(b'x')
            with self.assertRaises(ValueError): require_effect(data,3)
            path.write_bytes(b'xyx')
            with self.assertRaises(ValueError): require_effect(data,3)
            for invalid in (-1,4,True,1.0):
                with self.assertRaises(ValueError): require_effect(data,invalid)

    def test_missing_and_redirected_effect_refused(self):
        with tempfile.TemporaryDirectory() as root:
            data=Path(root);path=data/'effects'
            with self.assertRaises(ValueError): require_effect(data,1)
            other=data/'other';other.write_bytes(b'x')
            try: path.symlink_to(other)
            except OSError: self.skipTest('symlink unavailable')
            for count in (0,1):
                with self.assertRaises(ValueError): require_effect(data,count)


if __name__ == '__main__': unittest.main()
