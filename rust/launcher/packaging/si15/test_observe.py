"""Pure SI-15 receipt controls; unrun pending exact review."""
import errno
import json
import os
import stat
import sys
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch
from types import SimpleNamespace
import observe


class ClosedControls(unittest.TestCase):
    def test_primary_and_cleanup_stay_distinct(self):
        rows=[{'stage':'primary','outcome':'failed','category':'owner-tree'},
              {'stage':'cleanup','outcome':'failed','category':'exit-unverified'}]
        raw=b''.join((json.dumps(row)+'\n').encode() for row in rows)
        self.assertEqual(observe.validate_events(raw),rows)

    def test_raw_or_unknown_categories_are_refused(self):
        row={'stage':'primary','outcome':'failed','category':'private-path'}
        with self.assertRaises(ValueError): observe.validate_events((json.dumps(row)+'\n').encode())
        row={'stage':'foreign','outcome':'passed','category':'none'}
        with self.assertRaises(ValueError): observe.validate_events((json.dumps(row)+'\n').encode())
        with self.assertRaises(ValueError): observe.validate_events(b'x'*(observe.MAX+1))

    def test_error_category_never_emits_raw_text(self):
        self.assertEqual(observe.category(OSError(errno.EACCES,'private path')), 'EACCES')
        self.assertEqual(observe.category(ValueError('owner_tree')), 'owner-tree')
        self.assertEqual(observe.category(ValueError('private path')), 'other')

    def test_post_primary_timeout_and_missing_cleanup_are_partial(self):
        primary={'stage':'primary','outcome':'passed','category':'none'}
        cleanup={'stage':'cleanup','outcome':'passed','category':'none'}
        reap={'stage':'reap','outcome':'passed','category':'none'}
        for status in ('timeout','failed','invalid','unavailable'):
            result=observe.summarize([primary,cleanup,reap],status,'linux-x64')
            self.assertEqual(result['outcome'],'partial')
            self.assertEqual(result['containment'],status)
        for rows in ([primary], [primary,cleanup], [primary,reap]):
            result=observe.summarize(rows,'completed','linux-x64')
            self.assertEqual(result['outcome'],'partial')
            self.assertEqual(result['cleanup'],'unverified')
        self.assertEqual(observe.summarize([primary,cleanup,reap],'completed','linux-x64')['outcome'],'observed')

    def test_cleanup_failure_remains_separate_from_primary(self):
        rows=[{'stage':'primary','outcome':'failed','category':'owner-tree'},
              {'stage':'cleanup','outcome':'failed','category':'exit-unverified'}]
        result=observe.summarize(rows,'completed','linux-x64')
        self.assertEqual((result['outcome'],result['cleanup']),('partial','failed'))
        self.assertEqual(result['events'],rows)

    def test_closed_loader_and_libc_observations(self):
        self.assertEqual(observe.initialization_label(b"private: version `GLIBC_2.39' not found"),
                         'glibc_version_missing')
        self.assertEqual(observe.category(ValueError('glibc_version_missing')), 'glibc-version-missing')
        self.assertEqual(observe.initialization_label(b"version `GLIBC_2.40' not found"), 'initialization')
        with patch.object(observe.os,'confstr',return_value='glibc 2.35'):
            self.assertEqual(observe.controller_libc(),'2.35')
        with patch.object(observe.os,'confstr',return_value='private path'):
            self.assertEqual(observe.controller_libc(),'unavailable')
        row={'stage':'controller-libc','outcome':'passed','category':'none','version':'2.35'}
        self.assertEqual(observe.validate_events((json.dumps(row)+'\n').encode()),[row])
        row['version']='private path'
        with self.assertRaises(ValueError): observe.validate_events((json.dumps(row)+'\n').encode())

    def test_incomplete_tree_is_not_reported_as_observed_change(self):
        error=ValueError('owner_tree_changed')
        self.assertEqual(observe.cleanup_category(error,False),'tree-observation-incomplete')
        self.assertEqual(observe.cleanup_category(error,True),'tree-changed')

    def test_nonreaping_owner_exit_categories(self):
        cases=[(None,'running'),
               (SimpleNamespace(si_code=observe.os.CLD_EXITED,si_status=0),'exit-zero'),
               (SimpleNamespace(si_code=observe.os.CLD_EXITED,si_status=2),'exit-nonzero'),
               (SimpleNamespace(si_code=observe.os.CLD_KILLED,si_status=9),'signaled')]
        for result, expected in cases:
            with patch.object(observe.os,'waitid',return_value=result) as wait:
                self.assertEqual(observe.owner_exit_status(42),expected)
                wait.assert_called_once_with(observe.os.P_PIDFD,42,
                    observe.os.WEXITED|observe.os.WNOHANG|observe.os.WNOWAIT)
        with patch.object(observe.os,'waitid',side_effect=OSError('private')):
            self.assertEqual(observe.owner_exit_status(42),'unavailable')

    def test_readiness_and_owner_stderr_are_closed(self):
        for label, expected in [('readiness timeout','readiness-timeout'),
                                ('readiness frame','readiness-frame'),
                                ('local listener','origin-invalid')]:
            self.assertEqual(observe.category(ValueError(label)),expected)
        self.assertEqual(observe.owner_stderr_status(b"private version `GLIBC_2.39' not found"),'glibc-version-missing')
        self.assertEqual(observe.owner_stderr_status(b'error while loading shared libraries: private'),'loader-refused')
        self.assertEqual(observe.owner_stderr_status(b'Service Lasso could not launch the verified client.'),'launcher-refused')
        weak=b"weak version `GLIBC_2.39' not found"
        strong=b"version `GLIBC_2.39' not found"
        self.assertEqual(observe.initialization_label(weak),'initialization')
        self.assertEqual(observe.owner_stderr_status(weak),'glibc-weak-warning')
        self.assertEqual(observe.owner_stderr_status(weak+b'\n'+strong),'glibc-version-missing')
        self.assertEqual(observe.owner_stderr_status(weak+b'\nerror while loading shared libraries: private'),'loader-refused')
        self.assertEqual(observe.owner_stderr_status(b'private path'),'unavailable')
        self.assertEqual(observe.owner_stderr_status(b'x'*4097),'unavailable')
        row={'stage':'owner-exit','outcome':'passed','category':'none','status':'exit-nonzero'}
        self.assertEqual(observe.validate_events((json.dumps(row)+'\n').encode()),[row])
        row['status']='private path'
        with self.assertRaises(ValueError): observe.validate_events((json.dumps(row)+'\n').encode())

    def test_ancestor_predicates_and_missing_metadata_are_closed(self):
        path=Path('/fixture/home')
        safe=SimpleNamespace(st_mode=stat.S_IFDIR | 0o700,st_uid=123)
        cases=[(safe,'admitted'),
               (SimpleNamespace(st_mode=stat.S_IFLNK | 0o777,st_uid=123),'symlink'),
               (SimpleNamespace(st_mode=stat.S_IFDIR | 0o722,st_uid=123),'write-permission'),
               (SimpleNamespace(st_mode=stat.S_IFDIR | 0o700,st_uid=65534),'owner-mismatch')]
        for metadata,expected in cases:
            with patch.object(observe.os,'geteuid',return_value=123), \
                 patch.object(Path,'lstat',return_value=metadata):
                self.assertEqual(observe.ancestor_status(path),expected)
        with patch.object(Path,'lstat',side_effect=OSError('private')):
            self.assertEqual(observe.ancestor_status(path),'unavailable')
        row={'stage':'owner-ancestor','outcome':'passed','category':'none','status':'owner-mismatch'}
        self.assertEqual(observe.validate_events((json.dumps(row)+'\n').encode()),[row])
        row['status']='private path'
        with self.assertRaises(ValueError): observe.validate_events((json.dumps(row)+'\n').encode())

    def test_actual_callback_installs_custody_hook_and_reports_readiness_failure(self):
        # Exercise the real nested callback without launching a process or namespace.
        class Custody:
            def __init__(self): self.handles = {'owner': 42}
            def hold(self, pid, role, image): return 'held'
        class Runtime:
            def __init__(self, *args):
                self.custody = Custody()
                self.complete_tree = False
                self.process = object()
            def start(self):
                self.custody.hold(1, 'owner', 'fixture')
                fake_owner.ready()
            def close(self): raise ValueError('owner_tree_changed')
        def fail_ready(): raise ValueError('readiness timeout')
        fake_owner = SimpleNamespace(subprocess=observe.subprocess, ready=fail_ready,
            request=lambda: None, worker=lambda: None, lifecycle=lambda: None,
            Custody=Custody, OwnedRuntime=Runtime)
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Path(tmp) / 'fixture'
            fixture.write_bytes(b'fixture')
            with patch.dict(os.environ, {'RUNNER_TEMP': tmp}), \
                 patch.dict(sys.modules, {'owner': fake_owner}), \
                 patch.object(observe, 'verify_tree'), \
                 patch.object(observe.artifacts, 'pins', return_value={'targets': {'linux-x64': {'core': {'images': {}}}}}), \
                 patch.object(observe.setup, 'prepare', return_value=Path(tmp)), \
                 patch.object(observe.subprocess, 'run', return_value=SimpleNamespace(returncode=0)), \
                 patch.object(observe.subprocess, 'Popen'), \
                 patch.object(observe.context.BoundContext, 'matches'), \
                 patch.object(observe.containment, 'run_init', side_effect=lambda callback, timeout: callback(None)), \
                 patch.object(observe, 'owner_exit_status', return_value='running'):
                result = observe.observe(Path(tmp), fixture, b'', {}, 'linux-x64')
        events = result['events']
        self.assertIn({'stage':'custody-owner','outcome':'passed','category':'none'}, events)
        self.assertIn({'stage':'owner-ready','outcome':'failed','category':'readiness-timeout'}, events)
        self.assertIn({'stage':'owner-exit','outcome':'passed','category':'none','status':'unavailable'}, events)
        self.assertIn({'stage':'cleanup','outcome':'failed','category':'tree-observation-incomplete'}, events)
        self.assertEqual(result['outcome'], 'partial')

    def test_callback_observes_owner_exit_after_custody_failure(self):
        for held in (True, False):
            class Custody:
                def __init__(self): self.handles = {}
                def hold(self, pid, role, image): raise FileNotFoundError(errno.ENOENT, 'private')
            class Runtime:
                def __init__(self, *args):
                    self.custody, self.process, self.complete_tree = Custody(), None, False
                def start(self):
                    self.process = fake_owner.subprocess.Popen(stderr=observe.subprocess.DEVNULL)
                    self.custody.hold(self.process.pid, 'owner', 'fixture')
                def close(self): raise ValueError('owner_tree_changed')
            fake_owner = SimpleNamespace(subprocess=observe.subprocess, ready=lambda: None,
                request=lambda: None, worker=lambda: None, lifecycle=lambda: None,
                Custody=Custody, OwnedRuntime=Runtime)
            capture=SimpleNamespace(writer=99, start=lambda: None, close=lambda: None,
                                    status=lambda: 'glibc-weak-warning')
            with tempfile.TemporaryDirectory() as tmp:
                fixture=Path(tmp)/'fixture'; fixture.write_bytes(b'fixture')
                fd=os.open('/dev/null',os.O_RDONLY) if held else None
                with patch.dict(os.environ, {'RUNNER_TEMP':tmp}), \
                     patch.dict(sys.modules, {'owner':fake_owner}), \
                     patch.object(observe, 'verify_tree'), \
                     patch.object(observe.artifacts, 'pins', return_value={'targets':{'linux-x64':{'core':{'images':{}}}}}), \
                     patch.object(observe.setup, 'prepare', return_value=Path(tmp)), \
                     patch.object(observe.subprocess, 'run', return_value=SimpleNamespace(returncode=0)), \
                     patch.object(observe.subprocess, 'Popen', return_value=SimpleNamespace(pid=9999)), \
                     patch.object(observe.context.BoundContext, 'matches'), \
                     patch.object(observe, 'OwnerCapture', return_value=capture), \
                     patch.object(observe.os, 'pidfd_open', side_effect=(lambda pid:fd) if held else OSError('private')), \
                     patch.object(observe, 'owner_exit_status', return_value='exit-nonzero'), \
                     patch.object(observe.containment, 'run_init', side_effect=lambda callback, timeout:callback(None)):
                    result=observe.observe(Path(tmp),fixture,b'',{},'linux-x64')
            events=result['events']
            self.assertIn({'stage':'custody-owner','outcome':'failed','category':'ENOENT'},events)
            self.assertIn({'stage':'owner-exit','outcome':'passed','category':'none',
                           'status':'exit-nonzero' if held else 'unavailable'},events)
            self.assertIn({'stage':'owner-stderr','outcome':'passed','category':'none',
                           'status':'glibc-weak-warning'},events)
            self.assertEqual(result['outcome'],'partial')

    def test_bounded_capture_continues_draining_after_overflow(self):
        chunks=iter([b'a'*4096,b'b'*4096,b'c',b''])
        calls=[]
        def read(size):
            calls.append(size)
            return next(chunks)
        data,overflow=observe.drain_bounded(read)
        self.assertTrue(overflow)
        self.assertEqual(data,b'a'*4096)
        self.assertEqual(len(calls),4)
        chunks=iter([b'ab',b'cd',b''])
        data,overflow=observe.drain_bounded(lambda size:next(chunks))
        self.assertEqual((data,overflow),(b'abcd',False))


if __name__=='__main__': unittest.main()
