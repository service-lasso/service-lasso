import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {redactDiagnosticsValue} from '../../../dist/runtime/diagnostics/bundle.js';

const binary=process.argv[2];
function run(input, accepted=true) {
  const result=spawnSync(binary,[],{input:JSON.stringify(input),encoding:'utf8',timeout:15000});
  assert.ifError(result.error);
  if(!accepted) {
    assert.notEqual(result.status,0);
    assert.equal(result.stdout,'');
    assert.doesNotMatch(result.stderr,/sensitive-body/);
    return;
  }
  assert.equal(result.status,0,result.stderr);
  return JSON.parse(result.stdout);
}
const keys=['API_KEY','api-key','auth','bearer','COOKIE','credential','env','key','password','Private','secret','token','ordinary'];
const fields=[null,0,false,{visible:'sample'},['sample',null,false],[]];
const patterns=['Bearer abcdefghijkl','Bearer\ufeffabcdefghijkl','Bearer\u0085abcdefghijkl',
  'https://demo:sample@localhost','AKIA0123456789ABCDEF','ghp_'+'x'.repeat(20),
  'SERVICE_LASSO_FAKE_SECRET_SENTINEL_TEST_DO_NOT_USE','unchanged','Bearer abcdefghijk'];
const value=[...keys.flatMap(k=>fields.map(v=>({nested:{[k]:v}}))),...patterns,
  'before -----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY----- after'];
for (const log of ['', ' \n\t\r\n\ufeff\n\u0085\n',patterns.join('\r\n'), Array.from({length:45},(_,i)=>'line '+i).join('\n')+'\n\n'+patterns.join('\n')]){
  const lines=log.split(/\r?\n/).filter(line=>line.trim());
  assert.deepEqual(run({value,log}),{value:redactDiagnosticsValue(value),log:{
    totalLines:lines.length,lines:lines.slice(-40).map(line=>redactDiagnosticsValue(line))}});
}
const marker='-----BEGIN EC PRIVATE KEY-----';
const output=run({value:marker+'\nsensitive-body',log:marker+'\n'+'sensitive-body\n'.repeat(60)});
assert.equal(output.value,'[REDACTED]');
assert.deepEqual(output.log,{totalLines:61,lines:Array(40).fill('[REDACTED]')});
run({value:null,log:'sensitive-body'.repeat(80000)},false);
run({value:null,log:'',unexpected:'sensitive-body'},false);
console.log(JSON.stringify({ok:true,values:value.length,logCases:4,privateBlock:true,refusals:2}));
