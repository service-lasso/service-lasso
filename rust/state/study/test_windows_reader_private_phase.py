from pathlib import Path
import tempfile
import unittest
import prior_reader
import windows_reader_private_phase as phase
from test_windows_reader_private_seed import Backend

class PrivatePhase(unittest.TestCase):
    def test_all_nine_original_shapes_match_exact_names_and_bytes(self):
        for name in prior_reader.PHASES:
            with self.subTest(phase=name),tempfile.TemporaryDirectory() as temp:
                root=Path(temp);state=root/'.service-lasso/native-state';state.mkdir(parents=True)
                prior_reader.seed(root);prior_reader.shape(root,name)
                actual={item.name:item.read_bytes() for item in state.iterdir()}
                self.assertEqual(phase.files(name),actual)
        with self.assertRaises(ValueError):phase.files('foreign')

    def test_creation_uses_only_exact_phase_content_and_fails_closed(self):
        for name in prior_reader.PHASES:
            with self.subTest(phase=name),tempfile.TemporaryDirectory() as temp:
                backend=Backend();backend.expected=phase.files(name)
                phase.create(Path(temp),name,backend)
                self.assertEqual([item[7:] for item in backend.events if item.startswith('create-')],list(backend.expected))
                self.assertEqual(backend.events[-1],'parent-close')
        for mode in ('descriptor-change','file-change','security-change','parent-change','existing','close-failure'):
            with self.subTest(mode=mode),tempfile.TemporaryDirectory() as temp:
                backend=Backend(mode);backend.expected=phase.files('restaged')
                with self.assertRaises(ValueError if mode!='existing' else FileExistsError):phase.create(Path(temp),'restaged',backend)
                self.assertEqual(backend.events[-1],'parent-close')

if __name__=='__main__':unittest.main()
