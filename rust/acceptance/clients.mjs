// Disposable Linux catalog qualification. The runtime receives no Node search path.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {execFileSync, spawnSync} from 'node:child_process';
import {createReadStream} from 'node:fs';
import {mkdtemp, realpath, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {basename, dirname, isAbsolute, join, sep} from 'node:path';
import {fileURLToPath} from 'node:url';

const tokenName='SERVICE_LASSO_QUALIFICATION_METADATA_TOKEN';
const metadataToken=process.env[tokenName];
delete process.env[tokenName];
const bin=process.argv[2];
assert.ok(bin && isAbsolute(bin) && basename(bin)==='debug');
assert.equal(process.platform,'linux','Linux client driver required');
const cwd=fileURLToPath(new URL('../../',import.meta.url));
const options={cwd,encoding:'utf8',timeout:180000,stdio:['ignore','pipe','inherit']};
const root=await mkdtemp(join(tmpdir(),'lasso-clients-'));
try {
  execFileSync('cargo',['build','--locked','--manifest-path','rust/catalog/Cargo.toml','--example','acceptance_clients'],
    {...options,env:{...process.env,CARGO_TARGET_DIR:dirname(bin)},timeout:480000});
  const cache=join(root,'cache');
  const operators=JSON.parse(execFileSync(join(bin,'examples/acceptance_clients'),[cache],{...options,env:metadataToken?{...process.env,[tokenName]:metadataToken}:process.env}));
  for(const id of ['@cli','@tui']){
    const row=operators[id];
    assert.equal(row.offline,true);
    assert.match(row.sha256,/^[0-9a-f]{64}$/);
    const path=await realpath(row.command);
    assert.ok(path.startsWith(await realpath(cache)+sep));
    const hash=createHash('sha256');
    for await(const block of createReadStream(path))hash.update(block);
    assert.equal(hash.digest('hex'),row.binarySha256);
  }
  const log=execFileSync('python3',['-B','rust/api/tests/recovery.py','--bin',bin,
    '--cli',operators['@cli'].command,'--tui',operators['@tui'].command],options);
  const lines=log.trim().split('\n');
  const result=JSON.parse(lines.pop());
  assert.equal(lines.filter(line=>line.startsWith('CLI PASS')).length,6);
  assert.ok(result.recovered.epoch>result.ready.epoch && result.recovered.pid!==result.ready.pid);
  assert.ok(result.before && result.after && result.before!==result.after && result.tui>0 && result.service>0);
  const echo=JSON.parse(execFileSync('python3',['-B','rust/api/tests/installed.py',bin],{...options,timeout:420000}));
  assert.equal(echo.cold.reused,false);
  assert.equal(echo.warm.reused,true);
  assert.equal(echo.cold.sha256,echo.warm.sha256);
  const focused=process.argv.includes('--linux-operators');
  let channel;
  if(!focused){
    let python='python3';
    if(spawnSync(python,['-c','import cryptography'],options).status!==0){
      const env=join(root,'venv');
      execFileSync(python,['-m','venv',env],options);
      python=join(env,'bin/python');
      execFileSync(python,['-m','pip','install','--only-binary=:all:','cryptography==46.0.5'],options);
    }
    const trial=execFileSync(python,['-B','rust/api/tests/update.py',bin,
      operators['@cli'].command,operators['@tui'].command],options);
    channel=JSON.parse(trial.trim().split('\n').pop());
    const hosts={x64:'linux-x86_64',arm64:'linux-aarch64'};
    assert.ok(Object.hasOwn(hosts,process.arch),'unsupported Linux architecture');
    assert.equal(channel.host,hosts[process.arch]);
    for(const id of ['@cli','@tui'])assert.equal(channel.identities[id],operators[id].binarySha256);
    for(const id of ['lasso-gateway','lasso-api','lasso-process-custodian']){
      const hash=createHash('sha256');
      for await(const block of createReadStream(join(bin,id)))hash.update(block);
      assert.equal(channel.identities[id],hash.digest('hex'));
      assert.equal(channel.identities[id],echo.binaries[id]);
    }
  }
  for(const row of Object.values(operators))delete row.command;
  await rm(root,{recursive:true});
  console.log(JSON.stringify({suite:"clients",channel,focused,ok:focused,operators,echo,cliReads:6,reconnected:true,
    remaining:['Admin','embedded','channel-upgrade','supported-host-matrix']}));
  if(!focused)process.exitCode=1;
} catch(error) {
  console.error('Failed client evidence retained at',root);
  throw error;
}
