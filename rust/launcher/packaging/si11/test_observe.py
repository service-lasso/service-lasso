"""Pure SI-11 controls; unrun until exact implementation review."""
import errno
import json
import unittest
import observe


class ClosedControls(unittest.TestCase):
    def test_errno_is_allowlisted(self):
        self.assertEqual(observe.category(OSError(errno.EACCES, 'private text')), 'EACCES')
        self.assertEqual(observe.category(OSError(9999, 'private text')), 'other')
        self.assertEqual(observe.category(ValueError('private text')), 'other')

    def test_rejects_private_or_malformed_events(self):
        good = {'stage':'setgroups','outcome':'failed','category':'EACCES'}
        self.assertEqual(observe.parse_events((json.dumps(good)+'\n').encode()), [good])
        for altered in [dict(good, path='/private'), dict(good, stage='foreign'),
                        dict(good, category='private'), dict(good, outcome='passed')]:
            with self.assertRaises(ValueError):
                observe.parse_events((json.dumps(altered)+'\n').encode())
        with self.assertRaises(ValueError): observe.parse_events(b'x' * (observe.MAX+1))


if __name__ == '__main__':
    unittest.main()
