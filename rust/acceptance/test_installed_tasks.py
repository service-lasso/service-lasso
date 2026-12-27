"""Generated observations and one real child. No live service workspace."""
import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

from installed_recovery import children


class TaskSnapshots(unittest.TestCase):
    leader = Path("/proc/42/task/42")
    peer = Path("/proc/42/task/43")

    def test_vanished_thread_discards_earlier_child(self):
        both = [self.leader, self.peer]
        with patch.object(Path, "iterdir", side_effect=[both, [self.leader], [self.leader]]), \
             patch.object(Path, "read_text", side_effect=["70 ", FileNotFoundError(), "71 "]):
            self.assertEqual(children(42), {71})

    def test_added_thread_requires_fresh_read_of_all_tasks(self):
        both = [self.leader, self.peer]
        with patch.object(Path, "iterdir", side_effect=[[self.leader], both, both, both]), \
             patch.object(Path, "read_text", side_effect=["70 ", "71 ", "72 73 "]):
            self.assertEqual(children(42), {71, 72, 73})

    def test_repeated_loss_has_a_hard_limit(self):
        with patch.object(Path, "iterdir", return_value=[self.leader]), \
             patch.object(Path, "read_text", side_effect=FileNotFoundError()) as read:
            with self.assertRaisesRegex(ValueError, "unstable task"):
                children(42)
            self.assertEqual(read.call_count, 5)

    def test_persistent_membership_churn_never_returns_partial_set(self):
        samples = [[self.leader], [self.leader, self.peer]] * 5
        with patch.object(Path, "iterdir", side_effect=samples), \
             patch.object(Path, "read_text", return_value="71 "):
            with self.assertRaisesRegex(ValueError, "unstable task"):
                children(42)

    def test_missing_owner_never_looks_childless(self):
        with patch.object(Path, "iterdir", side_effect=FileNotFoundError()):
            with self.assertRaises(FileNotFoundError):
                children(42)
        with patch.object(Path, "iterdir", return_value=[self.peer]):
            with self.assertRaisesRegex(ValueError, "leader"):
                children(42)

    def test_denied_and_malformed_reads_are_not_retried(self):
        for value, error in [(PermissionError(), PermissionError), ("0", ValueError),
                             ("-9", ValueError), ("x", ValueError), ("1_2", ValueError)]:
            with self.subTest(value=value), patch.object(Path, "iterdir", return_value=[self.leader]), \
                 patch.object(Path, "read_text", side_effect=[value]) as read:
                with self.assertRaises(error):
                    children(42)
                self.assertEqual(read.call_count, 1)

    @unittest.skipUnless(sys.platform == "linux", "Linux procfs")
    def test_live_child_and_empty_child_list(self):
        with subprocess.Popen([sys.executable, "-c", "import sys; sys.stdin.read()"],
                              stdin=subprocess.PIPE) as child:
            try:
                self.assertIn(child.pid, children(os.getpid()))
                self.assertEqual(children(child.pid), set())
            finally:
                child.communicate(timeout=5)
