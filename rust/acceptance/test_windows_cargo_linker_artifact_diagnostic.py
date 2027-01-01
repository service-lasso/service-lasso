"""Artifact detail must bind to the exact failed, unknown case."""
from copy import deepcopy
import unittest

import windows_cargo_linker_artifact_diagnostic as diagnostic
from test_windows_cargo_linker_receipt import sample


class ArtifactDiagnostic(unittest.TestCase):
    def parent(self):
        row = sample()
        row['cases'] = [dict(case='default', status='failed', disposition='unknown')]
        row['details'] = {'default': dict(stage='artifacts', phaseStage='handle-close',
                                         checkWitness='not-applicable', buildWitness='not-applicable')}
        return row

    def test_each_closed_stage_and_exact_parent(self):
        row = self.parent()
        for stage in diagnostic.STAGES:
            result = diagnostic.make(row, 'default', stage)
            self.assertEqual(result['stage'], stage)
            self.assertEqual(result['testSourceRevision'], row['testSourceRevision'])
        with self.assertRaises(ValueError): diagnostic.make(row, 'default', 'private-path')
        for category in ('zero', 'multiple', 'unavailable'):
            self.assertEqual(diagnostic.make(row, 'default', 'archive-archive-discovery', category)['archiveGlob'], category)
        with self.assertRaises(ValueError): diagnostic.make(row, 'default', 'archive-archive-discovery', 'private')
        with self.assertRaises(ValueError): diagnostic.make(row, 'default', 'executable-read', 'zero')
        with self.assertRaises(ValueError): diagnostic.make(row, 'triple-linker', 'executable-read')
        for key, value in (('status', 'passed'), ('disposition', 'abort-verified')):
            changed = deepcopy(row); changed['cases'][0][key] = value
            with self.assertRaises(ValueError): diagnostic.make(changed, 'default', 'executable-read')
        changed = deepcopy(row); changed['details']['default']['stage'] = 'check'
        with self.assertRaises(ValueError): diagnostic.make(changed, 'default', 'executable-read')


if __name__ == '__main__': unittest.main()
