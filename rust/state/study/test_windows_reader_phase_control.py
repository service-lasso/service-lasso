from copy import deepcopy
import json
import unittest
import windows_reader_phase_control as control

class PhaseControl(unittest.TestCase):
    def test_only_complete_ordered_closed_success_is_admitted(self):
        value=dict(schema=control.SCHEMA,qualified=False,sourceBinding='unverified',outcome='matched',fixture='retained',
                   phases=[dict(phase=p,outcome='opened' if p in control.OPEN else 'refused',snapshot='matched') for p in control.PHASES])
        raw=json.dumps(value).encode()
        self.assertEqual(control.receipt(0,raw),value)
        variants=[]
        for key,val in (('qualified',True),('sourceBinding','external'),('fixture','runner-teardown')):
            bad=deepcopy(value);bad[key]=val;variants.append(bad)
        for change in ('missing','order','outcome','snapshot','extra'):
            bad=deepcopy(value)
            if change=='missing': bad['phases'].pop()
            if change=='order': bad['phases'].reverse()
            if change=='outcome': bad['phases'][0]['outcome']='refused'
            if change=='snapshot': bad['phases'][0]['snapshot']='changed'
            if change=='extra': bad['phases'][0]['private']='x'
            variants.append(bad)
        for bad in variants: self.assertEqual(control.receipt(0,json.dumps(bad).encode()),control.unavailable())
        for code, data in ((1,raw),(0,b'{"schema":1,"schema":2}'),(0,b'x'*4097),(None,b'')):
            self.assertEqual(control.receipt(code,data),control.unavailable())

if __name__=='__main__': unittest.main()
