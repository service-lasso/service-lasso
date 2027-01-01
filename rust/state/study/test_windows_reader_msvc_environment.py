import unittest
import windows_reader_msvc_environment as env

class Environment(unittest.TestCase):
    def row(self, **updates):
        values={key:'generated' for key in env.REQUIRED}
        values.update(VSCMD_ARG_HOST_ARCH='arm64', VSCMD_ARG_TGT_ARCH='arm64')
        values.update(updates)
        return ''.join(f'{key}={value}\r\n' for key,value in values.items()).encode('utf-16-le')
    def test_required_projection_and_host(self):
        row=self.row(EXTRA='private-value')
        value=env.parse(row)
        self.assertEqual(set(value), set(env.REQUIRED))
        self.assertNotIn('EXTRA', value)
        for host in ('x64', '', 'amd64'):
            with self.assertRaises(ValueError): env.parse(self.row(VSCMD_ARG_HOST_ARCH=host))
    def test_malformed_duplicate_and_override_refuse(self):
        for row in (b'\xff', self.row()[:-2], self.row() + 'path=other\r\n'.encode('utf-16-le'),
                    self.row(CL='private'), b'x' * (env.LIMIT + 2)):
            with self.assertRaises(ValueError): env.parse(row)
    def test_initializer_command_rejects_metacharacters_and_foreign_roots(self):
        path=r'C:\VS\Common7\Tools\VsDevCmd.bat'
        args=env.initializer_arguments(path, r'C:\VS')
        self.assertEqual(args[:3], ['/d', '/u', '/c'])
        self.assertIn('-arch=arm64 -host_arch=arm64', args[3])
        for bad in (r'C:\VS\Tools\bad.bat', r'C:\VS\Tools&evil\VsDevCmd.bat',
                    r'C:\Other\VsDevCmd.bat'):
            with self.assertRaises(ValueError): env.initializer_arguments(bad, r'C:\VS')

    def test_selected_library_roots_and_foreign_refusal(self):
        data={key:'unused' for key in env.REQUIRED}
        data.update(PATH=r'C:\VS\bin;C:\Windows\System32', INCLUDE=r'C:\SDK\Include',
                    LIB=r'C:\VS\lib\arm64;C:\SDK\lib\10.0.1.0\um\arm64;C:\SDK\lib\10.0.1.0\ucrt\arm64',
                    LIBPATH=r'C:\VS\lib', VCTOOLSINSTALLDIR=r'C:\VS', WINDOWSSDKDIR=r'C:\SDK',
                    WINDOWSSDKVERSION='10.0.1.0\\', VSCMD_ARG_HOST_ARCH='arm64', VSCMD_ARG_TGT_ARCH='arm64')
        selected, required=env.select(data, [r'C:\VS',r'C:\SDK',r'C:\Windows'])
        self.assertEqual(len(required), 3); self.assertEqual(len(selected['LIB']), 3)
        for name, value in (('PATH',r'C:\Foreign'), ('LIB',r'C:\VS\lib\arm64'), ('WINDOWSSDKVERSION','../bad'), ('VSCMD_ARG_HOST_ARCH','x64')):
            mutated=dict(data); mutated[name]=value
            with self.assertRaises(ValueError): env.select(mutated, [r'C:\VS',r'C:\SDK',r'C:\Windows'])

    def test_windows_path_lists_refuse_ambiguous_entries(self):
        self.assertEqual(env.paths(r'C:\\Tools;C:\\SDK'), [r'c:\tools',r'c:\sdk'])
        for row in ('', r'C:\\Tools;', r'C:\\Tools;C:\\Tools', r'C:\\Tools\\..\\Other',
                    r'\\\\server\\share', r'C:\\%PATH%', r'C:\\Tools:stream', r'C:\\VS&bad', r'C:\\VS.\\dir', r'C:\\aux.txt', r'C:\\COM1\\dir', r'C:\\COM¹\\dir', r'C:\\Tools \\dir', r'relative'):
            with self.assertRaises(ValueError): env.paths(row)

if __name__ == '__main__': unittest.main()
