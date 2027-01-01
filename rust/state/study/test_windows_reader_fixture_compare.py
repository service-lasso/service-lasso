"""Generated comparison preserves type, attributes, links, bytes and security."""
import unittest
from windows_reader_fixture_compare import equal, normalize

class Comparison(unittest.TestCase):
    def rows(self, inode=1, timestamp=3):
        ident=(4,0,inode,16,1,0,0,0,timestamp)
        file=(4,0,inode+1,0,1,0,3,0,timestamp)
        return {'.':('directory',ident,'a'*64,None),'state':('file',file,'b'*64,'c'*64)}
    def test_distinct_identifiers_and_timestamps_are_not_equated(self):
        self.assertTrue(equal(self.rows(),self.rows(inode=20,timestamp=40)))
    def test_content_security_type_links_and_missing_refuse(self):
        original=self.rows()
        directory=list(original['state'][1]);directory[3]=16
        for changed in ({'.':original['.']},
                        {**original,'state':('file',original['state'][1],'d'*64,'c'*64)},
                        {**original,'state':('file',original['state'][1],'b'*64,'d'*64)},
                        {**original,'state':('directory',tuple(directory),'b'*64,None)}):
            self.assertFalse(equal(original,changed))
        bad=list(original['state'][1]);bad[4]=2
        with self.assertRaises(ValueError):normalize({**original,'state':('file',tuple(bad),'b'*64,'c'*64)})
    def test_invalid_snapshot_refuses(self):
        for value in ({}, {'..':self.rows()['.']}, {'.':('file',(1,)*9,'a'*64,'b'*64)}):
            with self.assertRaises(ValueError):normalize(value)

if __name__ == '__main__': unittest.main()
