"""Hints cannot establish identity without live same-Job exact-file checks."""
from types import SimpleNamespace
import sys
import unittest
from unittest.mock import patch

import windows_cargo_linker_witness as witness


class Phase(unittest.TestCase):
    def exercise(self, fail_shutdown=False):
        closed=[];state={'exited':False}
        class Item:
            def __init__(self,handle):self.handle=handle
            def exited(self,timeout):return state['exited']
            def close(self):closed.append(self.handle);self.handle=None
        class Watcher:
            def close(self):
                if fail_shutdown:raise ValueError('private')
        class Held:
            def verify(self):pass
        def image(handle):return 'expected' if handle==4 else 'other'
        def member(handle,job):return handle!=3
        def open_process(access,inherit,pid):return {2:None,3:3,4:4,5:5}[pid]
        modules={'windows_owned_members':SimpleNamespace(HeldMember=Item,image=image,member=member),
                 'windows_process_handles':SimpleNamespace(open_process=open_process,QUERY=1,SYNCHRONIZE=2)}
        with patch.dict(sys.modules,modules), patch.object(witness,'attach',return_value=Watcher()):
            phase=witness.PhaseWitness(object(),'expected',Held())
            for pid in (2,3,5,4):phase.inspect(pid)
            if fail_shutdown:
                with self.assertRaises(ValueError):phase.settle()
                self.assertCountEqual(closed,[3,5,4])
            else:
                held=phase.settle()
                self.assertEqual(len(held),1)
                phase.inspect(4)  # Late arrival after settlement is closed, never accepted.
                self.assertCountEqual(closed,[3,5,4])
                held[0].close()
                self.assertCountEqual(closed,[3,5,4,4])
                with self.assertRaises(ValueError):phase.settle()

    def test_only_exact_live_same_job_candidate_is_held(self):self.exercise()
    def test_watcher_failure_closes_existing_candidates(self):self.exercise(fail_shutdown=True)

    def test_release_attempts_every_handle(self):
        closed=[]
        class Item:
            def __init__(self,name):self.name=name
            def close(self):
                closed.append(self.name)
                if self.name=='first':raise ValueError('private')
        with self.assertRaises(ValueError):witness.release([Item('first'),Item('second')])
        self.assertEqual(closed,['first','second'])


if __name__=='__main__':unittest.main()
