// N2-A metadata parsing only. Catalog selection/acquisition authority is separate.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync} from 'node:fs';
import {dirname,resolve} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
assert.equal(process.argv.length,4);
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const hash=path=>sha(readFileSync(path));
const canonical=path=>sha(readFileSync(path,'utf8').replaceAll('\r\n','\n'));
const referenceRoot=resolve(dirname(reference),'../../..');
assert.equal(canonical(resolve(referenceRoot,'src/runtime/discovery/validateManifest.ts')),'5dd563508bb6092cf9b2823fa9557e3a627140dc4c6feb2d48c3ed65eca7ac7f');
assert.equal(canonical(resolve(referenceRoot,'package-lock.json')),'6ea5923c281245b9ac7f0c07bf87bb766ac1e8a2fadb66457f22d7706fe39b77');
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url));
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const nativeHash=hash(native),referenceHash=hash(reference);
const {validateServiceManifest}=await import(pathToFileURL(reference));
const header={id:'svc',name:'Service',description:'Generated artifact primitive',version:'1'};
const platform={assetName:' package.tar.gz ',archiveType:'tar.gz',command:' bin/runtime ',args:[' value ']};
const artifact={kind:'archive',source:{type:'github-release',repo:' owner/runtime ',tag:' v1 '},platforms:{default:platform}};
const copy=value=>structuredClone(value),cases=[];
const add=(name,value)=>cases.push({name,input:{...header,artifact:value}});
const mutate=(name,fn)=>{const a=copy(artifact);fn(a);add(name,a);};
add('absent',undefined);add('baseline',artifact);
for(const value of [null,false,42,'archive',[]]) add('invalid artifact '+String(value),value);
for(const value of [undefined,null,false,'Archive',' archive ']) mutate('kind '+String(value),a=>a.kind=value);
for(const value of [undefined,null,false,42,[]]) mutate('source '+String(value),a=>a.source=value);
for(const value of [undefined,null,false,'github_release',' github-release ']) mutate('source kind '+String(value),a=>a.source.type=value);
for(const value of [undefined,null,false,42,'',' ','\uFEFF','\uFEFFowner/runtime\uFEFF']) mutate('repo '+String(value),a=>a.source.repo=value);
for(const key of ['tag','channel','serviceManifestAssetUrl','api_base_url']) for(const value of [null,false,42,'',' \uFEFFmetadata\u0085 '])
 mutate('optional source '+key+' '+String(value),a=>a.source[key]=value);
for(const value of [undefined,null,false,[],{}]) mutate('platform collection '+String(value),a=>a.platforms=value);
for(const value of [null,false,42,[]]) mutate('platform record '+String(value),a=>a.platforms.default=value);
for(const value of [undefined,null,false,'ZIP',' zip ','tgz','zip']) mutate('archive type '+String(value),a=>a.platforms.default.archiveType=value);
for(const key of ['assetName','assetUrl','command']) for(const value of [null,false,42,'',' ','\uFEFF',' \uFEFFliteral\u0085 '])
 mutate('platform text '+key+' '+String(value),a=>a.platforms.default[key]=value);
mutate('asset URL only',a=>{delete a.platforms.default.assetName;a.platforms.default.assetUrl=' opaque-url ';});
mutate('no asset',a=>delete a.platforms.default.assetName);
for(const value of [undefined,null,false,'args',[],[' a ','\uFEFFb\uFEFF','\u0085'],['a',42]]) mutate('args '+String(value),a=>a.platforms.default.args=value);
for(const value of [null,false,42,'','a'.repeat(63),'a'.repeat(65),'g'.repeat(64),' \uFEFF'+'AB'.repeat(32)+'\uFEFF ']) mutate('direct digest '+String(value),a=>a.platforms.default.sha256=value);
for(const value of [null,false,42,[],{}, {algorithm:'SHA256',value:'a'},
 {algorithm:'sha256',value:'opaque checksum metadata'}, {algorithm:'sha256',assetName:' checksums.txt '},
 {algorithm:'sha256',value:'a',assetName:'checksums.txt'}, {algorithm:'sha256',value:' ',assetName:' '},
 {algorithm:'sha256',value:42,assetName:' checksums.txt '}, {algorithm:'sha256',value:' metadata ',assetName:false}])
 mutate('checksum '+JSON.stringify(value),a=>a.platforms.default.checksum=value);
