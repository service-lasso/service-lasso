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
            self.refuse("startup-return", self.rows["startup-return"])
