"""Pure custody negatives; no PTY or client execution before review."""
import unittest
from unittest.mock import patch
import terminal


class ChildCustodyControls(unittest.TestCase):
    def test_replacement_or_exit_cannot_reuse_binding(self):
        children = lambda pid: {11} if pid == 10 else set()
        same_context = lambda pid: True
        images = {10: 'launcher', 11: 'tui'}
        with patch.object(terminal, 'actual_image', side_effect=images.get), \
                patch.object(terminal.select, 'select', return_value=([], [], [])):
            self.assertTrue(terminal.child_still_bound(10, 11, 11, 42, 'launcher', 'tui', children, same_context))
            self.assertFalse(terminal.child_still_bound(10, 11, 12, 42, 'launcher', 'tui', children, same_context))
            self.assertFalse(terminal.child_still_bound(10, 11, 11, 42, 'launcher', 'different', children, same_context))
            self.assertFalse(terminal.child_still_bound(10, 11, 11, 42, 'launcher', 'tui', lambda pid: set(), same_context))
        with patch.object(terminal.select, 'select', return_value=([42], [], [])):
            self.assertFalse(terminal.child_still_bound(10, 11, 11, 42, 'launcher', 'tui', children, same_context))

    def test_pre_binding_output_is_drained_before_redraw(self):
        selector = [([3], [], []), ([3], [], []), ([], [], [])]
        with patch.object(terminal.select, 'select', side_effect=selector), \
                patch.object(terminal.os, 'read', side_effect=[b'old demo', b'old frame']) as reader, \
                patch.object(terminal.signal, 'pidfd_send_signal') as redraw, \
                patch.object(terminal.time, 'monotonic', return_value=0):
            terminal.drain_and_redraw(3, 42, 10)
            self.assertEqual(reader.call_count, 2)
            redraw.assert_called_once_with(42, terminal.signal.SIGWINCH)

    def test_drain_fails_closed_on_excess_old_output(self):
        with patch.object(terminal.select, 'select', return_value=([3], [], [])), \
                patch.object(terminal.os, 'read', return_value=b'x' * 65536), \
                patch.object(terminal.time, 'monotonic', return_value=0), \
                patch.object(terminal.signal, 'pidfd_send_signal') as redraw:
            with self.assertRaises(ValueError): terminal.drain_and_redraw(3, 42, 10)
            redraw.assert_not_called()


if __name__ == '__main__':
    unittest.main()
