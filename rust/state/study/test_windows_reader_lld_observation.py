import io
import time
import unittest
from unittest.mock import patch
import windows_reader_cargo_flags as old_flags
import windows_reader_lld_flags as flags
import windows_reader_lld_observation as observation
from windows_reader_stderr_capture import Capture


class LldObservation(unittest.TestCase):
    def test_only_existing_complete_capture_can_observe(self):
        original = old_flags.observe
        def fake(_case, *args):
            capture = Capture([io.BytesIO(b'error: unknown codegen option: x\n')], 262144)
            capture.start()
            (data,) = capture.finish(time.monotonic() + 5, time.monotonic)
            prior = old_flags.observe(data)
            value = observation.base.unavailable('lld-link')
            value.update(waitResult='nonzero', cleanup='observed', stderrFlags=prior)
            return value
        with patch.object(observation.base, 'run', side_effect=fake), patch.object(observation.base, 'valid', return_value=True):
            result = observation.run()
            self.assertTrue(result['lldText']['unknown-codegen-option'])
            self.assertTrue(observation.valid(result))
            result['cleanup'] = 'unverified'
            self.assertFalse(observation.valid(result))
        self.assertIs(old_flags.observe, original)

    def test_unavailable_capture_and_exception_restore(self):
        original = old_flags.observe
        with patch.object(observation.base, 'run', return_value=observation.base.unavailable('lld-link')):
            result = observation.run()
        self.assertEqual(result['lldText'], flags.unavailable())
        self.assertIs(old_flags.observe, original)
        with patch.object(observation.base, 'run', side_effect=OSError('private')):
            with self.assertRaises(OSError):
                observation.run()
        self.assertIs(old_flags.observe, original)

    def test_capture_overflow_refuses_including_boundary(self):
        for size, accepted in ((262144, True), (262145, False)):
            data = b'x' * (size - 1) + b'\n'
            capture = Capture([io.BytesIO(data)], 262144)
            capture.start()
            if accepted:
                (complete,) = capture.finish(time.monotonic() + 5, time.monotonic)
                self.assertNotEqual(flags.observe(complete), flags.unavailable())
            else:
                with self.assertRaises(ValueError):
                    capture.finish(time.monotonic() + 5, time.monotonic)


if __name__ == '__main__':
    unittest.main()
