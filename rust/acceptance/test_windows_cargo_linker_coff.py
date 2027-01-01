"""Generated COFF object/archive admission never accepts foreign or malformed bytes."""
import unittest
import windows_cargo_linker_coff as coff


def obj(machine):
    return machine.to_bytes(2,'little')+b'\x01\x00'+b'\x00'*16+b'\x00'*40


def archive(member):
    header=b'member.o/       '+b'0           '+b'0     '+b'0     '+b'100644  '+str(len(member)).encode().ljust(10)+b'`\n'
    assert len(header)==60
    return b'!<arch>\n'+header+member+(b'\n' if len(member)%2 else b'')


class Coff(unittest.TestCase):
    def test_native_member_is_bound_to_archive(self):
        for host,machine in coff.MACHINES.items():
            member=obj(machine);result=coff.inspect_archive(archive(member),member,host)
            self.assertTrue(result['nativeMachine']);self.assertTrue(result['objectInArchive'])
            self.assertEqual(len(result['objectSha256']),64)

    def test_foreign_missing_duplicate_and_truncated_refuse(self):
        member=obj(coff.MACHINES['win32-x64']);raw=archive(member)
        for candidate,content,host in ((raw,member,'win32-arm64'),(raw,obj(0x8664)+b'x','win32-x64'),
                                        (raw[:-1],member,'win32-x64'),(raw+raw[8:],member,'win32-x64')):
            with self.assertRaises(ValueError):coff.inspect_archive(candidate,content,host)
        with self.assertRaises(ValueError):coff.inspect_object(b'bad','win32-x64')


if __name__=='__main__':unittest.main()
