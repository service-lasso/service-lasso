"""Controlled tests for Windows-only live lease snapshot semantics."""
import tempfile
import os
import unittest
import stat
from types import SimpleNamespace
from pathlib import Path
from unittest.mock import patch

from workspace_snapshot import ACTIVE, CUSTODY, EMPTY, LEASE, WORKFLOW, Snapshotter


class SnapshotTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.lease = self.root / LEASE
        self.lease.parent.mkdir(parents=True)
        self.lease.write_bytes(b'')
        self.other = self.root / 'checkpoint.json'
        self.other.write_bytes(b'checkpoint')
        self.held = True
        self.reads = []
        def probe(path):
            metadata = path.stat()
            identity = (metadata.st_dev, metadata.st_ino)
            if self.held:
                return True, identity, None
            self.reads.append(path)
            return False, identity, __import__('hashlib').sha256(path.read_bytes()).hexdigest()
        self.snapshots = Snapshotter(self.root, windows=True, probe=probe)

    def tearDown(self):
        self.tmp.cleanup()

    def test_held_identity_and_retired_full_digest(self):
        first = self.snapshots.hashes()
        self.assertTrue(first[str(LEASE)][4])
        self.assertEqual(first[str(LEASE)][5], EMPTY)
        self.assertEqual(first, self.snapshots.hashes())
        with self.assertRaisesRegex(RuntimeError, 'native-lease'):
            self.snapshots.verify_retired_lease()
        self.held = False
        self.snapshots.verify_retired_lease()
        self.assertIn(self.lease, self.reads, 'retirement must read every lease byte')
        self.assertEqual(self.snapshots.hashes(expect_held=False)[str(LEASE)][5], EMPTY)
        with self.assertRaisesRegex(RuntimeError, 'native-lease'):
            self.snapshots.hashes()

    def test_nonempty_or_replaced_lease_refuses(self):
        self.snapshots.hashes()
        self.lease.write_bytes(b'private mutation')
        with self.assertRaisesRegex(RuntimeError, 'native-lease'):
            self.snapshots.hashes()
        self.lease.rename(self.lease.with_name('lease.old'))
        self.lease.write_bytes(b'')
        with self.assertRaisesRegex(RuntimeError, 'native-lease'):
            self.snapshots.hashes()

    def test_probe_of_foreign_file_never_authorizes_lease(self):
        self.snapshots.probe = lambda _: (True, (0, 0), None)
        with self.assertRaisesRegex(RuntimeError, 'native-lease'):
            self.snapshots.hashes()

    def test_locked_members_are_bound_and_read_after_retirement(self):
        workflow = self.root / WORKFLOW
        custody = self.root / CUSTODY
        for path, content in [(workflow, b''), (custody, b'active-custody-v1\n')]:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        def probe(path, size=0):
            meta = path.stat()
            identity = (meta.st_dev, meta.st_ino)
            if self.held:
                return True, identity, None
            self.reads.append(path)
            return False, identity, __import__('hashlib').sha256(path.read_bytes()).hexdigest()
        self.snapshots.probe = probe
        first = self.snapshots.hashes()
        self.assertEqual(first[str(CUSTODY)][5], ACTIVE)
        self.assertEqual(first, self.snapshots.hashes())
        before = custody.stat()
        custody.write_bytes(b'modified-marker-xx')
        # Windows filesystems can coalesce rapid writes to the same timestamp.
        # Explicitly advance it so this checks metadata change deterministically.
        os.utime(custody, ns=(before.st_atime_ns, before.st_mtime_ns + 2_000_000_000))
        self.assertNotEqual(first, self.snapshots.hashes())
        custody.write_bytes(b'')
        self.held = False
        self.snapshots.verify_retired_members()
        self.assertIn(custody, self.reads)
        self.assertIn(workflow, self.reads)

    def test_directory_reparse_is_not_skipped(self):
        directory = self.root / 'foreign'
        directory.mkdir()
        original = Path.lstat
        def reparse(path):
            if path == directory:
                return SimpleNamespace(st_mode=stat.S_IFDIR | 0o700, st_file_attributes=0x400)
            return original(path)
        with patch.object(Path, 'lstat', reparse):
            with self.assertRaisesRegex(RuntimeError, 'workspace-member'):
                self.snapshots.hashes()

    def test_other_unreadable_file_is_not_skipped(self):
        original = Path.read_bytes
        def unreadable(path):
            if path == self.other:
                raise PermissionError('private path must not escape')
            return original(path)
        with patch.object(Path, 'read_bytes', unreadable):
            with self.assertRaisesRegex(RuntimeError, 'workspace-member') as result:
                self.snapshots.hashes()
        self.assertNotIn('private', str(result.exception))


if __name__ == '__main__':
    unittest.main()
