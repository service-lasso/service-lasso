"""Verify diagnostic factors, not product startup behavior."""
import unittest
from windows_startup_matrix import CASES


class Factors(unittest.TestCase):
    def test_single_factor_comparisons(self):
        for baseline, candidate, factor in (("control", "outer-job", "outerJob"), ("outer-job", "owned-job", "job"),
                                             ("outer-job", "catalog", "catalog"),
                                             ("outer-job", "workspace-existing", "workspace"),
                                             ("outer-job", "private-workspace", "workspace"),
                                             ("workspace-existing", "inherited-cache", "cache"),
                                             ("private-workspace", "private-cache", "cache"),
                                             ("private-workspace", "private-product-cache", "cache"),
                                             ("private-cache", "private-product-cache", "cache"),
                                             ("outer-job", "mcp", "mcp"), ("outer-job", "temp-root", "temp"),
                                             ("outer-job", "workspace-name", "workspaceName"),
                                             ("outer-job", "root-name", "rootPrefix")):
            left, right = CASES[baseline], CASES[candidate]
            self.assertEqual({key for key in left if left[key] != right[key]}, {factor})

    def test_control_runs_last_without_extra_job(self):
        self.assertEqual(list(CASES)[-1], "control")
        self.assertFalse(CASES["control"]["outerJob"])

    def test_control_matches_packaging_setup(self):
        self.assertEqual(CASES["control"], dict(outerJob=False, job=False, catalog=False, workspace="absent", cache="absent",
                         mcp=False, temp="staging", workspaceName="workspace-eof", rootPrefix="native-core-proof-"))


if __name__ == "__main__":
    unittest.main()
