"""Pure SI-15 receipt controls; unrun pending exact review."""
import errno
import json
import unittest
from unittest.mock import patch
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


if __name__=='__main__': unittest.main()
