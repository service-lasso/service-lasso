from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_image_ctor_detail as control


def module_fixture(failure):
    def make(name, result=None):
        def fn(*_args, **_kwargs):
            if failure == name: raise ValueError('private')
            return result
        return fn
    module = SimpleNamespace()
    module.HeldChain = make('chain', object())
    module.kernel = SimpleNamespace(CreateFileW=make('nativeOpen', 1))
    module._native_named_identity = make('namedIdentity', (1, 2))
    module._same_python_identity = make('namedMatch', True)
    module.validate = make('validation', True)
    class Image:
        _identity = make('identity', (1, 2))
        def __init__(self, path, digest, machine):
            module.HeldChain(path)
            module.kernel.CreateFileW(str(path))
            self._identity()
            module._native_named_identity(path)
            module._same_python_identity(path, path)
            module.validate(b'x', digest, machine)
        def verify(self): pass
        def close(self): pass
    module.HeldImage = Image
    return module

class ConstructorDetail(unittest.TestCase):
    def test_delegates_all_and_restores_on_each_failure(self):
        record = dict(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy')
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'fixture.exe'; path.write_bytes(b'generated')
            for failure in (None, *control.NAMES):
                module = module_fixture(failure)
                original = (module.HeldChain, module.kernel.CreateFileW, module.HeldImage._identity,
                            module._native_named_identity, module._same_python_identity, module.validate)
                with self.subTest(failure=failure), patch.object(control.detail.base.bound, 'valid', return_value=True):
                    result = control.run(record, path, module.HeldImage, module, 'arm64')
                self.assertTrue(control.valid(result), result)
                self.assertEqual(result['outcome'], 'built' if failure is None else 'unavailable')
                if failure: self.assertEqual(result['constructor'][failure], 'raised')
                else: self.assertTrue(all(value == 'returned' for value in result['constructor'].values()))
                self.assertEqual(original, (module.HeldChain, module.kernel.CreateFileW, module.HeldImage._identity,
                                            module._native_named_identity, module._same_python_identity, module.validate))

    def test_invalid_receipt_does_not_enter_constructor(self):
        module = module_fixture(None)
        with patch.object(control.detail.base.bound, 'valid', return_value=False):
            result = control.run({}, '/no/image', module.HeldImage, module, 'arm64')
        self.assertEqual(result, control.unavailable())
        bad = control.unavailable(); bad['constructor']['chain'] = 'returned'
        self.assertFalse(control.valid(bad))

if __name__ == '__main__': unittest.main()
