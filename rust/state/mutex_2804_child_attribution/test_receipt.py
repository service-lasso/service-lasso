import unittest
from receipt import EVENTS, project, parent


class ChildReceiptTests(unittest.TestCase):
    def test_complete_and_duplicates(self):
        raw = ''.join('MUTEX_STAGE=' + name + '\n' for name in parent.STAGES).encode()
        raw += ''.join('MUTEX_CHILD=' + name + '\n' for name in EVENTS).encode()
        raw += b'MUTEX_2804=observed\n'
        self.assertEqual(project(raw, 0, 0, 'windows-arm64')['outcome'], 'observed')
        self.assertEqual(project(raw + b'MUTEX_CHILD=parent-exit\n', 0, 0, 'windows-arm64')['outcome'], 'unavailable')

    def test_partial_and_malformed(self):
        prefix = b'MUTEX_STAGE=fixture\nMUTEX_STAGE=snapshot-controls\nMUTEX_STAGE=workspace\nMUTEX_STAGE=root-identity\nMUTEX_STAGE=snapshot-before\nMUTEX_STAGE=mutex-create\nMUTEX_STAGE=independent-child\n'
        for count in range(len(EVENTS) + 1):
            raw = prefix + ''.join('MUTEX_CHILD=' + name + '\n' for name in EVENTS[:count]).encode()
            row = project(raw, 0, 1, 'windows-arm64')
            self.assertEqual(row['childStage'], EVENTS[count-1] if count else 'unavailable')
            self.assertEqual(row['outcome'], 'unavailable')
        self.assertEqual(project(prefix + b'MUTEX_CHILD=parent-spawn\n', 0, 1, 'windows-arm64')['childStage'], 'unavailable')
        self.assertEqual(project(prefix + b'spoof MUTEX_CHILD=parent-duplicate\n', 0, 1, 'windows-arm64')['childStage'], 'unavailable')


if __name__ == '__main__': unittest.main()
