// G3 only: actual reference export rendering, never provider/receipt adoption.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdtemp,readFile,readdir,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute} from 'node:path';
import {fileURLToPath} from 'node:url';
import {buildServiceVariables,collectServiceGlobalEnv} from '../../dist/runtime/operator/variables.js';
import {getLifecycleState,setLifecycleState,resetLifecycleState} from '../../dist/runtime/lifecycle/store.js';
const binary=process.argv[2];assert.ok(binary&&isAbsolute(binary));
const root=await mkdtemp(join(tmpdir(),'sl2267-exports-'));let passed=false;
const canonical=map=>Object.fromEntries(Object.entries(map).sort(([a],[b])=>a<b?-1:a>b?1:0));
const digest=map=>createHash('sha256').update(JSON.stringify(canonical(map))).digest('hex');
const frames=[],expected=[];let totalExports=0,unresolvedUnusedReferenceVariables=0;
function add(caseId,manifest,shared={},runtime={}) {
  const serviceRoot=join(root,manifest.id.replaceAll('@','provider-'));
  const service={manifest,serviceRoot,manifestPath:join(serviceRoot,'service.json')};
  const state=getLifecycleState(manifest.id);
  state.installArtifacts.artifact={sourceType:'github',repo:'qualification/fixture',channel:null,tag:'fixture-v1',assetName:'fixture',assetUrl:'https://example.invalid/fixture',archiveType:'zip',archivePath:join(root,'unacquired.zip'),extractedPath:join(root,'synthetic-artifact',manifest.id.replaceAll('@','provider-')),command:'bin/fixture-command',args:[],checksum:null};
  setLifecycleState(manifest.id,state);
  const ports={...(manifest.ports??{}),...runtime};
  const values=collectServiceGlobalEnv(service,shared,ports);
  const selectors={};
  if(Object.keys(manifest.globalenv??{}).length) {
    const needed=new Set(Object.values(manifest.globalenv).flatMap(value=>[...value.matchAll(/\$\{([^}]+)\}/g)].map(m=>m[1])));
    for(const entry of buildServiceVariables(service,shared,ports).variables) {
      if(needed.has(entry.key)&&!Object.hasOwn(selectors,entry.key))selectors[entry.key]=entry.value;
      else if(!needed.has(entry.key)&&entry.value.includes('${'))unresolvedUnusedReferenceVariables++;
    }
  }
  frames.push({caseId,manifest,selectors});
  expected.push({caseId,exports:Object.keys(values).length,sha256:digest(values)});totalExports+=Object.keys(values).length;
}
const env={PATH:'',HOME:root,...Object.fromEntries(['SystemRoot','SYSTEMROOT'].filter(k=>process.env[k]).map(k=>[k,process.env[k]]))};
function invoke(input){const result=spawnSync(binary,[],{input:JSON.stringify(input),encoding:'utf8',env,timeout:10000,maxBuffer:1048576});assert.ifError(result.error);return result;}
try {
  resetLifecycleState();
  const catalog=fileURLToPath(new URL('../../services/',import.meta.url));
  const names=(await readdir(catalog,{withFileTypes:true})).filter(e=>e.isDirectory()).map(e=>e.name).sort();
  const manifests=[];
  for(const name of names){const manifest=JSON.parse(await readFile(join(catalog,name,'service.json'),'utf8'));manifests.push(manifest);add('catalog:'+name,manifest);}
  assert.equal(manifests.length,17);
  add('manifest-precedence',{id:'generated',env:{MARKER:'local'},globalenv:{PUBLIC:'${MARKER}'}},{MARKER:'shared'});
  add('literal-data',{id:'literal',env:{VALUE:'literal ; $(not-executed) | "quoted" ü'},globalenv:{PUBLIC:'${VALUE}',EMPTY:''}});
  add('root-and-data',{id:'paths',globalenv:{ROOT:'${SERVICE_ROOT}',DATA:'${SERVICE_DATA_PATH}',ARTIFACT:'${SERVICE_ARTIFACT_ROOT}',COMMAND:'${SERVICE_ARTIFACT_COMMAND}'}});
  add('independent-first',{id:'first',globalenv:{VALUE:'${SHARED}'}},{SHARED:'first'});
  add('independent-second',{id:'second',globalenv:{VALUE:'${SHARED}'}},{SHARED:'second'});
  const positive=invoke(frames);
  if(positive.status!==0)for(const frame of frames){const bad=invoke([frame]);if(bad.status!==0){const reason=['invalid selector frame','unresolved selector frame','unsupported export selector','unresolved export selector','export frame limit','invalid export declarations'].find(r=>bad.stderr===`Error: ${r}\n`)??'unclassified_refusal';console.error('Private export fixture refused',frame.caseId,reason);}}
  assert.equal(positive.status,0,'native export rendering refused');assert.deepEqual(JSON.parse(positive.stdout),expected);assert.equal(positive.stderr,'');
  let nativeRefusals=0;
  const refusals=[
    {manifest:{id:'ambient',globalenv:{VALUE:'${HOME}'}},selectors:{}},
    {manifest:{id:'missing',globalenv:{A:'ok',Z:'${MISSING}'}},selectors:{}},
    {manifest:{id:'broker',globalenv:{VALUE:'${sample.API_TOKEN}'}},selectors:{}},
    {manifest:{id:'broker-source',broker:{},globalenv:{VALUE:'literal'}},selectors:{}},
    {manifest:{id:'ambiguous',globalenv:{Path:'one',PATH:'two'}},selectors:{}},
    {manifest:{id:'cycle',globalenv:{A:'${A}'}},selectors:{A:'${B}',B:'${A}'}},
    {manifest:{id:'limit',globalenv:{A:'x'.repeat(32769)}},selectors:{}},
  ];
  for(const [i,row]of refusals.entries()) {
    const bad=invoke([frames[0],{caseId:'refusal-'+i,...row}]);assert.equal(bad.status,1);assert.equal(bad.stdout,'');assert.ok(!bad.stderr.includes(root));nativeRefusals++;
  }
  // Native portability/privacy guards intentionally exceed reference rendering.
  const portable={id:'portable',globalenv:{Path:'one',PATH:'two'}};
  const service={manifest:portable,serviceRoot:root,manifestPath:join(root,'service.json')};
  assert.deepEqual(collectServiceGlobalEnv(service),{Path:'one',PATH:'two'});
  passed=true;console.log(JSON.stringify({ok:true,scope:'private-per-service-export-rendering',catalogCases:manifests.length,generatedCases:frames.length-manifests.length,exports:totalExports,nativeRefusals,referenceDisagreements:['case-ambiguous-export-names-refused'],selectorFrames:'reference-generated-qualification-only',unresolvedUnusedReferenceVariables,verifiedReceipts:false,consumerWiring:false,managedLaunch:false,generatedWrites:false}));
} finally {resetLifecycleState();if(passed)await rm(root,{recursive:true,force:true});else console.error('Retained private export proof',root);}
