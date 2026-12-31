"""Closed generated tool-lifetime receipts retain explicit limits."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest

from windows_tool_lifetime_receipt import validate, write


class Receipt(unittest.TestCase):
    def test_closed_negative_and_abort_contract(self):
        row = dict(qualified=False, scope="win32-arm64-generated-rustc-lifetime", host="win32-arm64",
                   testSourceRevision="a"*40, runId="123", runAttempt="1", rustcImage="b"*64,
                   rootExit="zero", compiledImage="c"*64, compileSampling="best-effort", classesDuringCompile=["link", "vctip"],
                   initialMembers=dict(state="complete", count="one", basenameClasses=["vctip"]),
                   naturalJobExit=False, elapsedMs=120032, cleanup="abort-verified",
                   heldMembersAfterCleanup="observed-exited", linkImage="unavailable", vctipImage="unavailable",
                   sameToolDirectory="unavailable", matchOriginalBuild="unavailable", loadedSectionIdentity=False,
                   cDependencyExercised=False, fixtureDisposition="removed", failure="natural-timeout")
        self.assertEqual(validate(row), row)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "receipt.json"; write(path, row)
            self.assertNotIn(directory, path.read_text())
        for change in (lambda x: x.update(naturalJobExit=True), lambda x: x.update(privatePath="secret"),
                       lambda x: x["classesDuringCompile"].append("secret.exe"),
                       lambda x: x.update(vctipImage="C:/private"),
                       lambda x: x.update(vctipImage="d"*64), lambda x: x.update(linkImage="e"*64),
                       lambda x: x.update(sameToolDirectory="same"),
                       lambda x: x.update(cleanup="unknown"),
                       lambda x: x.update(cDependencyExercised=True), lambda x: x.update(compileSampling="complete")):
            altered = deepcopy(row); change(altered)
            with self.assertRaises(ValueError): validate(altered)
        self.assertNotIn("secret", json.dumps(row))


if __name__ == "__main__":
    unittest.main()
