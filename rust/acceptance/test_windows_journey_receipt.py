"""Synthetic receipt validator controls, not native qualification."""
from copy import deepcopy
import unittest

from windows_journey_receipt import validate


class Receipt(unittest.TestCase):
    def setUp(self):
        self.target, self.source, self.run, self.attempt = "win32-x64", "a" * 40, "123", "1"
        self.revisions = dict(core="b" * 40, cli="c" * 40, tui="d" * 40,
                              **{"before-core": "e" * 40, "before-cli": "f" * 40})
        self.pins = dict(current=dict(core=dict(sha256="1" * 64, revision="b" * 40), cli=dict(sha256="2" * 64, binarySha256="3" * 64),
                                      tui=dict(sha256="4" * 64)),
                         prior=dict(core=dict(sha256="5" * 64), cli=dict(sha256="6" * 64)))
        self.hashes = {k: {role: pin["sha256"] for role, pin in pair.items()} for k, pair in self.pins.items()}
        self.signed_files = dict(testPath="fixture/windows_update-test.exe", testSha256="9" * 64, recoveryFixture="a" * 64)
        self.bound = (self.hashes, "7" * 64, "8" * 64, self.signed_files)
        runs = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                     terminalRestored=True, columns=c, rows=r) for c, r in ((80, 24), (120, 36))]
        cli = [dict(launcher="8" * 64, cli="3" * 64, denied=value) for value in (False, True)]
        self.row = dict(qualified=False, scope="windows-development-package-preflight",
                        host=dict(target=self.target, processMachine=0, nativeMachine=0x8664,
                                  rustHost="x86_64-pc-windows-msvc"), sources=self.revisions,
                        testSourceRevision=self.source, runId=self.run, runAttempt=self.attempt,
                        hashes=self.hashes, coldInstalls=2, keyboardReload=dict(qualified=False,
                        scope="win32-x64-installed-keyboard-reload", runs=runs, coreArchive="1" * 64,
                        tuiArchive="4" * 64, fixture="7" * 64, cli=cli,
                        rest=["read", "denied"], mcp=["read", "denied"], recovery=dict(oldWorkerExited=True,
                        replacement=True, serviceContinuity=True, retainedTerminal=True, postRecoveryKeyboard=True),
                        gatewayRecovery=dict(oldGatewayExited=True, priorJobEmpty=True, reopened=True,
                                             retainedData=True, noReplay=True)),
                        signedUpdate=dict(qualified=False, scope="win32-x64-packaged-gateway-signed-update",
                        source="b" * 40, coreArchive="1" * 64, **self.signed_files, fixture="7" * 64,
                        stages=["ready", "available", "activated", "available", "rolled_back", "available",
                                "activated", "recovered", "recovered", "rolled_back"],
                        remaining=["signed-channel-operator-continuity", "interrupted-upgrade", "worker-handle-custody"]),
                        remaining=["remaining-cli-rest-mcp-tui-cases", "signed-channel-and-interrupted-upgrade-rollback",
                                   "four-host-single-candidate"])

    def check(self, row):
        validate(row, self.pins, self.target, self.source, self.run, self.attempt, self.revisions, self.bound)

    def test_closed_result(self):
        self.check(self.row)

    def test_missing_mixed_and_spoofed_results_refused(self):
        changes = [lambda r: r.pop("keyboardReload"), lambda r: r.update(qualified=0),
                   lambda r: r["host"].update(nativeMachine=0xAA64),
                   lambda r: r["hashes"]["current"].update(core="5" * 64),
                   lambda r: r["keyboardReload"]["runs"][0].update(nativeKeyboard=1),
                   lambda r: r["keyboardReload"]["cli"][1].update(denied=False),
                   lambda r: r["keyboardReload"]["mcp"].pop()]
        for change in changes:
            row = deepcopy(self.row)
            change(row)
            with self.assertRaises((KeyError, ValueError)):
                self.check(row)


if __name__ == "__main__":
    unittest.main()
