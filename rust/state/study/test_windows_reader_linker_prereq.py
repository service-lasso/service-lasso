import stat
import unittest
from types import SimpleNamespace
from windows_reader_linker_prereq import collect

class Prerequisites(unittest.TestCase):
    def test_closed_runner_and_build_observations_without_values(self):
        env={'PATH':'private-path','VCToolsInstallDir':'private-vc', 'WindowsSdkDir':'private-sdk', 'LIB':'secret'}
        calls=[]
        def which(name, path): calls.append((name,path)); return 'private-link'
        value=collect(env, ('PATH',), which=which, stat_path=lambda _: SimpleNamespace(st_mode=stat.S_IFDIR))
        self.assertEqual(calls, [('link.exe','private-path')])
        self.assertEqual(value['prerequisitePathLinkSearch'],'found')
        self.assertEqual(value['runnerVcToolsDirectory'],'directory')
        self.assertEqual(value['runnerWindowsSdkDirectory'],'directory')
        self.assertEqual(value['runnerLibraryEnv'],'set')
        for name in ('buildVcToolsEnv','buildWindowsSdkEnv','buildLibraryEnv'): self.assertEqual(value[name], 'unset')
        self.assertNotIn('private', str(value)); self.assertNotIn('secret', str(value))
    def test_missing_inaccessible_and_passed(self):
        def fail(*_, **__): raise PermissionError('private')
        value=collect({'VCToolsInstallDir':'private'}, ('VCToolsInstallDir',), which=fail, stat_path=fail)
        self.assertEqual(value['prerequisitePathLinkSearch'],'unavailable')
        self.assertEqual(value['runnerVcToolsDirectory'],'unavailable')
        self.assertEqual(value['buildVcToolsEnv'],'set')
        self.assertEqual(value['runnerWindowsSdkDirectory'],'unset')
        self.assertNotIn('private', str(value))

if __name__ == '__main__': unittest.main()
