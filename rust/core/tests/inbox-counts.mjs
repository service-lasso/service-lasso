// Real previous-owner counter, including hidden errors and every closed bucket.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
const build=path.resolve(process.env.LASSO_REFERENCE_BUILD_ROOT??'dist');
const {countOperatorInboxItems}=await import(pathToFileURL(path.join(build,'runtime/operator/inbox.js')));
const kinds=['system','workflow','service','update','security','help','error'];
const severities=['info','success','warning','error','critical'];
const sources=['runtime','service','workflow','updater','broker','admin-ui','system'];
const metadata=[];
for(const type of kinds)for(const severity of severities)for(const source of sources){const i=metadata.length;metadata.push({type,severity,source,state:i%2?'read':'unread',visibility:i%3?'visible':'hidden'});}
function doc(items){const buckets=Array.from({length:4},()=>({}));items.forEach((item,i)=>{buckets[Math.floor(i/250)][createHash('sha256').update(String(i)).digest('hex')]=item;});return{schemaVersion:'service-lasso.native-inbox.v1',initialized:true,revision:items.length,capacityExceeded:false,items:buckets};}
const sets=[[],metadata,metadata.filter(v=>v.visibility==='hidden'),metadata.filter(v=>v.severity==='error'),metadata.map(v=>({...v,visibility:'hidden'})),metadata.map(v=>({...v,state:'read'}))];
const valid=sets.map(doc);
const invalid=[{...valid[0],initialized:false},{...valid[0],capacityExceeded:true},{...valid[0],schemaVersion:'foreign'},{...valid[0],items:[{['a'.repeat(64)]:{type:'service',severity:'error',source:'service',state:'unread',visibility:'visible',summary:'PRIVATE_MUST_NOT_PROJECT'}},{},{},{}]}];
const output=execFileSync(process.argv[2],[],{input:JSON.stringify([...valid,...invalid]),encoding:'utf8',timeout:15000});
assert.ok(!output.includes('PRIVATE_MUST_NOT_PROJECT'));
const actual=JSON.parse(output);
sets.forEach((items,i)=>assert.deepEqual(actual[i],{ok:true,value:{inbox:{counts:countOperatorInboxItems(items)}}}));
assert.ok(actual.slice(valid.length).every(v=>v.ok===false));
process.stdout.write(JSON.stringify({ok:true,comparisons:sets.length,closedMetadataRows:metadata.length,invalidSources:invalid.length})+'\n');
