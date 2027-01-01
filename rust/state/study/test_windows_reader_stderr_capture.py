"""The generated trial drains output without retaining unbounded bytes."""
import io
import threading
import time
import unittest
from unittest.mock import patch

from windows_reader_stderr_capture import Capture


class CaptureTests(unittest.TestCase):
    def test_exact_limit_and_empty_stream(self):
        capture = Capture((io.BytesIO(b'abcd'), io.BytesIO(b'')), 4)
        capture.start()
        self.assertEqual(capture.finish(time.monotonic() + 2, time.monotonic), (b'abcd', b''))

    def test_overflow_is_drained_but_refused(self):
        capture = Capture((io.BytesIO(b'a' * 200000),), 4)
        capture.start()
        with self.assertRaises(ValueError): capture.finish(time.monotonic() + 2, time.monotonic)
        self.assertEqual(len(capture.rows[0]['data']), 4)
        self.assertFalse(capture.threads[0].is_alive())

    def test_read_failure_is_refused(self):
        class Broken(io.BytesIO):
            def read(self, size=-1): raise OSError('private')
        capture = Capture((Broken(),), 4)
        capture.start()
        with self.assertRaises(ValueError): capture.finish(time.monotonic() + 2, time.monotonic)

    def test_second_start_failure_keeps_first_joinable(self):
        streams = (io.BytesIO(b'a'), io.BytesIO(b'b'))
        capture = Capture(streams, 4)
        real_start = threading.Thread.start
        calls = []
        def start(thread):
            calls.append(thread)
            if len(calls) == 2: raise RuntimeError('private')
            return real_start(thread)
        with patch.object(threading.Thread, 'start', start):
            with self.assertRaises(RuntimeError): capture.start()
        with self.assertRaises(ValueError): capture.finish(time.monotonic() + 2, time.monotonic)
        self.assertFalse(capture.threads[0].is_alive())
        self.assertTrue(all(stream.closed for stream in streams))

    def test_hung_pipe_is_unavailable(self):
        event = threading.Event()
        class Hung(io.BytesIO):
            def read(self, size=-1):
                event.wait()
                return b''
        capture = Capture((Hung(),), 4)
        capture.start()
        try:
            with self.assertRaises(TimeoutError): capture.finish(time.monotonic() + .02, time.monotonic)
        finally:
            event.set()
            capture.threads[0].join(2)
        self.assertFalse(capture.threads[0].is_alive())


if __name__ == '__main__': unittest.main()
