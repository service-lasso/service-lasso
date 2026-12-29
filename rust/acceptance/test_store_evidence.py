import copy
import unittest
from unittest.mock import patch

import store_evidence as stores


class StoreReceipts(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(stores.sys, "platform", "linux"))
        self.enterContext(patch.object(stores.platform, "machine", return_value="x86_64"))
        self.rows = copy.deepcopy(stores.EXPECTED)
        self.rows["echo-database"].update(imported={"imported": 4, "digest": "a"*64},
                                          returned={"restored": 7, "digest": "b"*64})

        self.rows["echo-terminal"].update(originalSha256="a"*64, returnedSha256="b"*64,
                                          catalogSha256="1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078")

    def refuse(self, name, data, code=0):
        with self.assertRaises((ValueError, KeyError)):
            stores.assess(name, data, code)

    def test_each_field_required_and_no_raw_projection(self):
        for name, row in self.rows.items():
            self.assertEqual(stores.assess(name, row, 0),
                             dict(ok=True, exitCode=0, previousReader=True, generatedOnly=True))
            self.refuse(name, row, 1)
            self.refuse(name, dict(row, private="canary"))
            for key in row:
                short = row.copy()
                short.pop(key)
                self.refuse(name, short)
                self.refuse(name, dict(row, **{key: None}))
            for other in set(self.rows) - {name}:
                self.refuse(other, row)

    def test_type_confusion_and_changed_obligations(self):
        name = "openobserve-store"
        for changes in [dict(imported=True), dict(ok=1), dict(returned=2.0),
                        dict(qualified=True), dict(refusals=7), dict(previousOwnerReadback=False)]:
            self.refuse(name, dict(self.rows[name], **changes))
        name = "echo-database"
        row = self.rows[name]
        self.refuse(name, dict(row, returned={"restored": 7, "digest": "a"*64}))
        self.refuse(name, dict(row, imported={"imported": 4, "digest": "not evidence"}))
        self.refuse(name, dict(row, declarations=dict(stores.DECLARATIONS, new=["DATA_PATH"])))

    def test_other_hosts_cannot_borrow_linux_proof(self):
        for target in ["win32", "darwin"]:
            with patch.object(stores.sys, "platform", target):
                for name, data in self.rows.items():
                    self.refuse(name, data)
        with patch.object(stores.platform, "machine", return_value="aarch64"):
            self.refuse("startup-handover", self.rows["startup-handover"])

    def test_wire_receipts_are_strict_and_bounded(self):
        import json
        for name, data in self.rows.items():
            raw = json.dumps(data).encode()
            self.assertTrue(stores.validate(name, raw, 0)["ok"])
            for bad in (b"", b"\xff", raw[:-1], raw + raw, raw + b" " * 1048576,
                        b'{"ok":true,' + raw[1:], b'{"private":NaN,' + raw[1:]):
                self.assertEqual(stores.validate(name, bad, 0),
                                 dict(ok=False, exitCode=0, error="invalidStoreReceipt"))
            self.assertFalse(stores.validate(name, raw, 1)["ok"])

    def test_terminal_hashes_and_recovery_cannot_be_substituted(self):
        name = "echo-terminal"
        row = self.rows[name]
        for changes in (dict(originalSha256=row["returnedSha256"]),
                        dict(catalogSha256="c" * 64), dict(catalogSha256="x" * 64), dict(refusals=4),
                        dict(interruptedImportRecovered=False),
                        dict(controllerDeathRefused=False)):
            self.refuse(name, dict(row, **changes))

    def test_silent_process_exit_is_not_a_receipt(self):
        import pathlib
        import sys
        result = stores.suite_receipts.collect_receipt(
            [sys.executable, "-c", "pass"], pathlib.Path.cwd(),
            lambda raw, code: stores.validate("startup-handover", raw, code))
        self.assertEqual(result, dict(ok=False, exitCode=0, error="invalidStoreReceipt"))

    def test_crypto_fallback_validates_with_venv_interpreter(self):
        import run as controller
        with patch.object(controller.importlib.util, "find_spec", return_value=None), \
             patch.object(controller.tempfile, "TemporaryDirectory") as temp, \
             patch.object(controller, "command") as command, \
             patch.object(controller.store_evidence, "execute", return_value={"ok": True}) as execute:
            temp.return_value.__enter__.return_value = "/tmp/receipt-venv"
            result = controller.crypto_trial("rust/adoption/migration/localcert.py", "localcert-store")
            self.assertEqual(result, {"ok": True})
            self.assertEqual(str(execute.call_args.args[3]), "/tmp/receipt-venv/bin/python")
            self.assertEqual(command.call_count, 2)

    def test_driver_identity_and_interpreter(self):
        import pathlib
        import sys
        directory = pathlib.Path("bin")
        root = pathlib.Path("source")
        for name, script in [("echo-database", "echo.py"), ("echo-terminal", "echo_terminal.py"),
                             ("startup-handover", "startup.mjs"), ("localcert-store", "localcert.py"),
                             ("openobserve-store", "openobserve.py")]:
            with patch("suite_receipts.collect_receipt") as collect:
                stores.execute(name, directory, root)
                interpreter = ["node"] if script.endswith("mjs") else [sys.executable, "-B"]
                self.assertEqual(collect.call_args.args[:2],
                                 ([*interpreter, "rust/adoption/migration/" + script, directory], root))
        with self.assertRaises(KeyError):
            stores.execute("unknown", directory, root)


if __name__ == "__main__":
    unittest.main()
