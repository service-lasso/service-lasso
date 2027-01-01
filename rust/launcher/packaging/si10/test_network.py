"""Pure parser controls only; unrun pending concrete review."""
import unittest
import network


class BoundaryControls(unittest.TestCase):
    def test_capability_and_no_new_privileges_status(self):
        valid = ['CapInh:\t0000000000000000', 'CapPrm:\t0000000000000000',
                 'CapEff:\t0000000000000000', 'CapAmb:\t0000000000000000',
                 'NoNewPrivs:\t1']
        self.assertTrue(network._safe_exec_boundary(valid))
        self.assertFalse(network._safe_exec_boundary(valid[:-1]))
        self.assertFalse(network._safe_exec_boundary(valid + [valid[0]]))
        self.assertFalse(network._safe_exec_boundary(valid[:-1] + ['NoNewPrivs:\t0']))
        self.assertFalse(network._safe_exec_boundary(valid[:2] + ['CapEff:\t1'] + valid[3:]))

    def test_missing_or_malformed_route_information_refuses(self):
        header = 'Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT'
        row = 'lo 0000007F 00000000 0001 0 0 0 000000FF 0 0 0'
        route6 = '00000000000000000000000000000001 80 00000000000000000000000000000000 00 00000000000000000000000000000000 00000000 00000000 00000000 00000001 lo'
        self.assertTrue(network._no_external_routes([header, row], [route6]))
        self.assertFalse(network._no_external_routes([], []))
        self.assertFalse(network._no_external_routes([header, 'lo'], []))
        self.assertFalse(network._no_external_routes([header, row.replace('lo ', 'eth0 ', 1)], []))
        self.assertFalse(network._no_external_routes([header], ['malformed']))
        self.assertFalse(network._no_external_routes([header], [route6[:-2] + 'eth0']))


if __name__ == '__main__':
    unittest.main()
