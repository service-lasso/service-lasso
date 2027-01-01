"""Portable controls: process notifications are hints, never completeness proof."""
import threading
import unittest

from windows_linker_events import Handoff, Hints


class Port:
    def __init__(self, first=None, error=False):
        self.first=first;self.error=error;self.closed=False
    def next_process(self, timeout):
        if self.error: raise ValueError('private')
        if self.first is not None:
            value,self.first=self.first,None
            return value
        threading.Event().wait(.005)
        return None
    def close(self): self.closed=True


class EventHints(unittest.TestCase):
    def test_handoff_closes_before_late_arrivals_and_bounds_handles(self):
        handoff=Handoff()
        for item in range(16): self.assertTrue(handoff.offer(item))
        self.assertFalse(handoff.offer(17))
        self.assertTrue(handoff.overflow)
        self.assertEqual(handoff.close(),list(range(16)))
        self.assertFalse(handoff.offer(18))
        self.assertEqual(handoff.close(),[])

    def test_hint_is_delivered_and_shutdown_is_bounded(self):
        seen=[];done=threading.Event();port=Port(7)
        watcher=Hints(port,lambda pid:(seen.append(pid),done.set()))
        self.assertTrue(done.wait(1))
        watcher.close()
        self.assertTrue(port.closed)
        self.assertEqual(seen,[7])
        watcher.close()

    def test_missing_hint_is_not_a_witness(self):
        port=Port();seen=[];watcher=Hints(port,seen.append)
        watcher.close()
        self.assertTrue(port.closed)
        self.assertEqual(seen,[])

    def test_observer_failure_is_unavailable_and_closes(self):
        port=Port(error=True);watcher=Hints(port,lambda _pid:None)
        watcher.thread.join(1)
        with self.assertRaises(ValueError): watcher.close()
        self.assertTrue(port.closed)
        with self.assertRaises(ValueError): watcher.close()


if __name__ == '__main__': unittest.main()
