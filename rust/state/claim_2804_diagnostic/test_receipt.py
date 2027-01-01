"""Pure instrumentation-parity and closed-projection controls."""
from pathlib import Path
import re
import unittest
import receipt

ROOT=Path(__file__).resolve().parents[1]/'tests'


def encoded(stages):
    return ''.join('\nCLAIM_2804_STAGE='+name+'\n' for name in stages).encode()


class ReceiptControls(unittest.TestCase):
    def test_instrumented_source_only_adds_ordered_stage_lines(self):
        original=(ROOT/'directory_claim_2804.rs').read_text()
        instrumented=(ROOT/'directory_claim_2804_diagnostic.rs').read_text()
        marker=re.compile(r'^    eprintln!\("\\nCLAIM_2804_STAGE=([a-z-]+)"\);\n',re.M)
        self.assertEqual(tuple(marker.findall(instrumented)),receipt.STAGES)
        self.assertEqual(marker.sub('',instrumented),original)

    def test_complete_requires_all_stages_success_and_marker(self):
        raw=encoded(receipt.STAGES)+b'test generated_directory_claim ... CLAIM_2804=observed\n'
        self.assertEqual(receipt.project(raw,0,'windows-x64')['outcome'],'observed')
        self.assertEqual(receipt.project(raw,0,'linux-x64')['host'],'linux-x64')
        self.assertEqual(receipt.project(raw,101,'windows-x64')['outcome'],'unavailable')
        self.assertEqual(receipt.project(raw.replace(b'CLAIM_2804=observed',b'none'),0,'windows-x64')['outcome'],'unavailable')

    def test_prefix_failure_is_fixed_and_no_raw_error_leaks(self):
        raw=encoded(receipt.STAGES[:4])+b'Error: Os { code: 5, kind: PermissionDenied, message: "PRIVATE" }\n'
        result=receipt.project(raw,101,'windows-arm64')
        self.assertEqual((result['stage'],result['category'],result['outcome']),('parent-lock','os-5','unavailable'))
        self.assertNotIn('PRIVATE',str(result))
        unknown=receipt.project(raw+b'Error: private text\n',101,'windows-arm64')
        self.assertEqual(unknown['category'],'unavailable')

    def test_bad_or_spoofed_stage_never_succeeds(self):
        for raw in (encoded(receipt.STAGES[:2])+b'prefix CLAIM_2804_STAGE=identity\n',
                    encoded([receipt.STAGES[1]]),encoded(receipt.STAGES)+b'CLAIM_2804_STAGE=unknown\n',
                    b'x'*(receipt.MAX+1)):
            if len(raw)>receipt.MAX:
                with self.assertRaises(ValueError):receipt.project(raw,0,'windows-x64')
            else:
                result=receipt.project(raw,0,'windows-x64')
                self.assertEqual(result['outcome'],'unavailable');self.assertEqual(result['stage'],'unavailable')


if __name__=='__main__':unittest.main()
