// Generated single-save fixture; output contains only closed observations.
import {mkdir,readFile,readdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {createHash,randomBytes} from 'node:crypto';
const [source,root]=process.argv.slice(2);
const service=join(root,'services','operator-e2e'), workspace=join(root,'workspace');
await mkdir(service,{recursive:true,mode:0o700}); await mkdir(workspace,{mode:0o700});
const manifest={id:'operator-e2e',name:'Operator E2E',description:'Owned ordinary form fixture',executable:process.execPath,args:['-e','setInterval(() => {}, 1000)'],enabled:true,autostart:false,healthcheck:{type:'process'},setup:{steps:{'write-marker':{description:'Write owned setup marker',executable:process.execPath,args:['-e',"require('node:fs').writeFileSync('setup-marker.txt','operator-e2e')"],rerun:'always',timeoutSeconds:5}}},actions:{'inspect-marker':{description:'Inspect owned setup marker',mode:'command',command:process.execPath,args:['-e',"console.log('operator-e2e action')"]},reload:{description:'Write owned reload marker',mode:'command',command:process.execPath,args:['-e',"require('node:fs').appendFileSync('reload-marker.txt','operator-e2e-reload\\n')"],requiredState:'running',requiresConfirmation:true,timeoutSeconds:5}},updates:{enabled:false,mode:'disabled'}};
const file=join(service,'service.json');await writeFile(file,JSON.stringify(manifest,null,2)+'\n',{mode:0o600,flag:'wx'});
const original=await readFile(file);const hash=x=>createHash('sha256').update(x).digest('hex');
const token=randomBytes(32).toString('hex');process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN=token;
process.env.SERVICE_LASSO_INSTANCE_REGISTRY_PATH=join(root,'instances.json');process.env.SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=join(root,'ports.json');
const {startApiServer}=await import(pathToFileURL(join(source,'dist/server/index.js')).href);
const api=await startApiServer({port:0,host:'127.0.0.1',servicesRoot:join(root,'services'),workspaceRoot:workspace,autostart:false,monitor:false,updateScheduler:false});
let status,updated;
try {
 const headers={'x-service-lasso-admin-token':token,'content-type':'application/json'};
 const before=await fetch(api.url+'/api/services/operator-e2e/config',{headers,signal:AbortSignal.timeout(15000)});
 if(before.status!==200)throw new Error('get failed');
 const doc=await before.json(); const body=JSON.parse(doc.content);body.description='Operator E2E changed for config history';
 updated=JSON.stringify(body,null,2)+'\n';
 const result=await fetch(api.url+'/api/services/operator-e2e/config',{method:'PUT',redirect:'error',headers,body:JSON.stringify({content:updated,actor:'config-history-e2e',reason:'seed config history'}),signal:AbortSignal.timeout(15000)});
 status=result.status; await result.arrayBuffer();
} finally { await api.stop(); }
const classify=bytes=>hash(bytes)===hash(original)?'original':hash(bytes)===hash(updated)?'updated':'other';
let final='unavailable',backup='unavailable';
try {final=classify(await readFile(file));}catch{}
try {const dir=join(service,'.state','backups','config');const names=(await readdir(dir)).filter(x=>x.endsWith('.server.json'));if(names.length===0)backup='absent';else if(names.length===1)backup=classify(await readFile(join(dir,names[0])));else backup='ambiguous';}catch(error){if(error?.code==='ENOENT')backup='absent';}
console.log(JSON.stringify({schema:'service-lasso.config-save-2797.v1',get:'passed',putCount:1,status,final,backup}));
