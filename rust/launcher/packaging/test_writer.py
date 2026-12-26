"""A successful process exit alone cannot establish compatibility."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import writer


class WriterReader(unittest.TestCase):
    @patch("writer.subprocess.run")
    def test_stopped_reader_must_bind_exact_record_and_preserve_files(self, run):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            work = root / "work"
            catalog = root / "catalog"
            catalog.mkdir()
            state = work / ".service-lasso/native-state/state.json"
            state.parent.mkdir(parents=True)
            state.write_bytes(b'{"generation":1}')
            actual = dict(generation=1, selectionAuthorized=False, scope="operator-workflow-command-v2")
            args = (root / "gateway", work, catalog)
            valid = json.dumps(actual).encode()
            run.return_value = subprocess.CompletedProcess([], 0, valid, b"")
            self.assertEqual(writer.inspect(*args), 1)
            for update in [dict(generation=True), dict(generation=0), dict(selectionAuthorized=0),
                           dict(selectionAuthorized=True), dict(scope="operator-workflow-v1"),
                           dict(unexpected=True)]:
                run.return_value.stdout = json.dumps({**actual, **update}).encode()
                with self.assertRaises(ValueError):
                    writer.inspect(*args)
            for data in (b"{}", b'{"generation":1,' + valid[1:], b" " * 1024 + valid):
                run.return_value.stdout = data
                with self.assertRaises(ValueError):
                    writer.inspect(*args)

            def change(*args, **kwargs):
                (catalog / "changed").write_bytes(b"changed")
                return subprocess.CompletedProcess([], 0, valid, b"")

            run.side_effect = change
            with self.assertRaisesRegex(ValueError, "changed"):
                writer.inspect(*args)
