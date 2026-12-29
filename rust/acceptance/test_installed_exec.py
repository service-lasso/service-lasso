import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from installed_exec import observe


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


@unittest.skipUnless(os.uname().sysname == "Linux", "Linux ptrace required")
class ExecObserverTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.root = Path(cls.tmp.name)
        source = cls.root / "fixture.c"
        source.write_text('''#define _GNU_SOURCE\n#include <sched.h>\n#include <signal.h>\n#include <stdlib.h>\n#include <unistd.h>\n#include <sys/wait.h>\n#include <string.h>\nstatic int sub(void *x) { (void)x; _exit(0); }\nint main(int n, char **v) { if(n>1 && !strcmp(v[1],"unsupported-clone")) { char *s=malloc(1048576); return clone(sub,s+1048576,CLONE_UNTRACED|SIGCHLD,0) < 0 ? 1 : 0; } if(n>1 && !strcmp(v[1],"child")) { if(!fork()) { execl(v[2],v[2],(char*)0); _exit(3); } int s; wait(&s); return 0; } if(n>1 && !strcmp(v[1],"sleep")) sleep(10); return 0; }\n''')
        cls.fixture = cls.root / "fixture"
        subprocess.run(["cc", str(source), "-o", str(cls.fixture)], check=True)
        cls.pin = digest(cls.fixture)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_observer(self, args, pins=None, required=None, timeout=3):
        return observe(args, cwd=str(self.root), env={"PATH": ""},
                       pins=pins or {self.pin: "product"},
                       required=required or {self.pin}, timeout=timeout)

    def test_real_short_lived_child_and_roles(self):
        child = Path('/usr/bin/true')
        result = self.run_observer([str(self.fixture), 'child', str(child)],
                                   {self.pin: 'product', digest(child): 'fixture'})
        self.assertEqual(result['reason'], 'complete', result)
        self.assertEqual({x['role'] for x in result['images']}, {'product', 'fixture'})

    def test_absolute_fallback_is_refused(self):
        result = self.run_observer([str(self.fixture), 'child', '/usr/bin/true'])
        self.assertEqual(result['reason'], 'unknown-image', result)

    def test_interpreter_is_refused(self):
        script = self.root / 'script'
        script.write_text('#!/bin/sh\nexit 0\n')
        script.chmod(0o700)
        result = self.run_observer([str(script)])
        self.assertEqual(result['reason'], 'unknown-image', result)

    def test_missing_required_and_substitution(self):
        other = digest('/usr/bin/true')
        result = self.run_observer([str(self.fixture)], {self.pin: 'product', other: 'product'}, {other})
        self.assertEqual(result['reason'], 'missing-required-image', result)
        result = self.run_observer(['/usr/bin/true'])
        self.assertEqual(result['reason'], 'unknown-image', result)

    def test_unsupported_clone_is_refused(self):
        result = self.run_observer([str(self.fixture), "unsupported-clone"])
        self.assertEqual(result["reason"], "root-failed", result)

    def test_timeout_is_failure(self):
        result = self.run_observer([str(self.fixture), 'sleep'], timeout=0.1)
        self.assertEqual(result['reason'], 'timeout', result)

    def test_reports_do_not_include_arguments(self):
        result = self.run_observer([str(self.fixture), 'secret-token'])
        self.assertEqual(result['status'], 'passed', result)
        self.assertNotIn('secret-token', str(result))

    def test_does_not_reap_unrelated_child(self):
        child = subprocess.Popen(['/usr/bin/true'])
        self.assertEqual(self.run_observer([str(self.fixture)])['status'], 'passed')
        self.assertEqual(child.wait(), 0)


if __name__ == '__main__':
    unittest.main()