mutate('independent metadata pins',a=>{a.platforms.default.sha256='AB'.repeat(32);a.platforms.default.checksum={algorithm:'sha256',value:'cd'.repeat(32)};});
mutate('ignored platform/source properties',a=>{a.source.future={value:true};a.platforms.default.future={value:true};});
for(const keys of [[' linux-x64 ','linux-x64'],['\uFEFF','default'],[' 10 ',' 2 ','default'],['01','1','0','4294967295','4294967294','default']])
 mutate('normalized keys '+JSON.stringify(keys),a=>a.platforms=Object.fromEntries(keys.map((key,i)=>[key,{...platform,assetName:'asset'+i}])));
// Preserve non-JavaScript textual key order on input to prove Object.entries semantics.
const rawPlatforms='{" 1 ":{"assetName":"first","archiveType":"zip"},"1":{"assetName":"numeric","archiveType":"zip"},"1 ":{"assetName":"last","archiveType":"zip"}," 2 ":{"assetName":"two","archiveType":"zip"}," 0 ":{"assetName":"zero","archiveType":"zip"}}';
const raw='{"id":"svc","name":"Service","description":"Raw key ordering","artifact":{"kind":"archive","source":{"type":"github-release","repo":"owner/runtime"},"platforms":'+rawPlatforms+'}}';
cases.push({name:'raw numeric index and trimmed alias ordering',input:JSON.parse(raw),raw});
const catalogInputs=[];
for(const entry of readdirSync(resolve(referenceRoot,'services'),{withFileTypes:true})) {
 if(!entry.isDirectory() || entry.name==='.service-lasso-removed')continue;
 const file=resolve(referenceRoot,'services',entry.name,'service.json'),bytes=readFileSync(file);
 catalogInputs.push([file,sha(bytes)]);cases.push({name:'actual '+entry.name,input:JSON.parse(bytes)});
}
let accepted=0,refused=0;
for(const {name,input,raw} of cases) {
 let expected;
 try {const result=validateServiceManifest(input,'qualified-service.json');expected=result.artifact===undefined?{}:{artifact:result.artifact};}
 catch {expected=null;}
 const result=spawnSync(native,['artifact'],{input:raw??JSON.stringify(input),encoding:'utf8',env:{PATH:''},timeout:10000,maxBuffer:8*1024*1024});
 assert.equal(result.signal,null,name);
 if(expected===null){assert.notEqual(result.status,0,name);assert.equal(result.stdout,'');refused++;}
 else{assert.equal(result.status,0,name+': '+result.stderr);assert.equal(result.stdout,JSON.stringify(expected)+'\n',name);accepted++;}
}
assert.equal(hash(native),nativeHash);assert.equal(hash(reference),referenceHash);
for(const [file,digest] of catalogInputs)assert.equal(hash(file),digest);
assert.equal(git('rev-parse','HEAD'),source);assert.equal(git('status','--porcelain'),'');
console.log(JSON.stringify({classification:'canonical-artifact-metadata-only',sourceRevision:source,
 referenceSourceRevision:'ee34693d626b2dbc6a45c6a0bbd46d8c18db7049',nativeSha256:nativeHash,referenceSha256:referenceHash,
 comparisons:cases.length,accepted,refused,realCatalogManifests:catalogInputs.length,
 completeManifestAdmission:false,acquisitionAuthorized:false,nativeDiscoveryEnabled:false,runtimeEnabled:false}));
