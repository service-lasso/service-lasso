import unittest
from unittest.mock import patch
import windows_reader_msvc_bound as bound

class Bound(unittest.TestCase):
    def sample(self):
        selected={'directories':{'PATH':['path'], 'LIB':['lib']},
                  'requiredLibraries':['vc','um','ucrt'],'compiler':'cl','linker':'link'}
        calls=[]
        class Item:
            def __init__(self,name): self.name=name; self.digest='a'*64
            def verify(self): calls.append(('verify',self.name))
            def close(self): calls.append(('close',self.name))
            def _bytes(self,_): return b'!<arch>\n'
        def directories(paths): calls.append(('dirs',tuple(paths))); return Item('dirs')
        def image(path,host): calls.append(('image',path,host)); return Item(path)
        def data(path): calls.append(('data',path)); return Item(path)
        return selected,calls,directories,image,data
    def test_bound_inputs_rechecked_and_closed(self):
        selected,calls,dirs,image,data=self.sample()
        with patch.object(bound.construct,'construct',return_value={'fixed':'value'}), patch.object(bound.selection,'select',return_value=selected):
            value=bound.BoundEnvironment('rust',discover=lambda:'vs',directories=dirs,image=image,data=data)
            value.close()
        self.assertEqual(len([x for x in calls if x[0]=='image']),3)
        self.assertEqual(len([x for x in calls if x[0]=='data']),3)
        self.assertEqual(len([x for x in calls if x[0]=='close']),8)
    def test_changed_selected_environment_refuses_and_closes(self):
        selected,calls,dirs,image,data=self.sample()
        with patch.object(bound.construct,'construct',side_effect=[{'fixed':'first'},{'fixed':'changed'}]), patch.object(bound.selection,'select',return_value=selected):
            with self.assertRaises(ValueError):
                bound.BoundEnvironment('rust',discover=lambda:'vs',directories=dirs,image=image,data=data)
        self.assertEqual(len([x for x in calls if x[0]=='close']),8)

    def test_ambiguous_or_bad_archive_refuses_and_closes(self):
        selected,calls,dirs,image,data=self.sample()
        class Bad:
            def _bytes(self,_): return b'private'
            def close(self): calls.append(('bad-close',))
        with patch.object(bound.construct,'construct',return_value={'fixed':'value'}), patch.object(bound.selection,'select',return_value=selected):
            with self.assertRaises(ValueError):
                bound.BoundEnvironment('rust',discover=lambda:'vs',directories=dirs,image=image,data=lambda _:Bad())
        self.assertIn(('bad-close',),calls)
        self.assertEqual(len([x for x in calls if x[0]=='close']),5)

if __name__ == '__main__': unittest.main()
