// Partial dependency/command metadata. Nothing is resolved, exported or executed.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync} from 'node:fs';
import {dirname,resolve} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,4);
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const sha=bytes=>createHash('sha256').update(bytes).digest('hex'),hash=path=>sha(readFileSync(path));
const canonical=path=>sha(readFileSync(path,'utf8').replaceAll('\r\n','\n'));
const referenceRoot=resolve(dirname(reference),'../../..');
assert.equal(canonical(resolve(referenceRoot,'src/runtime/discovery/validateManifest.ts')),'5dd563508bb6092cf9b2823fa9557e3a627140dc4c6feb2d48c3ed65eca7ac7f');
assert.equal(canonical(resolve(referenceRoot,'package-lock.json')),'6ea5923c281245b9ac7f0c07bf87bb766ac1e8a2fadb66457f22d7706fe39b77');
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const nativeHash=hash(native),referenceHash=hash(reference);
const {validateServiceManifest}=await import(pathToFileURL(reference));
const base={id:'svc',name:'Service',description:'Bounded native refusal'};
let nested=0;for(let i=0;i<33;i++)nested=[nested];
const cases=[
 ['duplicate keys','{"id":"svc","name":"Service","description":"Bounded native refusal","version":"first","version":"last"}'],
 ['unpaired surrogate name',String.raw`{"id":"svc","name":"\ud800","description":"Bounded native refusal"}`],
 ['ignored overflowing number','{"id":"svc","name":"Service","description":"Bounded native refusal","ignored":1e999}'],
 ['object quota',JSON.stringify({...base,...Object.fromEntries(Array.from({length:257},(_,i)=>['extra'+i,i]))})],
 ['array quota',JSON.stringify({...base,ignored:Array(4097).fill(0)})],
 ['depth quota',JSON.stringify({...base,ignored:nested})],
 ['string quota',JSON.stringify({...base,ignored:'x'.repeat(1024*1024+1)})],
 ['byte quota',JSON.stringify({...base,ignored:'x'.repeat(4*1024*1024)})],
];
for(const [name,raw] of cases) {
 const input=JSON.parse(raw);
 validateServiceManifest(input,'qualified-service.json');
 const result=spawnSync(native,[],{input:raw,encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);assert.notEqual(result.status,0,name);
 assert.equal(result.stdout,'',name);assert.equal(result.stderr,'metadata normalization refused\n',name);
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'explicit-native-input-refusals',sourceRevision:source,
 referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,
 referenceSha256:referenceHash,referenceAcceptedNativeRefused:cases.length,cases:cases.map(([name])=>name),
 completeManifestParity:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
