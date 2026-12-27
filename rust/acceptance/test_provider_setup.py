import copy
import json
import unittest
from pathlib import Path
import provider_setup as proof
import suite_receipts as suites


def assess(row, code=1):
    return suites.assess(row['suite'], json.dumps(row).encode(), code, b'')


class ProviderSetup(unittest.TestCase):
    def setUp(self):
        gaps = json.loads(Path(__file__).with_name('provider-inventory.json').read_bytes())['requiredRemainingIssues']
        self.base = dict(suite='providers', ok=False, focused=False, requiredRemainingIssues=gaps,
                         cases=sorted(suites.REQUIRED['providers']), runtimes=['@node', '@java', '@python'])
        self.ops = dict(suite='operations', focused=False, ok=True, remaining=[],
                        passed=sorted(suites.REQUIRED['operations'] | {'setup-status-replay','sdk-redaction'}))
        self.inputs = dict(linux_all=True, reader='f'*40, participants={k:'b'*64 for k in proof.PARTICIPANTS})
        self.results = dict(providers=assess(self.base), operations=assess(self.ops, 0))
        for name in [proof.DECLARED, proof.CANCEL]:
            self.results['policy-'+name] = dict(ok=True, evidence=dict(suite='lifecycle', test=name))
        self.results['selected-actions-pinned'] = dict(ok=True, evidence=dict(revision='f'*40, sha256='c'*64))
        self.results['localcert-generation'] = dict(ok=True, evidence=dict(qualified=False,
            generatedStores=2, filesPerStore=5, repeatEffects=0))
        pins = dict(self.inputs['participants'], archive='08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46',
                    mkcert='6d31c65b03972c6dc4a14ab429f2928300518b26503f58723e532d1b0a3bbb52')
        self.results['localcert-sdk'] = dict(ok=True, evidence=dict(qualified=False, suite='localcert-sdk',
            pins=pins, generatedStores=1, files=5, postrestartReplay=True, stableSetupOperation=True,
            certificateReads=2, trustInstall=False))

    def test_scope(self):
        before = copy.deepcopy(self.results)
        self.assertEqual(proof.reconcile(self.results, **self.inputs),
            dict(qualified=False, host='linux-x64', covered=['2261'], remaining=['2266','2267','2268']))
        self.assertEqual(before, self.results)
        self.assertIs(self.results['providers']['ok'], False)
        for k in before:
            for replacement in [None, dict(ok=False), dict(before[k], ok=1)]:
                with self.subTest(k=k), self.assertRaises(ValueError):
                    proof.reconcile(dict(before, **{k:replacement}), **self.inputs)

    def test_strict_inputs(self):
        for change in [dict(linux_all=False), dict(linux_all=1), dict(reader='e'*40),
                       dict(participants={}), dict(participants=dict(self.inputs['participants'], **{'@java':'a'*64}))]:
            with self.assertRaises(ValueError):
                proof.reconcile(self.results, **dict(self.inputs, **change))
        for k in self.results['localcert-sdk']['evidence']:
            results = copy.deepcopy(self.results)
            del results['localcert-sdk']['evidence'][k]
            with self.assertRaises(ValueError):
                proof.reconcile(results, **self.inputs)

    def test_incomplete_or_substituted_baselines(self):
        for change in [dict(focused=True), dict(ok=True), dict(focused=0), dict(extra=True),
                       dict(cases=self.base['cases']*2), dict(runtimes=['@java']*3),
                       dict(requiredRemainingIssues=dict.fromkeys(proof.GAPS, 'changed'))]:
            self.assertNotIn('inventoryVerified', assess(dict(self.base, **change)))
        for code in [0, 2, -9]:
            self.assertNotIn('inventoryVerified', assess(self.base, code))
        for name in self.ops['passed']:
            passed = ['unrelated' if case == name else case for case in self.ops['passed']]
            self.assertNotIn('setupReplayVerified', assess(dict(self.ops, passed=passed), 0))
