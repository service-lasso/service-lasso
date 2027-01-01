"""Layout details bind only to the corresponding discovery failure."""
from copy import deepcopy
import unittest

import windows_cargo_linker_artifact_diagnostic as artifact
import windows_cargo_linker_layout_receipt as receipt
from test_windows_cargo_linker_receipt import sample


class LayoutReceipt(unittest.TestCase):
    def test_closed_projection_and_refusals(self):
        parent = sample()
        parent['cases'] = [dict(case='default', status='failed', disposition='unknown')]
        parent['details'] = {'default': dict(stage='artifacts', phaseStage='handle-close',
                                            checkWitness='not-applicable', buildWitness='not-applicable')}
        detail = artifact.make(parent, 'default', 'archive-archive-discovery')
        phase = dict(rows='one', package='matched', links='matched', layout='build-full',
                     lib='zero', archive='one', objectO='one', objectObj='zero')
        projection = dict(check=phase, build=deepcopy(phase), sameDirectory='yes')
        row = receipt.make(parent, detail, projection)
        self.assertEqual(row['scope'], 'generated-out-dir-observation')
        self.assertEqual(row['observationTime'], 'after-build')
        changed = deepcopy(detail); changed['stage'] = 'executable-read'
        with self.assertRaises(ValueError): receipt.make(parent, changed, projection)
        changed = deepcopy(projection); changed['build']['layout'] = 'private-path'
        with self.assertRaises(ValueError): receipt.make(parent, detail, changed)
        changed = deepcopy(projection); changed['check']['extra'] = 'private'
        with self.assertRaises(ValueError): receipt.make(parent, detail, changed)
        changed = deepcopy(projection); changed['check']['rows'] = 'zero'
        with self.assertRaises(ValueError): receipt.make(parent, detail, changed)
        changed = deepcopy(projection); changed['sameDirectory'] = 'unavailable'
        with self.assertRaises(ValueError): receipt.make(parent, detail, changed)


if __name__ == '__main__': unittest.main()
