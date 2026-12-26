// Actual reference policy deferrals before rollback/download effects.
import assert from 'node:assert/strict';
import {mkdtemp,mkdir,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
const root=await mkdtemp(join(tmpdir(),'lasso-update-policy-reference-'));
for(const key of Object.keys(process.env))if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
for(const key of ['HOME','USERPROFILE','XDG_CONFIG_HOME','XDG_STATE_HOME'])process.env[key]=root;
const {installServiceUpdateCandidate}=await import('../../dist/runtime/updates/actions.js');
const window={start:'23:00',end:'02:00',timezone:'Asia/Kathmandu',days:['mon']};
const cases=[
  ['notify',null,'2026-12-28T17:15:00Z',false,'blocked by policy'],
  ['notify',null,'2026-12-28T17:15:00Z',true,'blocked by rollback readiness'],
  ['install',window,'2026-12-28T17:15:00Z',false,'blocked by rollback readiness'],
  ['install',window,'2026-12-28T19:00:00Z',false,'blocked by rollback readiness'],
  ['install',window,'2026-12-28T20:15:00Z',false,'outside the configured install window'],
  ['install',window,'2026-12-27T19:00:00Z',false,'outside the configured install window'],
  ['install',window,'2026-12-27T19:00:00Z',true,'blocked by rollback readiness'],
  ['install',{start:'12:00',end:'12:00',timezone:'UTC',days:['mon']},'2026-12-28T00:00:00Z',false,'blocked by rollback readiness'],
  ['install',{start:'12:00',end:'12:00',timezone:'UTC',days:['mon']},'2026-12-29T00:00:00Z',false,'outside the configured install window'],
];
try{
  for(const [index,[mode,installWindow,at,force,message]] of cases.entries()){
    const serviceRoot=join(root,String(index));
    await mkdir(serviceRoot);
    const manifest={id:'policy-'+index,name:'Policy',version:'1',artifact:{kind:'archive',source:{type:'github-release',repo:'fixture/catalog',tag:'v1'},platforms:{default:{assetName:'fixture.zip',archiveType:'zip',command:'fixture'}}},updates:{mode,...(installWindow?{installWindow}:{})}};
    const service={manifest,serviceRoot,manifestPath:join(serviceRoot,'service.json')};
    await assert.rejects(installServiceUpdateCandidate(service,{force,now:()=>new Date(at),expectedCandidateRevision:'unavailable'}),error=>{
      assert.ok(error.message.includes(message),error.message);
      return true;
    });
  }
}finally{await rm(root,{recursive:true,force:true});}
console.log('PASS actual reference mode/force and IANA overnight/equal-time policy: '+cases.length+' cases; rollback/download never admitted');
