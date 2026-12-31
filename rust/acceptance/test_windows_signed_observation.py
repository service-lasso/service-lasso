"""Closed projection controls; observations do not qualify a native journey."""
from copy import deepcopy
import tempfile
from pathlib import Path
import unittest

from windows_signed_observation import validate, write


class Observation(unittest.TestCase):
    def test_closed_fields_and_unproved_profile(self):
        row = dict(qualified=False, scope="win32-x64-signed-release-observation", host="win32-x64",
                   testSourceRevision="a"*40, runId="12", runAttempt="1", coreRevision="b"*40,
                   coreArchive="c"*64, launcherImage="d"*64, apiImage="e"*64, gatewayImage="f"*64,
                   custodianImage="1"*64, testImage="2"*64, package="lasso-api", profile="native-release",
                   launcherName="service-lasso.exe", testTarget="windows_update",
                   testName="other", physicalShape=["native-triple", "release", "build", "other", "hex", "out"],
                   componentNames=dict(api="exact", gateway="hashed"), componentParents=dict(api="expected", gateway="other"),
                   componentShapes=dict(api=["native-triple", "release"], gateway=["other"]),
                   componentAncestry=dict(api="under-target", gateway="under-target"),
                   reportedApiImage="3"*64, reportedGatewayImage="4"*64,
                   archiveEquality=dict(api=True, gateway=False, custodian=True),
                   siblingsHeld=dict(custodian=True, processFixture=False, recoveryFixture=True),
                   sourceAndParentsHeld=True, compilerInvocation=False)
        self.assertEqual(validate(row), row)
        with tempfile.TemporaryDirectory() as tmp:
            write(Path(tmp) / "receipt.json", row)
        for change in (lambda x: x.update(qualified=True), lambda x: x.update(privatePath="secret"),
                       lambda x: x["physicalShape"].append("private-name"),
                       lambda x: x["componentParents"].update(api="C:/private"),
                       lambda x: x["archiveEquality"].update(api=1),
                       lambda x: x.update(sourceAndParentsHeld=False)):
            altered = deepcopy(row); change(altered)
            with self.assertRaises(ValueError): validate(altered)


if __name__ == "__main__":
    unittest.main()
