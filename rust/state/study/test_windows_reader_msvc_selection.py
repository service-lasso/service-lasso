import unittest
import windows_reader_msvc_environment as env
import windows_reader_msvc_selection as selection

class Selection(unittest.TestCase):
    def sample(self):
        vs=r'C:\Program Files\Microsoft Visual Studio\2022\Enterprise'
        vc=vs+r'\VC\Tools\MSVC\14.44.35207'
        sdk=r'C:\Program Files (x86)\Windows Kits\10'
        rust=r'C:\Rust\bin'
        data={key:'unused' for key in env.REQUIRED}
        data.update(PATH=vc+r'\bin\Hostarm64\arm64;'+rust,
                    INCLUDE=sdk+r'\Include',
                    LIB=vc+r'\lib\arm64;'+sdk+r'\lib\10.0.1.0\um\arm64;'+sdk+r'\lib\10.0.1.0\ucrt\arm64',
                    LIBPATH=vc+r'\lib', VCTOOLSINSTALLDIR=vc, WINDOWSSDKDIR=sdk,
                    WINDOWSSDKVERSION='10.0.1.0\\', VSCMD_ARG_HOST_ARCH='arm64', VSCMD_ARG_TGT_ARCH='arm64')
        return vs,rust,data
    def test_only_fixed_selected_roots(self):
        vs,rust,data=self.sample(); result=selection.select(data,vs,rust)
        self.assertTrue(result['compiler'].endswith(r'\bin\hostarm64\arm64\cl.exe'))
        self.assertTrue(result['linker'].endswith(r'\bin\hostarm64\arm64\link.exe'))
        self.assertEqual(len(result['requiredLibraries']),3)
        for key,value in (('WINDOWSSDKDIR',r'C:\ForeignSDK'),('VCTOOLSINSTALLDIR',r'C:\ForeignVC'),
                          ('PATH',r'C:\Foreign'),('VSCMD_ARG_TGT_ARCH','x64')):
            changed=dict(data);changed[key]=value
            with self.assertRaises(ValueError): selection.select(changed,vs,rust)

if __name__ == '__main__': unittest.main()
