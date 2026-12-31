"""Contract denials only; these do not substitute for installed live evidence."""
from copy import deepcopy
import unittest

from continuity import TRIALS
from installed_http import COMPARISONS, CONTINUITY, verify_http
from installed_sdk import HERE, decode, read


class InstalledHttpContracts(unittest.TestCase):
    def setUp(self):
        comparisons = decode(read(HERE / "installed_comparisons.json", 65536))
        self.report = {"comparisons": comparisons, "continuity": {
            name: dict(TRIALS[name][1], ok=True, trial=f"{index+1:032x}")
            for index, name in enumerate(CONTINUITY)
        }, "outside": ["broker-event-pages"]}

    def test_exact_contract_and_changed_evidence(self):
        verify_http(self.report)
        for mutate in (
            lambda r: r["comparisons"].pop(COMPARISONS[0]),
            lambda r: r["comparisons"]["diagnostics-bundle"].update(refusals=8),
            lambda r: r["continuity"].pop("resume"),
            lambda r: r["continuity"]["resume"].update(workerRecovered=False),
            lambda r: r["continuity"]["http-capacity-3"].update(trial=r["continuity"]["http-capacity-2"]["trial"]),
            lambda r: r["continuity"]["current-logs"].update(ok=1),
            lambda r: r.update(outside=[]),
        ):
            altered = deepcopy(self.report)
            mutate(altered)
            with self.assertRaises(ValueError): verify_http(altered)

if __name__ == "__main__": unittest.main()
