"""Portable exact-argument and Job-image observation controls."""
import hashlib
import importlib
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import patch


class LinkerCase(unittest.TestCase):
    def test_only_linker_argument_changes_and_exact_process_is_held(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); compiler = root / "rustc.exe"; compiler.write_bytes(b"compiler")
            linker = root / "rust-lld.exe"; linker.write_bytes(b"linker")
            state = {"exited": False, "closed": 0, "launch": None}
            class Item:
                handle = 11
                def exited(self, timeout): return state["exited"]
                def close(self): self.handle = None; state["closed"] += 1
            class Expected:
                def verify(self): pass
            item = Item()
            def observe(job): return [item], dict(state="complete", count="one", basenameClasses=["other"])
            class RawJob:
                handle = 1
                process = types.SimpleNamespace(poll=lambda: 0 if state["exited"] else None)
                def wait_empty(self, handles, timeout): state["handles"] = list(handles)
                def close(self): pass
            def original_job(argv, **kwargs):
                state["launch"] = list(argv)
                return RawJob()
            fake_lifetime = types.SimpleNamespace(OwnedJob=original_job, collect=lambda *args: None)
            def run(host, selected_compiler, case_root, source_revision, run_id, attempt):
                scratch = case_root / "tool-lifetime-fixture"; scratch.mkdir(parents=True)
                source = scratch / "probe.rs"; source.write_bytes(b"fn main() {}\n")
                output = scratch / "probe.exe"
                job = fake_lifetime.OwnedJob([str(selected_compiler), "--target", "native", "-o", str(output), str(source)], env={"SAFE": "1"})
                job.process.poll()
                fake_lifetime.collect(job, set())
                state["exited"] = True
                job.process.poll(); job.wait_empty([], 5); job.close()
                return {"cleanup": "natural-empty"}
            fake_lifetime.run = run
            modules = {"windows_tool_lifetime": fake_lifetime,
                       "windows_owned_members": types.SimpleNamespace(observe=observe, image=lambda handle: str(linker),
                                                                        member=lambda handle, job: True, ImageQueryFailure=type("ImageQueryFailure",(ValueError,),{}))}
            with patch.dict(sys.modules, modules):
                sys.modules.pop("windows_linker_case", None)
                module = importlib.import_module("windows_linker_case")
                diagnostic = {}
                row, status, observed, duration = module.run("lld-link", "win32-x64", compiler, root, "a"*40, "123", "1", linker, Expected(), diagnostic)
                self.assertEqual(diagnostic, {})
                self.assertEqual(status, "verified")
                self.assertIsInstance(duration, int)
                self.assertEqual(state["launch"][-2:], ["-C", "linker-flavor=lld-link"])
                self.assertEqual(observed["sourceSha"], hashlib.sha256(b"fn main() {}\n").hexdigest())
                self.assertEqual(observed["environment"], {"SAFE": "1"})
                self.assertEqual(state["closed"], 1)
                self.assertEqual(state["handles"], [item])
                self.assertIs(fake_lifetime.OwnedJob, original_job)
                state["exited"] = False
                with patch.object(module, "observe", return_value=([], dict(state="complete", count="zero", basenameClasses=[]))):
                    _, missed, _, _ = module.run("lld-link", "win32-x64", compiler, root / "missed", "a"*40, "123", "1", linker, Expected())
                self.assertEqual(missed, "unavailable")
                class Vanished(Item):
                    def __init__(self): self.calls = 0
                    def exited(self, timeout):
                        self.calls += 1
                        return self.calls > 1
                state["exited"] = False
                vanished = Vanished()
                with patch.object(module, "observe", return_value=([vanished], dict(state="partial", count="one", basenameClasses=["unknown"]))), \
                     patch.object(module, "image", side_effect=ValueError("private")):
                    _, missed, _, _ = module.run("lld-link", "win32-x64", compiler, root / "vanished", "a"*40, "123", "1", linker, Expected())
                    self.assertEqual(missed, "unavailable")
                    self.assertIsNone(vanished.handle)
                class VanishedOnRecheck(Item):
                    def __init__(self): self.calls = 0
                    def exited(self, timeout):
                        self.calls += 1
                        return self.calls > 2
                state["exited"] = False
                vanished_recheck = VanishedOnRecheck()
                with patch.object(module, "observe", return_value=([vanished_recheck], dict(state="partial", count="one", basenameClasses=["unknown"]))), \
                     patch.object(module, "image", side_effect=[str(linker), ValueError("private")]):
                    _, missed, _, _ = module.run("lld-link", "win32-x64", compiler, root / "vanished-recheck", "a"*40, "123", "1", linker, Expected())
                    self.assertEqual(missed, "unavailable")
                    self.assertIsNone(vanished_recheck.handle)
                class Live:
                    handle=12
                    def exited(self, timeout): return False
                class Unknown:
                    handle=13
                    def exited(self, timeout): raise OSError("private")
                with patch.object(module, "image", side_effect=ValueError("private")):
                    with self.assertRaises(ValueError): module.live_image(Live())
                    with self.assertRaises(OSError): module.live_image(Unknown())
                class QueryError(ValueError):
                    category='access-denied'
                with patch.object(module, 'ImageQueryFailure', QueryError), \
                     patch.object(module, 'image', side_effect=QueryError('private')):
                    detail={}
                    with self.assertRaises(QueryError): module.live_image(Live(), detail)
                    self.assertEqual(detail, {'imageDetail':('live','access-denied')})
                    detail={}
                    with self.assertRaises(OSError): module.live_image(Unknown(), detail)
                    self.assertEqual(detail, {'imageDetail':('unavailable','access-denied')})
                sys.modules.pop("windows_linker_case", None)


    def test_handle_close_failure_does_not_skip_later_handles(self):
        fake=types.SimpleNamespace(OwnedJob=None,collect=None)
        members=types.SimpleNamespace(observe=None,image=None,member=None,ImageQueryFailure=ValueError)
        with patch.dict(sys.modules,{'windows_tool_lifetime':fake,'windows_owned_members':members}):
            sys.modules.pop('windows_linker_case',None)
            module=importlib.import_module('windows_linker_case')
            closed=[]
            class Handle:
                def __init__(self,name):self.name=name
                def close(self):
                    closed.append(self.name)
                    if self.name=='first':raise ValueError('private')
            with self.assertRaises(ValueError):module.close_all([Handle('first'),Handle('second')])
            self.assertEqual(closed,['first','second'])
            sys.modules.pop('windows_linker_case',None)

    def test_job_hints_require_live_same_job_exact_image_and_exit(self):
        from windows_linker_events import Handoff
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary);compiler=root/'rustc.exe';compiler.write_bytes(b'compiler')
            linker=root/'rust-lld.exe';linker.write_bytes(b'linker')
            state={'exited':False,'watcher_closed':False,'closed':[],'inspect':None,'late':None}
            class Item:
                def __init__(self,handle):self.handle=handle
                def exited(self,timeout):return state['exited']
                def close(self):state['closed'].append(self.handle);self.handle=None
            class Expected:
                def verify(self):pass
            def member(handle,job):return handle!=30
            def image(handle):return str(linker) if handle==40 else str(root/'other.exe')
            def open_process(access,inherit,pid):return {2:None,3:30,4:40,5:50}[pid]
            class Watcher:
                def close(self):
                    state['watcher_closed']=True
                    if state['late'] is not None:
                        inspect,state['late']=state['late'],None
                        state['exited']=False
                        inspect(4)  # A late hint cannot enter the already-closed handoff.
                        state['exited']=True
            def attach(job,inspect):
                state['inspect']=inspect
                state['late']=inspect
                return Watcher()
            class Process:
                def poll(self):
                    if not state['exited'] and state['inspect'] is not None:
                        inspect,state['inspect']=state['inspect'],None
                        for pid in (2,3,5,4):inspect(pid)
                    return 0 if state['exited'] else None
            class Raw:
                process=Process()
                def wait_empty(self,handles,timeout):state['wait_handles']=list(handles)
                def close(self):pass
            def job(argv,**kwargs):
                raw=Raw();kwargs['before_spawn'](raw);return raw
            fake=types.SimpleNamespace(OwnedJob=job,collect=lambda *args:None)
            def run(host,compiler,case_root,revision,run_id,attempt):
                scratch=case_root/'tool-lifetime-fixture';scratch.mkdir(parents=True)
                source=scratch/'probe.rs';source.write_bytes(b'fn main() {}\n')
                output=scratch/'probe.exe'
                owned=fake.OwnedJob([str(compiler),'--target','native','-o',str(output),str(source)],env={'SAFE':'1'})
                owned.process.poll();state['exited']=True;owned.process.poll()
                owned.wait_empty([],5);owned.close()
                return {'cleanup':'natural-empty'}
            fake.run=run
            members=types.SimpleNamespace(observe=lambda job:([],{'basenameClasses':[]}),image=image,member=member,
                                          ImageQueryFailure=type('ImageQueryFailure',(ValueError,),{}),HeldMember=Item)
            processes=types.SimpleNamespace(open_process=open_process,QUERY=1,SYNCHRONIZE=2)
            events=types.SimpleNamespace(attach=attach,Handoff=Handoff)
            modules={'windows_tool_lifetime':fake,'windows_owned_members':members,
                     'windows_process_handles':processes,'windows_linker_events':events}
            with patch.dict(sys.modules,modules):
                sys.modules.pop('windows_linker_case',None)
                module=importlib.import_module('windows_linker_case')
                _,status,_,_=module.run('lld-link','win32-x64',compiler,root,'a'*40,'123','1',linker,Expected())
                self.assertEqual(status,'verified')
                self.assertTrue(state['watcher_closed'])
                self.assertEqual(len(state['wait_handles']),1)
                self.assertCountEqual(state['closed'],[30,50,40,40])
                sys.modules.pop('windows_linker_case',None)

    def test_first_observation_failure_is_closed_without_changing_refusal(self):
        for failing, expected in (("observe","member-observe"),("member","member-check"),
                                  ("image","member-image"),("identity","linker-identity"),
                                  ("close","member-close")):
            with self.subTest(failing=failing), tempfile.TemporaryDirectory() as temporary:
                root=Path(temporary); compiler=root/'rustc.exe'; compiler.write_bytes(b'compiler')
                linker=root/'rust-lld.exe'; linker.write_bytes(b'linker')
                class Item:
                    handle=11
                    def exited(self, timeout): return False
                    def close(self):
                        self.handle=None
                        if failing=='close': raise ValueError('private')
                class Expected:
                    def verify(self):
                        if failing=='identity': raise ValueError('private')
                def observe(job):
                    if failing=='observe': raise ValueError('private')
                    return [Item()], {'basenameClasses':[]}
                def member(handle, job):
                    if failing=='member': raise ValueError('private')
                    return failing!='close'
                def image(handle):
                    if failing=='image': raise ValueError('private')
                    return str(linker)
                fake=types.SimpleNamespace(OwnedJob=lambda *a,**k:None, collect=lambda *a:None)
                def run(*args):
                    try: fake.collect(object(),set())
                    except ValueError: return {'cleanup':'abort-verified','failure':'observation'}
                    raise AssertionError('injected failure accepted')
                fake.run=run
                modules={'windows_tool_lifetime':fake,
                         'windows_owned_members':types.SimpleNamespace(observe=observe,image=image,member=member,ImageQueryFailure=type('ImageQueryFailure',(ValueError,),{}))}
                with patch.dict(sys.modules,modules):
                    sys.modules.pop('windows_linker_case',None)
                    module=importlib.import_module('windows_linker_case')
                    diagnostic={}
                    if failing=='close':
                        # Cleanup refusal is still propagated by the case wrapper.
                        with self.assertRaises(ValueError):
                            module.run('lld-link','win32-x64',compiler,root,'a'*40,'123','1',linker,Expected(),diagnostic)
                    else:
                        row,_,_,_=module.run('lld-link','win32-x64',compiler,root,'a'*40,'123','1',linker,Expected(),diagnostic)
                        self.assertEqual(row['failure'],'observation')
                    self.assertEqual(diagnostic.get('stage'),expected)
                    if failing=='image': self.assertEqual(diagnostic.get('imageDetail'),('live','unavailable'))
                    sys.modules.pop('windows_linker_case',None)

if __name__ == "__main__": unittest.main()
