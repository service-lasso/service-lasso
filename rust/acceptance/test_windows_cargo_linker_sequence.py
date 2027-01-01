"""A generated alternative never follows uncertain prior cleanup."""
import unittest
from pathlib import Path
import tempfile
import windows_cargo_linker_sequence as sequence


class Sequence(unittest.TestCase):
    def test_per_case_roots_are_distinct_and_exclusive(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            target, build = sequence.roots(root, 'default')
            self.assertNotEqual(target, build)
            self.assertNotIn(target, build.parents)
            self.assertNotIn(build, target.parents)
            other_target, other_build = sequence.roots(root, 'triple-linker')
            self.assertEqual(len({target, build, other_target, other_build}), 4)
            with self.assertRaises(ValueError): sequence.roots(root, 'default')

    def test_verified_failure_allows_independent_alternative(self):
        def execute(name):
            return dict(case=name, status='failed' if name == 'default' else 'passed',
                        disposition='abort-verified' if name == 'default' else 'verified-job-empty')
        self.assertEqual(len(sequence.run(execute)), 2)

    def test_unknown_stops_and_abort_never_counts_as_pass(self):
        seen = []
        def unknown(name):
            seen.append(name)
            return dict(case=name, status='failed', disposition='unknown')
        sequence.run(unknown)
        self.assertEqual(seen, ['default'])
        with self.assertRaises(ValueError):
            sequence.run(lambda name: dict(case=name, status='passed', disposition='abort-verified'))


if __name__ == '__main__': unittest.main()
