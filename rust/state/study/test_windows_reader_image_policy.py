"""Pure PE/source-digest controls; no reader or native custody is exercised."""
import hashlib
import unittest
from windows_reader_image_policy import MAX_IMAGE, validate

def sample(machine):
    data=bytearray(128);data[0:2]=b'MZ';data[60:64]=(64).to_bytes(4,'little')
    data[64:68]=b'PE\0\0';data[68:70]=machine.to_bytes(2,'little')
    data[86:88]=(2).to_bytes(2,'little');data[88:90]=b'\x0b\x02'
    return bytes(data)

class Admission(unittest.TestCase):
    def test_matching_host_and_digest(self):
        for machine,arch,expected in ((0x8664,'amd64','x64'),(0xaa64,'arm64','arm64')):
            data=sample(machine)
            self.assertEqual(validate(data,hashlib.sha256(data).hexdigest(),arch),expected)

    def test_refuses_digest_foreign_and_malformed(self):
        data=sample(0x8664); digest=hashlib.sha256(data).hexdigest()
        for image,proof,arch in ((data,'0'*64,'amd64'),(data,digest,'arm64'),
                                 (b'bad',digest,'amd64'),(data,digest.upper(),'amd64')):
            with self.assertRaises(ValueError):validate(image,proof,arch)
        with self.assertRaises(ValueError):validate(b'x'*(MAX_IMAGE+1),'0'*64,'amd64')

if __name__ == '__main__': unittest.main()
