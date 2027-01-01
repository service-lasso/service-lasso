"""Cargo phase evidence rejects ambiguous, stale and malformed private logs."""
import json
import unittest

import windows_cargo_linker_messages as messages


def artifact(name,version,kind,fresh,executable=None):
    return {'reason':'compiler-artifact','package_id':'generated#'+name+'@'+version,
            'target':{'kind':[kind]},'fresh':fresh,'executable':executable}


def encode(rows):
    return b'\n'.join(json.dumps(row).encode() for row in rows)+b'\n'


class Messages(unittest.TestCase):
    def rows(self,phase):
        fresh=phase=='build'
        return [artifact('ring','0.17.14','custom-build',fresh),
                artifact('native_archive_observation','0.0.0','custom-build',fresh),
                artifact('serde_derive','1.0.230','proc-macro',fresh),
                artifact('native_archive_observation','0.0.0','bin',False,'generated.exe' if fresh else None),
                {'reason':'build-finished','success':True}]

    def test_check_and_build_are_distinct_and_bound(self):
        check=messages.project(encode(self.rows('check')),'check')
        build=messages.project(encode(self.rows('build')),'build')
        self.assertTrue(messages.paired(check,build))
        self.assertFalse(check['targetExecutableReported']);self.assertTrue(build['targetExecutableReported'])
        self.assertFalse(check['hostArtifactsFresh']);self.assertTrue(build['hostArtifactsFresh'])
        altered=dict(build,hostScriptSetSha256='0'*64)
        self.assertFalse(messages.paired(check,altered))

    def test_refuses_missing_duplicate_and_wrong_phase(self):
        check=self.rows('check')
        for rows,phase in ((check[1:],'check'),([row for row in check if row.get('target',{}).get('kind')!=['proc-macro']],'check'),(check+[check[0]],'check'),(check,'build'),
                           (self.rows('build'),'check'),(check[:-1],'check')):
            with self.assertRaises(ValueError):messages.project(encode(rows),phase)
        wrong=self.rows('check');wrong[0]=artifact('ring','0.17.13','custom-build',False)
        with self.assertRaises(ValueError):messages.project(encode(wrong),'check')
        for phase in ('check','build'):
            numeric=self.rows(phase);numeric[-1]['success']=1
            with self.assertRaises(ValueError):messages.project(encode(numeric),phase)
            premature=self.rows(phase);premature.insert(0,premature.pop())
            with self.assertRaises(ValueError):messages.project(encode(premature),phase)
        empty=self.rows('build');empty[-2]['executable']=''
        with self.assertRaises(ValueError):messages.project(encode(empty),'build')
        with self.assertRaises(ValueError):messages.project(b'{"reason":"x","reason":"y"}\n','check')
        with self.assertRaises(ValueError):messages.project(b'x'*(messages.MAX+1),'check')


if __name__=='__main__':unittest.main()
