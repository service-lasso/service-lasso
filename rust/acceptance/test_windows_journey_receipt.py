"""Synthetic receipt validator controls, not native qualification."""
from copy import deepcopy
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from windows_journey_receipt import REMAINING, validate, signed_identity
import installed_windows_candidate as candidate
import windows_signed_result


class Receipt(unittest.TestCase):
    def setUp(self):
        self.target, self.source, self.run, self.attempt = "win32-x64", "a" * 40, "123", "1"
        self.revisions = dict(core="b" * 40, cli="c" * 40, tui="d" * 40,
                              **{"before-core": "e" * 40, "before-cli": "f" * 40, "tui-builder": candidate.BUILDER})
        self.pins = dict(current=dict(core=dict(sha256="1" * 64, revision="b" * 40), cli=dict(sha256="2" * 64, binarySha256="3" * 64),
                                      tui=dict(sha256="4" * 64)),
                         prior=dict(core=dict(sha256="5" * 64), cli=dict(sha256="6" * 64)))
        self.hashes = {k: {role: pin["sha256"] for role, pin in pair.items()} for k, pair in self.pins.items()}
        self.signed_files = dict(testPath="fixture/windows_update-test.exe", testSha256="9" * 64, recoveryFixture="a" * 64)
        self.interrupted_files = dict(candidate="c" * 64, holdSource="d" * 64, stateFixture="e" * 64)
        self.bound = (self.hashes, "7" * 64, "8" * 64, "f" * 64, self.signed_files, self.interrupted_files)
        runs = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                     terminalRestored=True, columns=c, rows=r) for c, r in ((80, 24), (120, 36))]
        cli = [dict(launcher="8" * 64, cli="3" * 64, denied=value) for value in (False, True)]
        self.row = dict(qualified=False, scope="windows-development-package-preflight",
                        coreLinkerReceiptSha256=None,
                        host=dict(target=self.target, processMachine=0, nativeMachine=0x8664,
                                  rustHost="x86_64-pc-windows-msvc"), sources=self.revisions,
                        testSourceRevision=self.source, runId=self.run, runAttempt=self.attempt, producer={**candidate.PRODUCER, "materialization": "exact"},
                        hashes=self.hashes, coldInstalls=2, keyboardReload=dict(qualified=False,
                        scope="win32-x64-installed-keyboard-reload", baseline=runs[0].copy(), runs=runs, coreArchive="1" * 64,
                        tuiArchive="4" * 64, fixture="7" * 64, cli=cli,
                        rest=["read", "denied"], mcp=["read", "denied"], recovery=dict(oldWorkerExited=True,
                        replacement=True, serviceContinuity=True, retainedTerminal=True, postRecoveryKeyboard=True),
                        gatewayRecovery=dict(oldGatewayExited=True, priorJobEmpty=True, reopened=True,
                                             retainedData=True, noReplay=True, clientCacheUnchanged=True, clientCatalogUnchanged=True, cliReconnected=cli[0])),
                        signedUpdate=dict(qualified=False, scope="win32-x64-packaged-gateway-signed-update",
                        source="b" * 40, coreArchive="1" * 64, **self.signed_files, fixture="7" * 64,
                        cargoLayout=dict(inheritedTarget="different", inheritedBuild="unset", targetEnv="matches", buildEnv="matches",
                                         reportedParent="expected-deps", physicalParent="target-debug-deps", physicalShape=["debug", "deps"], testName="hashed-test-name", cargoParent="same"), stages=["ready", "available", "activated", "available", "rolled_back", "available",
                                "activated", "recovered", "recovered", "rolled_back"],
                        remaining=["signed-channel-operator-continuity", "interrupted-upgrade", "worker-handle-custody"]),
                        interruptedUpdate=dict(qualified=False, scope="win32-x64-packaged-gateway-interrupted-trial",
                        coreArchive="1" * 64, source="b" * 40, testSource=self.source, baseline="f" * 64,
                        **self.interrupted_files, trialRecorded=True, candidateOwned=True, priorJobEmpty=True,
                        baselineRestored=True, retainedData=True, noReplay=True,
                        remaining=["signed-channel-operator-continuity", "full-interruption-matrix"]),
                        remaining=REMAINING.copy())

    def check(self, row):
        validate(row, self.pins, self.target, self.source, self.run, self.attempt, self.revisions, self.bound)

    def test_producer_and_verifier_share_explicit_missing_cases(self):
        self.assertEqual(REMAINING, ["remaining-cli-rest-mcp-tui-cases", "prior-current-prior-installed",
                                    "tui-disconnect-reconnect", "signed-channel-operator-continuity",
                                    "remaining-interruption-rollback-matrix", "four-host-single-candidate",
                                    "current-source-tui-packaging-384-387", "terminal-parity-388", "installed-launcher-recovery-2769"])
        self.assertEqual(self.row["remaining"], REMAINING)

    def test_closed_result(self):
        self.check(self.row)
        changed = deepcopy(self.row); changed['coreLinkerReceiptSha256'] = '0' * 64
        with self.assertRaises(ValueError): self.check(changed)

    def test_signed_fixture_identity_rejects_absolute_and_traversal_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            deps = root / "drivers/debug/deps"
            deps.mkdir(parents=True)
            test = deps / "windows_update-abcdef0123456789.exe"
            recovery = root / "drivers/debug/update-recovery-worker.exe"
            test.write_bytes(b"generated test fixture")
            recovery.write_bytes(b"generated recovery fixture")
            signed = dict(testPath="drivers/debug/deps/" + test.name,
                          testSha256=hashlib.sha256(test.read_bytes()).hexdigest(),
                          recoveryFixture=hashlib.sha256(recovery.read_bytes()).hexdigest())
            with patch("windows_journey_receipt.inputs.native"):
                self.assertEqual(signed_identity(signed, root, self.target), signed)
                for code, category in ((3, "not-found"), (5, "denied"), (32, "sharing"), (123, "invalid"),
                                       (267, "not-directory"), (999, "other")):
                    error = OSError("private path must not be emitted")
                    error.winerror = code
                    with patch.object(Path, "samefile", side_effect=error):
                        with self.assertRaisesRegex(ValueError, "^signed test directory " + category + "$"):
                            signed_identity(signed, root, self.target)
                for path in (str(test), "../" + signed["testPath"],
                             "drivers/debug/deps/../" + test.name,
                             "drivers\\debug\\deps\\" + test.name):
                    with self.assertRaises(ValueError):
                        signed_identity({**signed, "testPath": path}, root, self.target)
                test.unlink()
                with self.assertRaisesRegex(ValueError, "^signed test image unavailable$"):
                    signed_identity(signed, root, self.target)
                test.write_bytes(b"generated test fixture")
                recovery.unlink()
                with self.assertRaisesRegex(ValueError, "^signed recovery image unavailable$"):
                    signed_identity(signed, root, self.target)

    def test_release_result_requires_observed_images_and_compile_witness(self):
        row = deepcopy(self.row)
        layout = row["signedUpdate"]["cargoLayout"]
        layout.update(physicalParent="target-native-release-deps", physicalShape=["native-triple", "release", "deps"])
        staged = dict(test=Path("windows_update-abcdef0123456789.exe"), testSha256="9" * 64,
                      fixtureSha256="1" * 64, recoverySha256="a" * 64)
        result = windows_signed_result.completed(self.target, self.pins["current"]["core"], staged,
                                                  "7" * 64, layout, windows_signed_result.STAGES)
        row["signedUpdate"] = result
        self.signed_files["testPath"] = result["testPath"]
        files = {**self.signed_files, "signedFixture": "1" * 64}
        bound = (*self.bound[:4], files, self.bound[5])
        validate(row, self.pins, self.target, self.source, self.run, self.attempt, self.revisions, bound)
        for field in result["releaseProof"]:
            broken = deepcopy(row)
            broken["signedUpdate"]["releaseProof"][field] = not result["releaseProof"][field]
            with self.assertRaises(ValueError):
                validate(broken, self.pins, self.target, self.source, self.run, self.attempt, self.revisions, bound)
        broken = deepcopy(row); broken["signedUpdate"].pop("signedFixture")
        with self.assertRaises(ValueError):
            validate(broken, self.pins, self.target, self.source, self.run, self.attempt, self.revisions, bound)

    def test_release_fixture_is_distinct_and_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); directory = root / "signed-fixture"; directory.mkdir()
            test = directory / "windows_update-abcdef0123456789.exe"
            recovery = directory / "update-recovery-worker.exe"
            fixture = directory / "lasso-process-fixture.exe"
            for path, data in ((test, b"test"), (recovery, b"recovery"), (fixture, b"release-fixture")):
                path.write_bytes(data)
            signed = dict(testPath="signed-fixture/" + test.name,
                          testSha256=hashlib.sha256(test.read_bytes()).hexdigest(),
                          recoveryFixture=hashlib.sha256(recovery.read_bytes()).hexdigest(),
                          signedFixture=hashlib.sha256(fixture.read_bytes()).hexdigest())
            with patch("windows_journey_receipt.inputs.native"):
                self.assertEqual(signed_identity(signed, root, self.target), signed)
                fixture.write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    signed_identity(signed, root, self.target)
                signed["testPath"] = "signed-fixture/../" + test.name
                with self.assertRaises(ValueError):
                    signed_identity(signed, root, self.target)

    def test_missing_mixed_and_spoofed_results_refused(self):
        changes = [lambda r: r.pop("keyboardReload"), lambda r: r.update(qualified=0),
                   lambda r: r["producer"].update(revision="0" * 40),
                   lambda r: r["producer"].update(scriptSha256="0" * 64),
                   lambda r: r["producer"].update(tuiTree="0" * 40),
                   lambda r: r["producer"].update(materialization="other"),
                   lambda r: r["host"].update(nativeMachine=0xAA64),
                   lambda r: r["hashes"]["current"].update(core="5" * 64),
                   lambda r: r["keyboardReload"]["runs"][0].update(nativeKeyboard=1),
                   lambda r: r["keyboardReload"]["cli"][1].update(denied=False),
                   lambda r: r["keyboardReload"]["mcp"].pop(),
                   lambda r: r["keyboardReload"]["gatewayRecovery"].update(priorJobEmpty=False),
                   lambda r: r["signedUpdate"].update(testSha256="0" * 64),
                   lambda r: r["signedUpdate"].update(testPath="other"),
                   lambda r: r["signedUpdate"]["cargoLayout"].update(cargoParent="different"),
                   lambda r: r["signedUpdate"]["stages"].pop(),
                   lambda r: r["interruptedUpdate"].update(priorJobEmpty=False),
                   lambda r: r["interruptedUpdate"].update(candidate="0" * 64)]
        for change in changes:
            row = deepcopy(self.row)
            change(row)
            with self.assertRaises((KeyError, ValueError)):
                self.check(row)


if __name__ == "__main__":
    unittest.main()
