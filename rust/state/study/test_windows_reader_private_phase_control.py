import unittest
from unittest.mock import patch
import windows_reader_private_phase_control as control

class PrivatePhaseControl(unittest.TestCase):
    def test_delegates_only_private_exact_shape_and_restores(self):
        original=(control.runner.seed,control.runner.shape);calls=[];backend=object()
        def fake(*_args,**_kwargs):
            control.runner.seed('/generated');control.runner.shape('/generated','candidate')
            return {'fixed':'result'}
        with patch.object(control.runner,'run',side_effect=fake),patch.object(control.private,'create',side_effect=lambda *a:calls.append(a)):
            self.assertEqual(control.run((),backend),{'fixed':'result'})
        self.assertEqual(calls,[('/generated','candidate',backend)])
        self.assertEqual((control.runner.seed,control.runner.shape),original)
    def test_failure_restores_original_functions(self):
        original=(control.runner.seed,control.runner.shape)
        with patch.object(control.runner,'run',side_effect=ValueError('private')):
            with self.assertRaises(ValueError):control.run((),object())
        self.assertEqual((control.runner.seed,control.runner.shape),original)

if __name__=='__main__':unittest.main()
