"""Producer-to-validator contract for individual diagnostic receipts."""
from copy import deepcopy
import unittest

import windows_linker_case_receipt as receipt
from test_windows_linker_comparison_receipt import case


class CaseReceipt(unittest.TestCase):
    def test_closed_cases_and_forgery(self):
        host = "win32-x64"
        result = case(host, True, 500, ["other"], dict(state="complete", count="zero", basenameClasses=[]))
        row = receipt.make(host, "a" * 40, "123", "1", "lld-link", "b" * 64, "e" * 64,
                           receipt.SOURCE_SHA, result, 1000, "verified")
        self.assertEqual(receipt.validate(row), row)
        self.assertTrue(row["within30Seconds"])
        baseline = receipt.make(host, "a" * 40, "123", "1", "default", "b" * 64, "e" * 64,
                                receipt.SOURCE_SHA, result, 30001, "not-applicable")
        self.assertFalse(baseline["within30Seconds"])
        for change in (lambda x: x.update(sourceImage="f" * 64), lambda x: x.update(sourceImage=[]),
                       lambda x: x.update(privatePath="secret"), lambda x: x.update(qualified=True),
                       lambda x: x.update(within30Seconds=False), lambda x: x.update(linkerExited="unavailable"),
                       lambda x: x.update(abiQualified=True)):
            altered = deepcopy(row)
            change(altered)
            with self.assertRaises(ValueError):
                receipt.validate(altered)


if __name__ == "__main__":
    unittest.main()
