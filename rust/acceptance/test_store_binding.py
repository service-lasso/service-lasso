"""Changes between generated trials must never qualify a mixed reader set."""
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
import store_binding as binding
import run as controller


class Binding(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.catalog = self.root / "services"
        self.binary = self.root / "bin"
        source = Path(__file__).resolve().parents[2] / "services"
        # A changed manifest or new service requires explicit inventory review.
        for directory in source.iterdir():
            dest = self.catalog / directory.name
            dest.mkdir(parents=True)
            shutil.copyfile(directory / "service.json", dest / "service.json")
        for name in binding.READERS:
            path = self.binary / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(name.encode())
        self.metadata = dict(ok=False, exitCode=0, passedCases={"supported": 8, "refusal-only": 10},
                             liveHandoverReserved=True, remainingCases=3)
        self.store = dict(ok=True, previousReader=True, generatedOnly=True, exitCode=0)

    def run_trials(self, effect=None):
        with patch.object(binding.migration_evidence, "execute", return_value=self.metadata), \
             patch.object(binding.store_evidence, "execute", side_effect=effect, return_value=self.store) as run:
            result = binding.execute(self.root, self.binary)
        self.calls = [c.args[0] for c in run.call_args_list]
        return result["store-binding"].get("generatedBinding", False)

    def test_inventory_and_independent_gate(self):
        self.assertTrue(self.run_trials())
        self.assertEqual(self.calls, list(binding.TRIALS))
        self.metadata["passedCases"].pop("refusal-only")
        self.assertFalse(self.run_trials())

    def test_binding_keeps_aggregate_gap_and_setup_failures_visible(self):
        with patch.object(binding.migration_evidence, "execute", return_value=self.metadata), \
             patch.object(binding.store_evidence, "execute", return_value=self.store):
            result = binding.execute(self.root, self.binary)
        self.assertTrue(result["store-binding"]["generatedBinding"])
        self.assertFalse(result["store-binding"]["ok"])
        self.assertEqual(result["migration"]["remainingCases"], 3)
        result = {}
        controller.fail_store_binding(result, OSError())
        self.assertEqual(set(result), {"migration", *binding.TRIALS, "store-binding"})
        self.assertTrue(all(not row["ok"] for row in result.values()))

    def test_partial_or_inconsistent_metadata_is_refused(self):
        for key, bad in (("ok", True), ("remainingCases", -1),
                         ("remainingCases", False), ("exitCode", False),
                         ("liveHandoverReserved", False)):
            with patch.dict(self.metadata, {key: bad}):
                self.assertFalse(self.run_trials())
        with patch.dict(self.metadata["passedCases"], {"supported": 1}):
            self.assertFalse(self.run_trials())
        with patch.dict(self.metadata, {"unexpected": True}):
            self.assertFalse(self.run_trials())

    def test_other_hosts_keep_metadata_without_borrowing_store_results(self):
        with patch.object(binding.sys, "platform", "win32"), \
             patch.object(binding.migration_evidence, "execute", return_value=self.metadata) as run:
            result = binding.execute(self.root, self.binary)
            run.assert_called_once_with(self.binary, self.root)
            self.assertIs(result["migration"], self.metadata)
            self.assertFalse(result["store-binding"]["ok"])

    def test_catalog_drift_before_execution(self):
        extra = self.catalog / "unreviewed"
        extra.mkdir()
        self.assertFalse(self.run_trials())
        self.assertFalse(self.calls)
        extra.rmdir()
        manifest = self.catalog / "php/service.json"
        data = manifest.read_bytes()
        manifest.unlink()
        self.assertFalse(self.run_trials())
        other = self.root / "other"
        other.write_bytes(data)
        manifest.symlink_to(other)
        self.assertFalse(self.run_trials())
        manifest.unlink()
        manifest.write_bytes(data + b" ")
        self.assertFalse(self.run_trials())
        manifest.write_bytes(b'{"id":"php","id":"php"}')
        with self.assertRaises(ValueError):
            binding.identity(manifest, 1024, True)

    def test_each_reader_rejects_missing_redirected_and_substituted_bytes(self):
        for name in binding.READERS:
            path = self.binary / name
            original = path.read_bytes()
            path.unlink()
            self.assertFalse(self.run_trials())
            target = self.root / "reader-target"
            target.write_bytes(original)
            path.symlink_to(target)
            self.assertFalse(self.run_trials())
            path.unlink()
            path.write_bytes(original)
            def swap(trial, *_):
                path.write_bytes(original + b"changed")
                return self.store
            self.assertFalse(self.run_trials(swap))
            path.write_bytes(original)
            target.unlink()

    def test_growth_is_bounded_and_short_reads_fail(self):
        from io import BytesIO
        for size in (6, 1048599):
            growing = BytesIO(b"x" * (size + 1024))
            with self.assertRaises(ValueError):
                binding.hash_exact(growing, size)
            self.assertEqual(growing.tell(), size + 1)
            with self.assertRaises(ValueError):
                binding.hash_exact(BytesIO(b"x" * (size - 1)), size)

    def test_last_reader_swap_with_identical_bytes(self):
        def swap(name, *_):
            if name == binding.TRIALS[-1]:
                path = self.binary / "lasso-native"
                replacement = self.binary / "replacement"
                replacement.write_bytes(path.read_bytes())
                replacement.replace(path)
            return self.store
        self.assertFalse(self.run_trials(swap))

    def test_false_success_and_skipped_or_duplicate_driver(self):
        for key, bad in (("previousReader", 1), ("exitCode", False), ("generatedOnly", False)):
            with patch.dict(self.store, {key: bad}):
                self.assertFalse(self.run_trials())
        for names in (binding.TRIALS[:-1], binding.TRIALS + binding.TRIALS[:1]):
            with patch.object(binding, "TRIALS", names):
                self.assertFalse(self.run_trials())


if __name__ == "__main__":
    unittest.main()
