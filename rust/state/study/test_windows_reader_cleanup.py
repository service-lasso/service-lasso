"""Portable partial-start cleanup controls; no native outcome is implied."""
import unittest
from unittest.mock import Mock
from windows_reader_cleanup import settle

class Cleanup(unittest.TestCase):
    def test_active_outer_job_is_aborted_with_only_acquired_handles(self):
        job = Mock(); job.active.return_value = 1
        parent = Mock(); settle(job, [parent, None, None])
        job.abort.assert_called_once_with([parent]); job.close.assert_not_called()
        parent.close.assert_called_once()

    def test_empty_outer_job_is_closed(self):
        job = Mock(); job.active.return_value = 0
        parent = Mock(); settle(job, [parent])
        job.close.assert_called_once(); job.abort.assert_not_called()
        parent.close.assert_called_once()

    def test_failed_abort_is_not_success_and_all_handles_are_closed(self):
        job = Mock(); job.active.return_value = 1
        job.abort.side_effect = ValueError('unavailable')
        one, two = Mock(), Mock(); two.close.side_effect = RuntimeError('close unavailable')
        with self.assertRaisesRegex(ValueError, 'unavailable'): settle(job, [one, two])
        one.close.assert_called_once(); two.close.assert_called_once()

    def test_late_final_cleanup_is_not_success(self):
        job = Mock(); job.active.return_value = 0
        held = Mock(); check = Mock(side_effect=ValueError('deadline'))
        with self.assertRaisesRegex(ValueError, 'deadline'):
            settle(job, [held], check)
        job.close.assert_called_once(); held.close.assert_called_once()

if __name__ == '__main__': unittest.main()
