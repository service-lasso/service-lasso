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
const base={id:'svc',name:'Service',description:'Generated command metadata'};
const cases=[{name:'absent fields',input:base}];
const add=(name,patch)=>cases.push({name,input:{...base,...patch}});
for(const value of [null,false,true,42,'',[],{}, {key:false},{key:42},{'':'.'},{' ':'.'},{' x ':'.',x:'.'}])add('shape '+JSON.stringify(value),{outputvarregex:value});
for(const key of ['x',' x ','\ufeffx\ufeff','\u0085x','__proto__','2',' 1 '])add('key '+JSON.stringify(key),{outputvarregex:{[key]:'.'}});
const patterns=['','a','(',')','[',']','{','}','*','a{2,1}','a{1000}','(?=a)+','(?<=a)+','(?<x>a)','(?<x>a)|(?<x>b)','(?<x>a)(?<x>b)',String.raw`\k<x>`,String.raw`(?<x>a)\k<x>`,String.raw`\1`,String.raw`\8`,String.raw`\c1`,String.raw`\c_`,String.raw`[\c1]`,String.raw`\u{1234}`,String.raw`\p{L}`,String.raw`[\p{L}]`,'[😀-😁]','😀','[😀]','(?i:a)','(?i-m:a)','(?<π>a)','(?<😀>a)',String.raw`(?<\u0061>x)|(?<a>y)`,String.raw`(?<\u{61}>x)|(?<a>y)`,String.raw`(?<𝒜>x)|(?<\u{1D49C}>y)`,String.raw`(?<\u{1D49C}>x)`,String.raw`(?<\uD835\uDC9C>x)`,String.raw`[(?<x>)]`];
const atoms=['a','b','.','^','$','[]','[^]','[a-z]',String.raw`\d`,String.raw`\w`,String.raw`\q`,String.raw`\0`,String.raw`\1`,'(a)','(?:a)','(?=a)','(?!a)','(?<=a)','(?<!a)','(?<name>a)',String.raw`\k<name>`,'😀'];
const quants=['','?','*','+','{0}','{1}','{2,3}','{2,1}','{,2}','{1,}','??','**','{x}'];
for(const atom of atoms)for(const quant of quants)patterns.push(atom+quant);
let seed=2466;const pick=a=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return a[seed%a.length]};
for(let i=0;i<2000;i++){let p='';for(let j=0;j<1+i%4;j++)p+=pick(atoms)+pick(quants);patterns.push(p);}
for(const name of ['a','a0','_','$','π','é','𝒜','𐐀','名字','😀']) {
 const slash=String.fromCharCode(92), escaped=Array.from(name,c=>slash+'u{'+c.codePointAt(0).toString(16)+'}').join('');
 for(const group of [name,escaped])for(const ref of [name,escaped])patterns.push('(?<'+group+'>a)'+slash+'k<'+ref+'>',slash+'k<'+ref+'>(?<'+group+'>a)','(?<'+group+'>a)|(?<'+ref+'>b)');
}
patterns.push(String.raw`\k<[😀-😁]>`,String.raw`[(?<𝒜>)]`,String.raw`[\k<𝒜>]`,String.raw`\(?<𝒜>`,String.raw`\k<(?<a>x)>`);
for(const pattern of new Set(patterns))add('pattern '+JSON.stringify(pattern),{outputvarregex:{VALUE:pattern}});
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory()||entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const normalized=validateServiceManifest(input,'qualified-service.json');expected=Object.fromEntries(['outputvarregex'].filter(key=>normalized[key]!==undefined).map(key=>[key,normalized[key]]));}
 catch {expected=null;}
 const result=spawnSync(native,['captures'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');assert(!result.stderr.includes('do-not-log-env-canary'));refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
const nativeEnvelope=[
 ['pattern byte quota',{outputvarregex:{VALUE:'a'.repeat(4097)}}],
 ['group quota',{outputvarregex:{VALUE:'(a)'.repeat(129)}}],
 ['nesting quota',{outputvarregex:{VALUE:'('.repeat(65)+'a'+')'.repeat(65)}}],
 ['alternative quota',{outputvarregex:{VALUE:Array(130).fill('a').join('|')}}],
 ['declaration quota',{outputvarregex:Object.fromEntries(Array.from({length:33},(_,i)=>['V'+i,'a']))}],
 ['total pattern quota',{outputvarregex:Object.fromEntries(Array.from({length:32},(_,i)=>['V'+i,'a'.repeat(1025)]))}]
];
for(const [name,patch] of nativeEnvelope){
 const input={...base,...patch};assert.ok(validateServiceManifest(input,'qualified-service.json'));
 const result=spawnSync(native,['captures'],{input:JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);assert.notEqual(result.status,0,name);assert.equal(result.stdout,'',name);assert.equal(result.stderr,'metadata normalization refused\n',name);
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'bounded-capture-syntax-declaration-only',sourceRevision:source,referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,comparisons:cases.length,accepted,refused,explicitNativeRefusals:nativeEnvelope.length,matchingExecuted:false,regressVersion:"0.12.0",regressChecksum:"32eef8b209c3c1c15dbad02c1f30f9539f00dc7253e0cbcdaae442a50a09d7c1",coreLockSha256:hash(resolve(sourceRoot,"rust/core/Cargo.lock")),realCatalogManifests:catalogInputs.length,completeManifestAdmission:false,environmentResolved:false,providerExecuted:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
