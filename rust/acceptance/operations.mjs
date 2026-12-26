// Re-run using the controller's exact native target. No live services or user credentials.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { dirname, isAbsolute, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin) && basename(bin)==='debug');
const cwd=fileURLToPath(new URL('../../',import.meta.url));
const env={...process.env,CARGO_TARGET_DIR:dirname(bin)};
function run(program,...args) {
  execFileSync(program,args,{cwd,env,timeout:300000,stdio:['ignore',2,2]});
}
run('cargo','test','--locked','--manifest-path','rust/core/Cargo.toml','--test','lifecycle','sealed_audit_is_required_before_dispatch_and_reopen','--','--exact');
run('cargo','test','--locked','--manifest-path','rust/api/Cargo.toml','--test','gateway');
run(process.execPath,'rust/api/tests/client.mjs',bin);
const focused=process.argv.includes('--audit-only');
console.log(JSON.stringify({suite:'operations',focused,ok:focused,passed:['sealed-history','corruption-refusal','reopen','capacity','sdk-redaction','replay'],remaining:['pending-cancellation','operation-archival']}));
if(!focused)process.exitCode=1;
