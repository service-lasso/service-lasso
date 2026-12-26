// Controller-only. The actual supervisor and policy worker run from the selected binary directory.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {dirname, isAbsolute, basename} from 'node:path';
import {fileURLToPath} from 'node:url';
import {observedRustCases, observedSdkCases} from './operation-evidence.mjs';

const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin) && basename(bin) === 'debug');
const cwd = fileURLToPath(new URL('../../', import.meta.url));
const env = {...process.env, CARGO_TARGET_DIR: dirname(bin)};
const focused = process.argv.includes('--audit-only');
const passed = [];
function run(program, ...args) {
  return execFileSync(program, args, {
    cwd, env, timeout: 300000, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'],
  });
}
function verify(crate, suite, required, filter = []) {
  const output = run('cargo', 'test', '--locked', '--manifest-path', 'rust/' + crate + '/Cargo.toml',
    '--test', suite, '--', '--format', 'pretty', '--color', 'never', ...filter);
  passed.push(...observedRustCases(output, required));
}
for (const name of ['sealed_audit_is_required_before_dispatch_and_reopen',
  'retirement_rejects_ambiguous_effects_and_corrupt_committed_history']) {
  verify('core', 'lifecycle', [name], ['--exact', name]);
}
verify('api', 'gateway', ['native_gateway_ownership_authorization_and_replay',
  'full_workspace_refuses_operation_and_keeps_service']);
run(process.execPath, 'rust/api/tests/client.mjs', bin);
passed.push('sdk-redaction');
if (!focused) {
  // The SDK driver exports observations only after all owned processes have closed.
  console.log = console.error;
  const {operationCases} = await import('../api/tests/guarded.mjs');
  passed.push(...observedSdkCases(operationCases));
}
process.stdout.write(JSON.stringify({suite: 'operations', focused, ok: true,
  passed, remaining: focused ? ['pending-cancellation'] : []}) + '\n');
