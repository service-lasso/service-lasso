import unittest
import windows_reader_rust_record as record

class Record(unittest.TestCase):
    def test_exact_closed_record(self):
        raw=(b'rustc 1.90.0\nrelease: 1.90.0\ncommit-hash: '+b'a'*40+b'\nhost: aarch64-pc-windows-msvc\nprivate data\n')
        value=record.project(raw,'b'*64)
        self.assertEqual(value['release'],'1.90.0');self.assertEqual(value['commit'],'a'*40)
        self.assertNotIn('private',str(value))
        for bad in (raw+b'host: aarch64-pc-windows-msvc\n',raw.replace(b'aarch64',b'x86_64'),raw+b'\xff',b'x'*8193):
            with self.assertRaises(ValueError):record.project(bad,'b'*64)
        with self.assertRaises(ValueError):record.project(raw,'bad')

if __name__=='__main__':unittest.main()
