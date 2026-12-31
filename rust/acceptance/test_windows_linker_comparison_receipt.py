"""Closed paired comparison controls, without native qualification."""
from copy import deepcopy
import unittest
import hashlib

from windows_linker_comparison_receipt import validate


def case(host, natural, elapsed, classes, members):
    return dict(qualified=False, scope=host + "-generated-rustc-lifetime", host=host, testSourceRevision="a"*40,
        runId="123", runAttempt="1", rustcImage="b"*64, rootExit="zero", compiledImage="c"*64,
        compileSampling="best-effort", classesDuringCompile=classes, initialMembers=members,
        naturalJobExit=natural, elapsedMs=elapsed, cleanup="natural-empty" if natural else "abort-verified",
        heldMembersAfterCleanup="none-observed" if members["count"] == "zero" else "observed-exited",
        linkImage="unavailable", vctipImage="unavailable", sameToolDirectory="unavailable",
        matchOriginalBuild="unavailable", loadedSectionIdentity=False, cDependencyExercised=False,
        fixtureDisposition="removed", failure="none" if natural else "natural-timeout")


class Receipt(unittest.TestCase):
    def test_favorable_alternative_remains_unqualified_and_requires_exact_witness(self):
        host = "win32-x64"
        baseline = case(host, False, 120001, ["vctip"], dict(state="complete", count="one", basenameClasses=["vctip"]))
        alternate = case(host, True, 500, ["other"], dict(state="complete", count="zero", basenameClasses=[]))
        row = dict(qualified=False, scope=host + "-generated-linker-comparison", host=host,
                   testSourceRevision="a"*40, runId="123", runAttempt="1", rustcImage="b"*64,
                   rustcRelease="1.100.0", rustcCommit="d"*40, rustcHost="x86_64-pc-windows-msvc",
                   rustLldImage="e"*64, rustLldVersion="20.1.8", sourceImage=hashlib.sha256(b"fn main() {}\n").hexdigest(), sourceBytesSame=True, environmentSame=True,
                   outputPathsDistinct=True, onlyArgumentDelta=True, baseline=baseline, alternative=alternate,
                   baselineWithin30Seconds=False, alternativeWithin30Seconds=True, baselineExitUpperMs="unavailable",
                   alternativeExitUpperMs=1000, gateTiming="last-live-to-job-empty-upper-bound",
                   naturalTiming="post-output-observation", bundledLinkerObserved="verified",
                   bundledLinkerExited="verified", favorableAlternative=True, loadedSectionIdentity=False,
                   cDependencyExercised=False, abiQualified=False, productionQualified=False, fixtureDisposition="removed")
        self.assertEqual(validate(row), row)
        for change in (lambda x: x.update(qualified=True), lambda x: x.update(privatePath="secret"),
                       lambda x: x.update(environmentSame=False), lambda x: x.update(gateTiming="exact"), lambda x: x.update(bundledLinkerObserved="unavailable"),
                       lambda x: x["baseline"].update(cleanup="unknown"),
                       lambda x: x.update(alternativeExitUpperMs=30001), lambda x: x.update(abiQualified=True)):
            broken = deepcopy(row); change(broken)
            with self.assertRaises(ValueError): validate(broken)


if __name__ == "__main__": unittest.main()
