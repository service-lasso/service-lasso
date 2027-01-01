import unittest
from receipt import STAGES, project


class AttributionTests(unittest.TestCase):
    def project(self, lines, build=0, test=1):
        return project(('\n'.join(lines) + '\n').encode(), build, test, 'windows-arm64')

    def test_build_and_start(self):
        self.assertEqual(self.project([], build=1)['stage'], 'build')
        self.assertEqual(self.project([])['stage'], 'test-start')

    def test_partial_and_complete(self):
        lines = ['MUTEX_STAGE=' + name for name in STAGES]
        self.assertEqual(self.project(lines[:6])['stage'], 'mutex-create')
        self.assertEqual(self.project(lines + ['MUTEX_2804=observed'], test=0)['outcome'], 'observed')
        self.assertEqual(self.project(lines, test=0)['outcome'], 'unavailable')

    def test_malformed_stages_refuse(self):
        for lines in (['MUTEX_STAGE=workspace'], ['MUTEX_STAGE=fixture'] * 2,
                      ['MUTEX_STAGE=fixture', 'MUTEX_STAGE=workspace'], ['spoof MUTEX_STAGE=fixture']):
            self.assertEqual(self.project(lines)['stage'], 'unavailable')


if __name__ == '__main__': unittest.main()
