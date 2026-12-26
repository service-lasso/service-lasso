import shutil
import subprocess
import unittest
from pathlib import Path

from broker_trial import BrokerTrial


class RunCache(unittest.TestCase):
    def setUp(self):
        self.trial = BrokerTrial()
        self.addCleanup(shutil.rmtree, self.trial.root, ignore_errors=True)
        self.results = {key: {"ok": True} for key in
                        ("operator-profile", "broker-bootstrap", "browser", "operator-return")}

    def test_no_cleanup_for_failure_missing_receipt_or_leftover_trial(self):
        trial = self.trial
        with self.assertRaises(ValueError):
            trial.finish(self.results)
        (trial.cache / "entry").mkdir()
        (trial.cache / "entry/receipt.json").write_text("{}")
        with self.assertRaises(ValueError):
            trial.finish({**self.results, "browser": {"ok": False}})
        (trial.root / "unconfirmed").mkdir()
        with self.assertRaises(ValueError):
            trial.finish(self.results)
        self.assertTrue(trial.cache.exists())

    def test_receipt_must_be_stable_and_all_launches_observed(self):
        trial = self.trial
        receipt = trial.cache / "entry/receipt.json"
        receipt.parent.mkdir()
        receipt.write_text("a")
        trial.observe()
        with self.assertRaises(ValueError):
            trial.finish(self.results)
        receipt.write_text("b")
        with self.assertRaises(ValueError):
            trial.observe()
        receipt.write_text("a")
        for _ in range(3):
            trial.observe()
        self.assertEqual(trial.finish(self.results)["sharedPayloads"], 1)
        self.assertFalse(trial.root.exists())

    def test_replaced_cache_refused(self):
        trial = self.trial
        trial.cache.rename(trial.root / "previous")
        trial.cache.mkdir(mode=0o700)
        with self.assertRaises(ValueError):
            trial.finish(self.results)
        self.assertTrue(trial.cache.exists())

    def test_drivers_reject_aliases_public_and_unrelated_paths(self):
        trial = self.trial
        module = Path(__file__).with_name("broker-trial.mjs").resolve().as_uri()
        program = f'import {{ brokerTrial }} from "{module}"; await brokerTrial(process.argv.slice(1))'

        def allowed(root):
            return subprocess.run(["node", "--input-type=module", "-e", program, "--",
                                   "--suite-cache", root], stderr=subprocess.DEVNULL).returncode == 0
        self.assertTrue(allowed(trial.root))
        self.assertFalse(allowed(trial.cache))
        alias = trial.root / "lasso-acceptance-alias"
        alias.symlink_to(trial.root)
        self.assertFalse(allowed(alias))
        trial.cache.chmod(0o755)
        self.assertFalse(allowed(trial.root))


if __name__ == "__main__":
    unittest.main()
