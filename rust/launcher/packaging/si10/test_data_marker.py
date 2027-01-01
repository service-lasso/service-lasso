"""Generated data-marker controls, unrun pending exact review."""
import tempfile
import unittest
from pathlib import Path
from data_marker import DataMarker


class DataMarkerControls(unittest.TestCase):
    def test_changed_and_missing_content_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            key = 'a' * 64
            directory = Path(tmp)/'workspace/.service-lasso/native-state/services/run/demo'/key/'data'
            directory.mkdir(parents=True)
            marker = DataMarker(tmp, key)
            try:
                marker.verify()
                path = directory/'si10-generated-marker'
                path.write_bytes(b'different')
                with self.assertRaises(ValueError): marker.verify()
                path.unlink()
                with self.assertRaises(OSError): marker.verify()
            finally:
                marker.close()

    def test_wrong_generation_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ValueError): DataMarker(tmp, '../foreign')


if __name__ == '__main__':
    unittest.main()
