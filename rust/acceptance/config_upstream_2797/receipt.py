"""Project only closed facts from the unchanged upstream TUI summary."""
import json
import os
from pathlib import Path
import sys

CORE = '5fae004d61127b7d7f369d9d27627dcb163950b5'
TUI = '5d4598e3ac3265dd2e471d835c5bf51016c00490'
STEPS = ('config-read', 'content-extract', 'content-parse', 'manifest-update',
         'content-serialize', 'config-save', 'save-acceptance', 'backups-read',
         'backups-extract', 'backup-select', 'revision-extract')
CATEGORIES = {'http-error', 'timeout', 'transport-error', 'invalid-json',
              'invalid-shape', 'operation-error'}


def receipt(summary, suite_exit):
    if (type(suite_exit) is not int or not 0 <= suite_exit <= 255 or
            summary.get('schemaVersion') != 1 or summary.get('suite') != 'all' or
            summary.get('platform') != 'win32' or summary.get('coreRevision') != CORE or
            summary.get('tuiRevision') != TUI or summary.get('nativeQualified') is not False or
            summary.get('status') not in ('passed', 'failed', 'blocked')):
        raise ValueError('summary_identity')
    forms = [stage for stage in summary.get('stages', []) if stage.get('mode') == 'forms']
    if len(forms) != 1 or forms[0].get('status') not in ('passed', 'failed', 'blocked'):
        raise ValueError('forms_unavailable')
    checks = forms[0].get('checks')
    if not isinstance(checks, list):
        raise ValueError('checks_unavailable')
    seeds = [(index, item) for index, item in enumerate(checks) if item.get('journey') == 'config-history-seed']
    if len(seeds) != 1:
        raise ValueError('seed_unavailable')
    index, seed = seeds[0]
    actions = [row.get('action') for row in checks[:index]
               if row.get('journey') == 'lifecycle' and row.get('confirmedOperationReadback') is True]
    setup = any(row.get('journey') == 'setup' and row.get('previewCancelled') is True and
                row.get('confirmedOperationReadback') is True for row in checks[:index])
    if not setup or actions != ['service_start','service_reload','service_restart','service_stop']:
        raise ValueError('prior_sequence_unavailable')
    rows = seed.get('steps')
    if not isinstance(rows, list) or not 1 <= len(rows) <= len(STEPS):
        raise ValueError('seed_steps')
    failure = None
    for index, row in enumerate(rows):
        if not isinstance(row, dict) or row.get('step') != STEPS[index] or row.get('outcome') not in ('passed', 'failed'):
            raise ValueError('step_shape')
        if row.get('step') == 'config-read' and row.get('method') != 'GET':
            raise ValueError('get_shape')
        if row.get('step') == 'config-save' and row.get('method') != 'PUT':
            raise ValueError('put_shape')
        if row['outcome'] == 'failed':
            if failure is not None or index != len(rows)-1 or row.get('category') not in CATEGORIES:
                raise ValueError('failure_shape')
            failure = row
    put = next((row for row in rows if row['step'] == 'config-save'), None)
    result = {'schema':'service-lasso.config-upstream-2797.v1', 'qualified':False,
              'core':CORE, 'tui':TUI, 'platform':'windows', 'suite':'all',
              'suiteExit':suite_exit, 'suiteStatus':summary['status'],
              'priorSequence':'observed', 'putInvocationRecorded':bool(put),
              'seed':'accepted' if put and put['outcome'] == 'passed' else
                     'failed' if failure else 'incomplete',
              'failedStep':failure['step'] if failure else None,
              'failureCategory':failure.get('category') if failure else None,
              'httpStatus':None}
    if failure and failure.get('category') == 'http-error':
        status = failure.get('statusCode')
        if type(status) is not int or not 100 <= status <= 599:
            raise ValueError('http_status')
        result['httpStatus'] = status
    return result


def main():
    try:
        if len(sys.argv) != 3: raise ValueError('arguments')
        path = Path(sys.argv[1])
        if path.stat().st_size > 2_000_000: raise ValueError('summary_limit')
        run_id = os.environ.get('GITHUB_RUN_ID', '')
        attempt = os.environ.get('GITHUB_RUN_ATTEMPT', '')
        if not run_id.isdecimal() or not attempt.isdecimal() or int(run_id) < 1 or int(attempt) < 1:
            raise ValueError('execution_identity')
        result = receipt(json.loads(path.read_bytes()), int(sys.argv[2]))
        result.update(runId=run_id, runAttempt=int(attempt))
        print(json.dumps(result, sort_keys=True))
    except Exception:
        print(json.dumps({'schema':'service-lasso.config-upstream-2797.v1',
                          'qualified':False, 'core':CORE, 'tui':TUI, 'outcome':'unavailable'}, sort_keys=True))
        sys.exit(1)


if __name__ == '__main__':
    main()
