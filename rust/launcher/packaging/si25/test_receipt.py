"""Pure phase receipt controls, pending exact review."""
import json
import unittest
import run


def rows(values):
    return b''.join((json.dumps({'phase':name,'status':status})+'\n').encode()
                    for name,status in values)


def candidate():
    digest='a'*64
    report=lambda names: {'archive':digest,'members':{name:digest for name in names}}
    abi=lambda names: {name:{'strongMax':'2.35','weak':['2.39']} for name in names}
    return {'schema':'service-lasso.si20.v1','qualified':False,'published':False,
            'outcome':'observed','target':run.TARGET,'controllerLibc':'2.35',
            'sources':{'core':run.CORE,'tui':run.TUI},
            'toolchains':{'python':'3.13.18','rust':'1.99.0','go':'1.26.11'},
            'core':report(run.inventory.CORE),'tui':report(run.inventory.TUI),
            'abi':{'core':abi(run.inventory.CORE-{'core-components.json','core-provenance.json'}),
                   'tui':abi(run.inventory.TUI)},
            'checks':['core-build','core-qualify','core-lifecycle','tui-canonical']}


class ReceiptControls(unittest.TestCase):
    def test_complete_requires_exact_order_candidate_and_containment(self):
        full=rows((name,'passed') for name in run.PHASES)
        self.assertEqual(run.summarize(full,'completed',candidate())['outcome'],'observed')
        for status in ('failed','timeout','invalid'):
            self.assertEqual(run.summarize(full,status,candidate())['outcome'],'partial')
        self.assertEqual(run.summarize(full,'completed',{})['outcome'],'partial')
        altered=candidate(); altered['core']['archive']='private-path'
        self.assertEqual(run.summarize(full,'completed',altered)['outcome'],'partial')

    def test_partial_failed_and_malformed_are_never_success(self):
        self.assertEqual(run.summarize(rows([('host-source','passed')]),'timeout',None)['outcome'],'partial')
        self.assertEqual(run.summarize(rows([('host-source','failed')]),'failed',None)['outcome'],'partial')
        self.assertEqual(run.summarize(b'','failed',None)['outcome'],'unavailable')
        for raw in (rows([('toolchain','passed')]),
                    rows([('host-source','failed'),('workspace','passed')]),
                    b'{"phase":"private-path","status":"failed"}\n',b'x'*8193):
            with self.assertRaises(ValueError): run.summarize(raw,'failed',None)

    def test_phase_emits_failure_without_exception_text(self):
        events=[]
        with self.assertRaises(ValueError):
            with run.phase(lambda *row:events.append(row),'toolchain'):
                raise ValueError('private path')
        self.assertEqual(events,[('toolchain','failed')])


if __name__=='__main__': unittest.main()
