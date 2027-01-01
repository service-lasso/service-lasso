"""Portable controls for independent native chains and their full aggregate."""
from pathlib import Path
import re
import unittest
import windows_installed_aggregate as aggregate

WORKFLOW = Path(__file__).resolve().parents[2] / '.github/workflows/installed-windows-preflight.yml'


class Chains(unittest.TestCase):
    def test_all_four_must_succeed(self):
        good={key:'success' for key in aggregate.KEYS}
        self.assertTrue(aggregate.accepted(good))
        for key in aggregate.KEYS:
            for value in ('failure','cancelled','skipped','',None):
                changed=dict(good); changed[key]=value
                self.assertFalse(aggregate.accepted(changed))
            changed=dict(good); del changed[key]
            self.assertFalse(aggregate.accepted(changed))

    def test_workflow_keeps_independent_chains_and_both_gate(self):
        text=WORKFLOW.read_text()
        self.assertEqual(text.count('steps: &host_steps'),1)
        self.assertEqual(text.count('steps: *host_steps'),1)
        self.assertEqual(text.count('steps: &package_steps'),1)
        self.assertEqual(text.count('steps: *package_steps'),1)
        jobs=text.split('jobs:\n',1)[1]
        labels={'host_x64':('windows-latest','win32-x64','x64'),
                'host_arm64':('windows-11-arm','win32-arm64','arm64'),
                'packages_x64':('windows-latest','win32-x64','x64'),
                'packages_arm64':('windows-11-arm','win32-arm64','arm64')}
        for job,(runner,target,arch) in labels.items():
            block=re.split(r'\n  (?=\S)',jobs.split('  '+job+':\n',1)[1],maxsplit=1)[0]
            self.assertIn(f'{{os: {runner}, target: {target}, arch: {arch}}}',block)
            self.assertEqual(block.count('- {os:'),1)
        self.assertIn('  packages_x64:\n    name: packages (${{ matrix.os }}, ${{ matrix.target }}, ${{ matrix.arch }})\n    needs: host_x64\n',text)
        self.assertIn('  packages_arm64:\n    name: packages (${{ matrix.os }}, ${{ matrix.target }}, ${{ matrix.arch }})\n    needs: host_arm64\n',text)
        self.assertIn('    if: always()\n    needs: [host_x64, host_arm64, packages_x64, packages_arm64]\n',text)
        for key,job in zip(aggregate.KEYS,('host_x64','host_arm64','packages_x64','packages_arm64')):
            self.assertIn(f'          {key}: ${{{{ needs.{job}.result }}}}',text)
        self.assertIn('run: python -B rust/acceptance/windows_installed_aggregate.py',text)


if __name__ == '__main__': unittest.main()
