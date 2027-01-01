"""Closed comparison receipts reject invented success and unrelated fields."""
from copy import deepcopy
import unittest

import windows_cargo_linker_receipt as receipt


def sample():
    base = dict(stage='complete', phaseStage='handle-close', checkWitness='not-applicable', buildWitness='not-applicable',
                objectSha256='a' * 64, archiveSha256='b' * 64, executableSha256='c' * 64,
                hostScripts=7, hostProcMacros=1)
    alt = dict(base, checkWitness='observed', buildWitness='observed')
    return dict(qualified=False, host='win32-arm64', testSourceRevision='d' * 40, runId='123', runAttempt='1',
                compilerSha256='a' * 64, cargoSha256='b' * 64, sourceLinkerSha256='c' * 64,
                copiedLinkerSha256='c' * 64, coreLockSha256='d' * 64, fixtureSha256='e' * 64,
                coreLockSourceRevision='0dc12d258cce7fe02c514d4ec40ecda36c07176c',
                coreLockBlob='69dcee253caa45b68343aa882d8a6add03bc5e92',
                distinctLinkerIdentity=True, cases=[dict(case='default', status='passed', disposition='verified-job-empty'),
                                                   dict(case='triple-linker', status='passed', disposition='verified-job-empty')],
                details={'default': base, 'triple-linker': alt}, witnessScope='phase-only',
                abiQualified=False, installedQualified=False)


class Receipt(unittest.TestCase):
    def test_complete_and_bounded_failure(self):
        row = sample(); receipt.validate(row)
        row['cases'] = [dict(case='default', status='failed', disposition='unknown')]
        row['details'] = {'default': dict(stage='check', phaseStage='job-empty', checkWitness='unavailable', buildWitness='unavailable')}
        receipt.validate(row)

    def test_refuses_missing_witness_unknown_prior_and_invented_success(self):
        for mutate in (
            lambda x: x['details']['triple-linker'].update(checkWitness='unavailable'),
            lambda x: x['cases'][0].update(disposition='unknown'),
            lambda x: x['cases'][1].update(disposition='abort-verified'),
            lambda x: x.update(installedQualified=True),
            lambda x: x.update(unexpected='private'),
            lambda x: x['details']['default'].update(hostScripts=True),
            lambda x: x.update(copiedLinkerSha256='f' * 64),
        ):
            row = deepcopy(sample()); mutate(row)
            with self.assertRaises(ValueError): receipt.validate(row)


if __name__ == '__main__': unittest.main()
