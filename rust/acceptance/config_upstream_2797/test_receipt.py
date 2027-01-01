import copy
import unittest
import receipt


def sample():
    checks = [{'journey':'setup', 'previewCancelled':True, 'confirmedOperationReadback':True}]
    checks += [{'journey':'lifecycle', 'action':a, 'confirmedOperationReadback':True}
               for a in ('service_start','service_reload','service_restart','service_stop')]
    rows = [{'step':name, 'outcome':'passed'} for name in receipt.STEPS[:6]]
    rows[0]['method'] = 'GET'
    rows[5]['method'] = 'PUT'
    checks.append({'journey':'config-history-seed', 'steps':rows})
    return {'schemaVersion':1, 'suite':'all', 'platform':'win32', 'coreRevision':receipt.CORE,
            'tuiRevision':receipt.TUI, 'nativeQualified':False, 'status':'passed',
            'stages':[{'mode':'forms', 'status':'passed', 'checks':checks}]}


class ReceiptControls(unittest.TestCase):
    def test_accepted_is_not_assigned_an_unobserved_http_status(self):
        value = receipt.receipt(sample(), 0)
        self.assertEqual(value['seed'], 'accepted')
        self.assertEqual(value['putInvocationRecorded'], True)
        self.assertIsNone(value['httpStatus'])

    def test_original_like_500_is_reported_once(self):
        data = sample()
        data['status'] = 'failed'
        data['stages'][0]['status'] = 'failed'
        row = data['stages'][0]['checks'][-1]['steps'][-1]
        row.update(outcome='failed', category='http-error', statusCode=500)
        result = receipt.receipt(data, 1)
        self.assertEqual((result['seed'], result['httpStatus'], result['putInvocationRecorded']), ('failed', 500, True))

    def test_duplicate_or_reordered_seed_and_missing_prerequisite_refuse(self):
        data = sample()
        seed = data['stages'][0]['checks'][-1]
        data['stages'][0]['checks'].append(copy.deepcopy(seed))
        with self.assertRaises(ValueError): receipt.receipt(data, 1)
        data = sample()
        data['stages'][0]['checks'][-1]['steps'][0]['step'] = 'config-save'
        with self.assertRaises(ValueError): receipt.receipt(data, 1)
        data = sample()
        data['stages'][0]['checks'][1]['action'] = 'service_stop'
        with self.assertRaises(ValueError): receipt.receipt(data, 1)

    def test_boolean_http_status_and_wrong_source_refuse(self):
        data = sample()
        row = data['stages'][0]['checks'][-1]['steps'][-1]
        row.update(outcome='failed', category='http-error', statusCode=True)
        with self.assertRaises(ValueError): receipt.receipt(data, 1)
        data = sample()
        data['tuiRevision'] = '0' * 40
        with self.assertRaises(ValueError): receipt.receipt(data, 1)


if __name__ == '__main__':
    unittest.main()
