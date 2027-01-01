"""Pure wait accounting controls; unrun pending exact review."""
import unittest
from unittest.mock import Mock
import containment


class ReapControls(unittest.TestCase):
    def test_only_echild_completes(self):
        waiter = Mock(side_effect=[(12, 0), (0, 0), (13, 0), ChildProcessError()])
        clock = Mock(side_effect=[0, 1])
        pause = Mock()
        containment.reap_to_empty(10, waiter=waiter, clock=clock, pause=pause)
        self.assertEqual(waiter.call_count, 4)
        pause.assert_called_once()

    def test_unreaped_child_times_out(self):
        waiter = Mock(return_value=(0, 0))
        with self.assertRaises(TimeoutError):
            containment.reap_to_empty(1, waiter=waiter, clock=Mock(side_effect=[0, 1]), pause=Mock())

    def test_unexpected_wait_failure_is_not_empty(self):
        with self.assertRaises(OSError):
            containment.reap_to_empty(1, waiter=Mock(side_effect=OSError('unavailable')),
                                      clock=Mock(return_value=0), pause=Mock())

class ReceiptControls(unittest.TestCase):
    def test_near_limit_is_drained_before_exit(self):
        selector = Mock(side_effect=[([3], [], []), ([3, 4], [], []), ([3], [], [])])
        reader = Mock(side_effect=[b'a' * 4096, b'b' * (containment.MAX_RECEIPT - 4096), b''])
        result = containment.collect_receipt(3, 4, 10, selector=selector, reader=reader,
                                             clock=Mock(return_value=0))
        self.assertEqual(len(result), containment.MAX_RECEIPT)
        self.assertEqual(reader.call_count, 3)

    def test_over_limit_refuses(self):
        selector = Mock(return_value=([3], [], []))
        reader = Mock(return_value=b'a' * (containment.MAX_RECEIPT + 1))
        with self.assertRaises(ValueError):
            containment.collect_receipt(3, 4, 10, selector=selector, reader=reader,
                                        clock=Mock(return_value=0))


if __name__ == '__main__':
    unittest.main()
