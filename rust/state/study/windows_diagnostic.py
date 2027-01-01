"""Emit only closed generated-control outcomes and numeric OS errors."""
import io, json, os, sys, unittest
import test_windows_snapshot

NAMES = ('test_hardlink_and_preopened_writer_refuse',
         'test_held_root_denies_rename_and_allows_child_mutation',
         'test_preopened_security_writer_refuses',
         'test_same_size_replacement_after_enumeration_refuses',
         'test_reparse_point_refuses')
CLASSES = {'AssertionError','RuntimeError','ValueError','OSError','FileNotFoundError','PermissionError'}
STAGES = {
    'fixture root': 'root', 'fixture handle unavailable': 'handle',
    'fixture handle identity': 'handle-identity', 'fixture handle type': 'handle-type',
    'fixture named identity': 'named-identity', 'fixture security unavailable': 'security',
    'fixture security size': 'security-size', 'fixture security release': 'security-release',
    'fixture file size': 'file-size', 'fixture file read': 'file-read',
    'fixture file changed': 'file-changed', 'fixture directory changed': 'directory-changed',
    'fixture directory identity changed': 'directory-identity',
    'fixture directory security changed': 'directory-security',
    'fixture namespace changed': 'namespace-changed', 'fixture member changed': 'member-changed',
    'fixture chain type': 'chain-type', 'fixture chain unavailable': 'chain-open',
    'fixture chain identity': 'chain-identity', 'fixture chain changed': 'chain-changed',
    'fixture chain close': 'chain-close', 'fixture handle close': 'handle-close',
}


class Closed(unittest.TestResult):
    def __init__(self):
        super().__init__(); self.rows = {}
    def record(self, test, status, err=None):
        name = test._testMethodName
        if name not in NAMES or name in self.rows: raise RuntimeError('unexpected control')
        row = {'status':status}
        if err:
            exc = err[1]; nameclass = type(exc).__name__
            row['class'] = nameclass if nameclass in CLASSES else 'other'
            code = getattr(exc, 'winerror', None)
            row['winerror'] = code if type(code) is int and 0 <= code <= 65535 else None
            try:
                message = str(exc)
                row['stage'] = STAGES.get(message, 'replacement-not-reached' if message == 'False is not true : replacement-hook-not-reached' else 'rename-allowed' if message == 'rename-was-allowed' else 'unavailable')
            except Exception:
                row['stage'] = 'unavailable'

        self.rows[name] = row
    def addSuccess(self,test): super().addSuccess(test); self.record(test,'pass')
    def addError(self,test,err): super().addError(test,err); self.record(test,'error',err)
    def addFailure(self,test,err): super().addFailure(test,err); self.record(test,'fail',err)
    def addSkip(self,test,reason): super().addSkip(test,reason); self.record(test,'skipped')

def main():
    result = Closed()
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(test_windows_snapshot.WindowsSnapshot)
    suite.run(result)
    rows = {name:result.rows.get(name,{'status':'unavailable'}) for name in NAMES}
    ok = os.name == 'nt' and result.testsRun == len(NAMES) and all(row['status']=='pass' for row in rows.values())
    print(json.dumps({'schema':'service-lasso.rl5-custody-errors.v1','complete':ok,'controls':rows,'readerExecuted':False,'productAuthority':False},sort_keys=True))
    return 0 if ok else 1

if __name__ == '__main__': sys.exit(main())
