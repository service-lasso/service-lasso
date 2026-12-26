// Actual native owner and unchanged consuming clients. Generated isolated state only.
import assert from 'node:assert/strict';
import { request as httpRequest } from 'node:http';
import { createHash, randomBytes } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { mkdtemp,mkdir,readFile,readdir,writeFile,rm } from 'node:fs/promises';
import { join,isAbsolute } from 'node:path';
import { pathToFileURL,fileURLToPath } from 'node:url';
import { tmpdir } from 'node:os';
import { isDeepStrictEqual } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { fixture } from './http-fixtures.mjs';
const referenceDist=process.env.OPERATOR_REFERENCE_DIST??fileURLToPath(new URL('../../dist/',import.meta.url));
assert(isAbsolute(referenceDist));
const {projectAdminSecurity,projectAdminMcp}=await import(pathToFileURL(join(referenceDist,'server/operator-v2-admin-projections.js')));
const [bin,probe,probePin,go,goModule,overlay]=process.argv.slice(2);
assert(isAbsolute(bin)&&isAbsolute(probe)&&/^[a-f0-9]{64}$/.test(probePin));
assert.equal(createHash('sha256').update(await readFile(probe)).digest('hex'),probePin);
const platform=Object.fromEntries(['SystemRoot','SYSTEMROOT','TEMP','TMP'].filter(k=>process.env[k]).map(k=>[k,process.env[k]]));
const root=await mkdtemp(join(tmpdir(),'native-operator2450-'));const catalog=join(root,'services');
const key=()=>randomBytes(32).toString('hex'),admin=key(),observer=key(),privateValue=key();
const roles=[['LASSO_MCP_READ_TOKEN',key()],['LASSO_MCP_AUDIT_TOKEN',key()],['LASSO_MCP_LOG_TOKEN',key()],['LASSO_MCP_LIFECYCLE_TOKEN',key()],['LASSO_MCP_CONFIG_TOKEN',key()],['LASSO_MCP_RUNTIME_TOKEN',key()],['LASSO_MCP_UPDATE_TOKEN',key()]];
let owner,origin,done=false;const receipts=[];
function safe(text){for(const value of [root,admin,observer,privateValue,...roles.map(r=>r[1])])assert.ok(!text.includes(value),'private fixture material escaped');}
async function request(path,status=200,token=admin,options={}){
 const headers={...(token?{Authorization:`Bearer ${token}`}:{ }),...options.headers};
 const response=await fetch(origin+path,{...options,headers,redirect:'manual',signal:AbortSignal.timeout(10000)});const text=await response.text();safe(text);
 assert.equal(response.status,status,'unexpected native HTTP status '+path+' '+JSON.stringify(Object.keys(options.headers??{})));
 if(path.startsWith('/api/operator/v2/'))assert.equal(response.headers.get('cache-control'),'no-store','operator response can be cached');
 return {value:text?JSON.parse(text):null,text};
}
async function page(kind,query='',status=200,token=admin,options={}){return(await request(`/api/operator/v2/${kind}${query}`,status,token,options)).value?.data;}
async function all(kind,token=admin){let cursor=null,first,rows=[],pages=0;do{const p=await page(kind,cursor?'?cursor='+encodeURIComponent(cursor):'',200,token);assert(p.rows.length<=25&&!p.truncated);if(!first)first=p;else assert(p.snapshotId===first.snapshotId&&p.sourceRevision===first.sourceRevision&&p.expiresAt===first.expiresAt);rows.push(...p.rows);cursor=p.nextCursor;assert(++pages<=164);}while(cursor);assert.equal(new Set(rows.map(r=>r.rowId)).size,rows.length);return {first,rows,pages};}
async function hashes(path){const out={};async function walk(current){for(const item of await readdir(current,{withFileTypes:true})){const file=join(current,item.name);if(item.isDirectory())await walk(file);else if(item.isFile())out[file.slice(path.length)]=createHash('sha256').update(await readFile(file)).digest('hex');}}await walk(path);return out;}
async function start(mode){const work=join(root,'work-'+mode);await mkdir(work,{mode:0o700});const env={...platform,PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_BROWSER_SESSION_TTL_SECONDS:'2'};for(const [name,value]of roles.slice(0,mode==='disabled'?0:mode==='read-only'?1:7))env[name]=value;owner=fixture(join(bin,'lasso-gateway'),[work,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],env);origin=await owner.ready;return work;}
async function close(){if(owner){assert.equal(await owner.close(),true,'native owner teardown unconfirmed');owner=null;}}
try{
 await mkdir(join(catalog,'demo'),{recursive:true});await writeFile(join(catalog,'demo','service.json'),JSON.stringify({id:'demo',name:'Demo',env:{PRIVATE_VALUE:privateValue},description:privateValue}));
 for(const mode of ['disabled','read-only','guarded']){
  const work=await start(mode);const before=await hashes(work);
  const security=await all('security');assert.equal(security.rows.length,32);assert.equal(security.pages,2);
  const auth=(await request('/api/runtime/security')).value.auth;assert.ok(isDeepStrictEqual(security.rows,projectAdminSecurity(auth)),'reference security projection mismatch');
  const observed=await all('security',observer);assert.ok(isDeepStrictEqual(observed.rows.find(r=>r.kind==='current_actor').permissions,['workspace:read']));
  const mcp=await all('mcp');const status=mcp.rows[0];assert.equal(status.mode,mode);assert.equal(status.enabled,mode!=='disabled');assert.equal(status.guardedToolsAvailable,mode==='guarded');
  const capabilities={policy:{operatingMode:mode,guardedToolsAvailable:mode==='guarded',durableOperationsAvailable:true},tools:[],resources:[],resourceTemplates:[]};
  if(mode!=='disabled')for(const [method,key]of [['tools/list','tools'],['resources/list','resources'],['resources/templates/list','resourceTemplates']]){const seen=new Set();for(const[,token]of roles.slice(0,mode==='read-only'?1:7)){const rpc=await request('/api/mcp',200,token,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({jsonrpc:'2.0',id:1,method,params:{}})});assert(!rpc.value.error);for(const descriptor of rpc.value.result[key])if(!seen.has(descriptor.name)){seen.add(descriptor.name);capabilities[key].push(descriptor);}}}
  assert.ok(isDeepStrictEqual(mcp.rows,projectAdminMcp(mode,mode==='disabled'?null:capabilities)),'actual native MCP descriptors differ from metadata projection');
  const cursor=security.first.nextCursor,query='?cursor='+encodeURIComponent(cursor);
  await page('security',query,409,observer);await page('mcp',query,409);await page('security','?cursor=wrong',400);await page('security','?limit=26',400);await page('security','?limit=1&limit=2',400);await page('security','?unknown=1',400);
  await page('security',query,401,null);await page('security',query,401,roles[0][1]);await page('security','',403,admin,{headers:{Origin:'https://invalid.example'}});await new Promise((resolve,reject)=>{const req=httpRequest(origin+'/api/operator/v2/security',{headers:{Host:'invalid.example',Authorization:`Bearer ${admin}`}},res=>{let text='';res.on('data',x=>text+=x);res.on('end',()=>{try{assert.equal(res.statusCode,403);assert.equal(res.headers['cache-control'],'no-store');safe(text);resolve();}catch(e){reject(e);}});});req.on('error',reject);req.setTimeout(10000,()=>req.destroy(new Error('header refusal deadline')));req.end();});
  await page('security','',403,observer,{method:'POST',headers:{'content-type':'application/json'},body:'{}'});
  const large=await fetch(origin+'/api/operator/v2/security',{method:'POST',headers:{Authorization:`Bearer ${admin}`,'content-type':'application/json'},body:'"'+'x'.repeat(70000)+'"',signal:AbortSignal.timeout(10000)});assert.equal(large.status,413);assert.equal(large.headers.get('cache-control'),'no-store');safe(await large.text());
  const login=async()=>{const value=await request('/api/runtime/auth/local',200,null,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({method:'token',token:admin})});return value.value.session.token;};
  const browser1=await login(),browser2=await login();await page('security',query,409,browser1);const browserPage=await page('security','',200,browser1);const browserQuery='?cursor='+encodeURIComponent(browserPage.nextCursor);await page('security',browserQuery,409,browser2);await request('/api/runtime/auth/logout',200,browser1,{method:'POST'});await page('security',browserQuery,401,browser1);const expiring=await page('security','',200,browser2);await delay(2100);await page('security','?cursor='+encodeURIComponent(expiring.nextCursor),401,browser2);
  const rustCounts={};for(const kind of ['security','mcp']){const text=execFileSync(probe,['explorer',kind],{env:{...platform,PATH:'',FLEET_TEST_ORIGIN:origin,FLEET_TEST_ADMIN_TOKEN:admin},encoding:'utf8',timeout:20000,maxBuffer:1<<20});safe(text);const value=JSON.parse(text);assert(value.projectionOnly&&!value.effectsVerified);assert.equal(value.count,kind==='security'?security.rows.length:mcp.rows.length);rustCounts[kind]=value.count;}
  if(go){assert(isAbsolute(go)&&isAbsolute(goModule)&&isAbsolute(overlay));execFileSync(go,['test','-overlay',overlay,'./internal/api','-run','^TestNative2450MetadataReaders$','-count=1'],{cwd:goModule,env:{...platform,PATH:'',HOME:process.env.HOME,GOMODCACHE:process.env.GOMODCACHE??join(process.env.HOME,'go/pkg/mod'),GOCACHE:join(root,'go-cache'),CGO_ENABLED:'0',FLEET_TEST_ORIGIN:origin,FLEET_TEST_ADMIN_TOKEN:admin,METADATA_GO_RESULT:join(root,'go-result.json'),METADATA_EXPECT_MCP:String(mcp.rows.length)},encoding:'utf8',timeout:120000,maxBuffer:1<<20});const result=JSON.parse(await readFile(join(root,'go-result.json'),'utf8'));assert.equal(result.counts.security,32);assert.equal(result.counts.mcp,mcp.rows.length);}
  assert.ok(isDeepStrictEqual(before,await hashes(work)),'read/denial changed protected native state');
  if(mode==='guarded'){await delay(61000);await page('security',query,409);}
  await close();receipts.push({mode,security:security.rows.length,mcp:mcp.rows.length,actualRustClient:rustCounts,unchangedGoClient:Boolean(go),early413NoStore:true,browserIsolation:true});
 }
 done=true;console.log(JSON.stringify({classification:'actual-native-owner-metadata-and-clients',cases:receipts,sourceStateUnchanged:true,rawSecretsOmitted:true}));
}finally{await close();if(done)await rm(root,{recursive:true});else console.error('Retained controlled fixture',root);}
