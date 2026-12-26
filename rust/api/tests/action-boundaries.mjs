// Controller proof: actual reference semantics plus explicitly redacted native DTOs.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdir,mkdtemp,rm} from 'node:fs/promises';
import {join,isAbsolute} from 'node:path';
import {tmpdir} from 'node:os';
const bin=process.argv[2];assert.ok(bin&&isAbsolute(bin));
const root=await mkdtemp(join(tmpdir(),'lasso-action-boundary-'));
for(const key of Object.keys(process.env))if(/^(SERVICE_LASSO_|LASSO_)/.test(key))delete process.env[key];
for(const key of ['HOME','USERPROFILE','XDG_CONFIG_HOME','XDG_STATE_HOME'])process.env[key]=root;
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=join(root,'instances.json');
process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=join(root,'ports.json');
const {parseServiceActionRunRequest,runServiceAction}=await import('../../../dist/runtime/actions/runs.js');
const {ServiceRegistry}=await import('../../../dist/runtime/manager/ServiceRegistry.js');
const suffix=process.platform==='win32'?'.exe':'';
function native(op,request,run){
  return JSON.parse(execFileSync(join(bin,'examples/action-boundary'+suffix),[],{
    input:JSON.stringify({op,request:typeof request==='string'?request:JSON.stringify(request),run})+'\n',
    encoding:'utf8',timeout:5000,env:{PATH:''}}));
}
const passed=[];
try{
  for(const body of [{},{source:null,workflowId:null},{source:'dagu',workflowId:' job ',scheduleId:' hourly ',stepId:'run',parentActionId:'parent',actor:{id:'forged'},params:{x:1},payload:{x:2},payloadRef:'fixture',confirm:true},{source:'scheduler',confirm:false}]){
    const ref=parseServiceActionRunRequest(body);
    const expected={source:ref.source,params:ref.params,payload:ref.payload??null,payloadRef:ref.payloadRef??null,confirmed:ref.confirm===true};
    for(const key of ['workflowId','scheduleId','stepId','parentActionId'])expected[key]=ref[key]??null;
    assert.deepEqual(native('parse',body),{ok:true,value:expected});
  }
  passed.push('actual-reference request defaults, metadata and distinct payload');
  for(const body of [null,[],1,{source:'external'},{params:null},{params:[]},{payload:null},{payload:[]},{confirm:null},{confirm:'true'},{workflowId:42},{scheduleId:' '}]){
    assert.throws(()=>parseServiceActionRunRequest(body),error=>error.code==='invalid_body');
    assert.equal(native('parse',body).ok,false);
  }
  passed.push('actual-reference invalid request refusal');
  for(const body of [{unknown:'private'},{workflowId:'x'.repeat(513)},{workflowId:'line\nbreak'}]){
    parseServiceActionRunRequest(body);assert.equal(native('parse',body).ok,false);
  }
  for(const raw of ['{"params":{"x":1,"x":2}}','{"actor":{"id":"one","id":"two"}}'])assert.equal(native('parse',raw).ok,false);
  passed.push('intentional closed, bounded and duplicate-safe native admission');
  const service={manifest:{id:'fixture',name:'Fixture',executable:join(bin,'lasso-process-fixture'+suffix),args:[],actions:{}},
    serviceRoot:join(root,'service'),manifestPath:join(root,'service/service.json'),catalogProvenance:{}};
  await mkdir(service.serviceRoot);
  const registry=new ServiceRegistry([service]);
  const request={source:'manual',params:{secret:'PRIVATE_PARAM'},actor:'forged'};
  for(const [action,args,expected] of [['success',['task-output'],'succeeded'],['failure',['exit'],'failed'],['timeout',['sleep'],'timeout']]){
    service.manifest.actions[action]={mode:'command',args,timeoutSeconds:action==='timeout'?.05:5};
    // Match the real HTTP boundary's replacement of caller actor with verified owner.
    const reference=await runServiceAction(service,registry,action,{...parseServiceActionRunRequest(request),actor:'fixture-owner'});
    assert.equal(reference.run.status,expected);
    const projected=native('command',request,reference.run);
    assert.equal(projected.ok,true);
    const redacted=structuredClone(reference);
    redacted.run.command='[redacted]';
    redacted.run.logs={logPath:null,stdoutPath:null,stderrPath:null};
    redacted.run.metadata.params={};redacted.run.metadata.payload.referenceId=null;redacted.run.metadata.payload.inline={};
    assert.deepEqual(projected.value,redacted);
    assert.ok(!JSON.stringify(projected).includes(root));
    assert.ok(!JSON.stringify(projected).includes('PRIVATE_PARAM'));
    passed.push('actual-reference terminal '+expected+' DTO under explicit redactions');
  }
}finally{await rm(root,{recursive:true,force:true});}
console.log(JSON.stringify({ok:true,scope:'request-and-response-boundaries',passed,
  remaining:['native executor and HTTP integration (#2340)','durable reconnect, client inventory and full #2280 qualification']}));
