import json
import unittest

import embedding_evidence as evidence


class Consumers(unittest.TestCase):
    def setUp(self):
        self.source = dict(ok=True, exports=evidence.EXPORTS, launches=3,
                           revokedAfterRestart=2, trial="this-run")
        self.size = dict(packedBytes=100, unpackedBytes=200, catalogEntries=2)
        self.package = dict(ok=True, installed=True, versionMatched=True,
                            payload=self.size, result=self.source)

    def check(self, value, name="packed-embedding", code=0):
        raw = value if isinstance(value, bytes) else json.dumps(value).encode()
        return evidence.assess(raw, code, name, "this-run")

    def test_only_complete_profile(self):
        self.assertTrue(self.check(self.package)["installed"])
        self.assertTrue(self.check(self.source, "embedded")["ok"])
        self.assertFalse(self.check(self.source)["ok"])
        self.assertFalse(self.check(self.package, "embedded")["ok"])
        for key in self.package:
            partial = self.package.copy()
            del partial[key]
            self.assertFalse(self.check(partial)["ok"])
        for delta in (dict(exports=evidence.EXPORTS[:-1]), dict(launches=3.0),
                      dict(revokedAfterRestart=1), dict(trial="previous"), dict(ok=1),
                      dict(exports=evidence.EXPORTS[1:] + evidence.EXPORTS[1:2])):
            bad = dict(self.source, **delta)
            self.assertFalse(self.check(bad, "embedded")["ok"])
            self.assertFalse(self.check(dict(self.package, result=bad))["ok"])

    def test_package_limits_and_installation(self):
        for delta in (dict(installed=False), dict(versionMatched=False), dict(ok=1)):
            self.assertFalse(self.check(dict(self.package, **delta))["ok"])
        for delta in (dict(packedBytes=0), dict(packedBytes=20 * 1024 ** 2 + 1),
                      dict(unpackedBytes=80 * 1024 ** 2 + 1), dict(catalogEntries=3),
                      dict(packedBytes=True), dict(catalogEntries=2.0)):
            self.assertFalse(self.check(dict(self.package, payload=dict(self.size, **delta)))["ok"])

    def test_failed_or_ambiguous_output_never_disclosed(self):
        raw = json.dumps(self.package).encode()
        for value in (b'{"ok":true,' + raw[1:], b'{"private":"hidden",' + raw[1:],
                      raw + raw, b'\xff', raw + b' ' * evidence.LIMIT):
            self.assertEqual(self.check(value), {"ok": False, "error": "invalidEmbeddingReceipt"})
        self.assertFalse(self.check(raw, code=1)["ok"])


if __name__ == "__main__":
    unittest.main()
