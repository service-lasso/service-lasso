// Genuine reference private envelope writer/reader; generated owned roots only.
import assert from 'node:assert/strict';
import {spawnSync,execFileSync} from 'node:child_process';
import {createHash,randomBytes} from 'node:crypto';
import {mkdtemp,rm} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
const build=process.env.LASSO_REFERENCE_BUILD_ROOT ?? path.resolve('dist');
const {writePrivateJson}=await import(pathToFileURL(path.join(build,'runtime/security/private-json.js')));
const {readSecretsBrokerRuntimeCredentials,secretsBrokerUnixSocketPath}=await import(pathToFileURL(path.join(build,'runtime/broker/runtime.js')));
const binary=path.resolve(process.argv[2]);
const parent=await mkdtemp(path.join(os.tmpdir(),'lasso-broker-presence-'));
const root=path.join(parent,'workspace');
const native=()=>spawnSync(binary,[root,'broker-presence'],{encoding:'utf8',timeout:10000});
function normalizeFixtureOwner(target,directory=false){
  // Elevated hosted runners may assign freshly created objects to Administrators.
  // Only these generated fixture objects are adjusted; reader guards stay strict.
  const owner=spawnSync('powershell',['-NoProfile','-NonInteractive','-Command',
    '$ErrorActionPreference="Stop"; $sid=[System.Security.Principal.WindowsIdentity]::GetCurrent().User; $object=if($env:LASSO_BROKER_FIXTURE_DIRECTORY -eq "1"){[System.IO.DirectoryInfo]::new($env:LASSO_BROKER_FIXTURE_OBJECT)}else{[System.IO.FileInfo]::new($env:LASSO_BROKER_FIXTURE_OBJECT)}; $acl=$object.GetAccessControl(); $acl.SetOwner($sid); $object.SetAccessControl($acl)'],
    {encoding:'utf8',timeout:10000,env:{...process.env,LASSO_BROKER_FIXTURE_OBJECT:target,LASSO_BROKER_FIXTURE_DIRECTORY:directory?'1':'0'}});
  assert.equal(owner.status,0,'generated Broker object owner setup failed');
}

try {
  assert.equal(spawnSync(binary,[root,'create'],{encoding:'utf8',timeout:10000}).status,0);
  assert.deepEqual(JSON.parse(native().stdout),{credentialsPresent:false,protectedStorePresent:false,version:null});
  const workspaceId='slw_'+createHash('sha256').update(root.toLowerCase()).digest('hex').slice(0,24);
  const dir=path.join(root,'.service-lasso/secretsbroker');
  const windows=process.platform==='win32';
  const subject=windows?execFileSync(path.join(process.env.SystemRoot,'System32/whoami.exe'),['/user','/fo','csv','/nh'],{encoding:'utf8',timeout:5000}).match(/S-1-[0-9-]+/)[0]:String(process.getuid());
  const credentials={version:1,workspaceId,createdAt:new Date().toISOString(),
    apiToken:randomBytes(32).toString('base64url'),launchSigningKey:randomBytes(32).toString('base64url'),masterKey:randomBytes(32).toString('base64url'),
    transport:{kind:windows?'windows-named-pipe':'unix-socket',socketPath:windows?`\\\\.\\pipe\\service-lasso-secretsbroker-${workspaceId}`:secretsBrokerUnixSocketPath(workspaceId)},
    transportBinding:{kind:windows?'windows-sid':'unix-uid',subject},
    storePath:path.join(dir,'store.json'),auditPath:path.join(dir,'audit.jsonl'),eventsPath:path.join(dir,'events.jsonl'),wrapperPath:path.join(dir,'master-key-wrapper.json')};
  const file=path.join(dir,'runtime-credentials.json');
  await writePrivateJson(path.join(root,'.service-lasso'),file,credentials);
  if(windows) normalizeFixtureOwner(dir,true);
  assert.equal((await readSecretsBrokerRuntimeCredentials(root)).workspaceId,workspaceId);
  const result=native();assert.equal(result.status,0,result.stderr);
  assert.deepEqual(JSON.parse(result.stdout),{credentialsPresent:true,protectedStorePresent:false,version:1});
  if (process.argv[3]) {
    const peer=spawnSync(path.resolve(process.argv[3]),['key','initialize','--store',credentials.storePath,'--audit',credentials.auditPath],{
      encoding:'utf8',timeout:10000,maxBuffer:128*1024,cwd:root,env:{...Object.fromEntries(['SystemRoot','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]])),PATH:'',SECRETSBROKER_MODE:'production',SECRETSBROKER_MASTER_KEY:credentials.masterKey,SECRETSBROKER_API_TOKEN:credentials.apiToken,SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY:credentials.launchSigningKey,SECRETSBROKER_STORE_PATH:credentials.storePath,SECRETSBROKER_AUDIT_PATH:credentials.auditPath,SECRETSBROKER_EVENTS_PATH:credentials.eventsPath}});
    assert.equal(peer.status,0,'isolated reference key initialize failed');
    if(windows) normalizeFixtureOwner(credentials.storePath);
    const initialized=native();assert.equal(initialized.status,0,initialized.stderr);
    assert.deepEqual(JSON.parse(initialized.stdout),{credentialsPresent:true,protectedStorePresent:true,version:1});
  }
  for(const secret of [credentials.apiToken,credentials.launchSigningKey,credentials.masterKey])assert.ok(!result.stdout.includes(secret)&&!result.stderr.includes(secret));
  await writePrivateJson(path.join(root,'.service-lasso'),file,{...credentials,workspaceId:'foreign'});
  assert.notEqual(native().status,0);
  process.stdout.write('PASS actual reference/native protected Broker runtime credential envelope; no raw projection\n');
} finally {await rm(parent,{recursive:true,force:true});}
