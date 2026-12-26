// Generated Linux filesystem qualification only; no Runtime/Inventory activation.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,readdirSync,mkdtempSync,mkdirSync,writeFileSync,lstatSync,readlinkSync,copyFileSync,symlinkSync,linkSync,rmSync} from 'node:fs';
import {resolve,dirname,join,relative} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync,execFileSync} from 'node:child_process';
import {pathToFileURL,fileURLToPath} from 'node:url';
assert.equal(process.platform,'linux');assert.equal(process.argv.length,4);
const [native,reference]=process.argv.slice(2).map(p=>resolve(p));
const sourceRoot=fileURLToPath(new URL('../..',import.meta.url)), referenceRoot=resolve(dirname(reference),'../../..');
const sha=raw=>createHash('sha256').update(raw).digest('hex'),hash=p=>sha(readFileSync(p));
const canonical=p=>sha(readFileSync(p,'utf8').replaceAll('\r\n','\n'));
assert.equal(canonical(join(referenceRoot,'src/runtime/discovery/discoverServices.ts')),'e9ca88adb201e88102e5038be9ecd9ede389d5deb0079ea2d095be749da5a938');
assert.equal(canonical(join(referenceRoot,'src/runtime/discovery/validateManifest.ts')),'5dd563508bb6092cf9b2823fa9557e3a627140dc4c6feb2d48c3ed65eca7ac7f');
assert.equal(canonical(join(referenceRoot,'package-lock.json')),'6ea5923c281245b9ac7f0c07bf87bb766ac1e8a2fadb66457f22d7706fe39b77');
const git=(...args)=>{const p=spawnSync('git',args,{cwd:sourceRoot,encoding:'utf8'});assert.equal(p.status,0);return p.stdout.trim();};
const source=git('rev-parse','HEAD');assert.equal(git('status','--porcelain'),'');
const identities={native:hash(native),reference:hash(reference)};
const {discoverServices}=await import(pathToFileURL(reference));
const root=mkdtempSync(join(tmpdir(),'manifest-discovery-'));let complete=false,accepted=0,refused=0,nativeSafety=0,nativeOnly=0;
const service=(p,id,value={id,name:'Generated '+id})=>{mkdirSync(join(p,id));writeFileSync(join(p,id,'service.json'),typeof value==='string'?value:JSON.stringify({description:'Generated discovery fixture',...value}));};
function snapshot(p){const out=[];function visit(path,name){const s=lstatSync(path);out.push([name,s.dev,s.ino,s.mode,s.uid,s.gid,s.nlink,s.size,s.mtimeMs,s.ctimeMs,s.isFile()?hash(path):s.isSymbolicLink()?readlinkSync(path):null]);if(s.isDirectory())for(const child of readdirSync(path).sort())visit(join(path,child),name+'/'+child);}visit(p,'');return out;}
async function trial(name,seed,safety=false){
 const p=join(root,name);mkdirSync(p);writeFileSync(join(p,'DISCOVERY-QUALIFICATION'),'generated-manifest-discovery-v1\n');seed(p);
 const before=snapshot(p);let expected=null;
 try{if(safety!=='native-only')expected=(await discoverServices(p)).map(row=>({...row,manifestPath:relative(p,row.manifestPath).split('\\').join('/'),serviceRoot:relative(p,row.serviceRoot).split('\\').join('/')}));}catch{}
 if(expected)expected=JSON.parse(JSON.stringify(expected));
 if(['empty','all-shipped','locale-order','provenance','removed-custody'].includes(name))assert.ok(expected,name+' positive reference');
 if(name==='output-quota'){assert.ok(Buffer.byteLength(JSON.stringify(expected))>4*1024*1024);assert.ok(before.filter(r=>r[10]!==null).reduce((n,r)=>n+r[7],0)<4*1024*1024);}
 const result=spawnSync(native,[p],{env:{PATH:''},encoding:'utf8',timeout:5000,maxBuffer:8*1024*1024});
 assert.equal(result.error,undefined,name+' bounded native process');assert.equal(result.signal,null,name+' signal');
 assert.deepEqual(snapshot(p),before,name+' filesystem changed');
 if(safety==='native-only'){assert.notEqual(result.status,0,name+' native refusal');assert.equal(result.stdout,'');nativeOnly++;}
 else if(safety){assert.ok(expected,name+' reference must accept explicit native safety refusal');assert.notEqual(result.status,0,name+' native safety refusal');assert.equal(result.stdout,'');nativeSafety++;}
 else if(expected){assert.equal(result.status,0,name+' '+result.stderr);assert.deepEqual(JSON.parse(result.stdout),expected,name);accepted++;}
 else{assert.notEqual(result.status,0,name+' expected refusal');assert.equal(result.stdout,'');refused++;}
}
try{
 await trial('empty',()=>{});
 await trial('all-shipped',p=>{for(const row of readdirSync(join(referenceRoot,'services'),{withFileTypes:true})){if(row.isDirectory()&&row.name!=='.service-lasso-removed'){mkdirSync(join(p,row.name));copyFileSync(join(referenceRoot,'services',row.name,'service.json'),join(p,row.name,'service.json'));}}});
 await trial('locale-order',p=>{for(const id of ['z','a','a2','a1','@z','@a','a-2','a_1','a.1'])service(p,id);});
 await trial('provenance',p=>service(p,'service',{id:'service',name:'Provenance',version:' 1 ',artifact:{kind:'archive',source:{type:'github-release',repo:'owner/repo',tag:'v1'},platforms:{linux:{assetName:'z.zip',archiveType:'zip',sha256:'a'.repeat(64)},darwin:{assetName:'A.zip',archiveType:'zip',checksum:{assetName:'checksums.txt',algorithm:'sha256'}},default:{assetName:'z.zip',archiveType:'zip'}}}}));
 await trial('removed-custody',p=>{service(p,'okay');mkdirSync(join(p,'.service-lasso-removed'));writeFileSync(join(p,'.service-lasso-removed','service.json'),'invalid');writeFileSync(join(p,'ordinary-file'),'ignored');});
 await trial('missing-manifest',p=>mkdirSync(join(p,'missing')));
 await trial('malformed',p=>service(p,'bad','{'));
 await trial('mismatched-id',p=>service(p,'outer',{id:'inner',name:'Mismatch'}));
 await trial('invalid-known-tail',p=>{service(p,'a');service(p,'z',{id:'z',name:'Bad',terminal:{enabled:'yes'}});});
 await trial('hidden-directory',p=>service(p,'.hidden',{id:'.hidden',name:'Bad'}));
 await trial('fifo-manifest',p=>{mkdirSync(join(p,'fifo'));execFileSync('/usr/bin/mkfifo',[join(p,'fifo/service.json')]);},'native-only');
 await trial('manifest-alias',p=>{writeFileSync(join(p,'original'),JSON.stringify({id:'alias',name:'Alias',description:'Generated alias fixture'}));mkdirSync(join(p,'alias'));symlinkSync('../original',join(p,'alias/service.json'));},true);
 await trial('directory-alias',p=>{service(p,'original');symlinkSync('original',join(p,'alias'));},true);
 await trial('hardlinked-manifest',p=>{service(p,'linked');linkSync(join(p,'linked/service.json'),join(p,'second-link'));},true);
 await trial('case-alias',p=>{service(p,'same');service(p,'Same');},true);
 await trial('nonportable-name',p=>service(p,'com0'),true);
 await trial('input-quota',p=>{for(let i=0;i<7;i++)service(p,'s'+i,{id:'s'+i,name:'Quota',description:'x'.repeat(700000)});},true);
 await trial('output-quota',p=>{for(let i=0;i<1000;i++)service(p,'s'+i,{id:'s'+i,name:'Quota',description:'x'.repeat(3920)});},true);
 await trial('entry-quota',p=>{for(let i=0;i<1024;i++)writeFileSync(join(p,'file'+i),'ignored');},true);
 await trial('service-quota',p=>{for(let i=0;i<1001;i++)service(p,'s'+i);},true);
 assert.equal(hash(native),identities.native);assert.equal(hash(reference),identities.reference);assert.equal(git('status','--porcelain'),'');
 complete=true;console.log(JSON.stringify({classification:'generated-readonly-catalog-qualification',productionAdmission:false,source,identities,accepted,refused,nativeSafety,nativeOnly,filesystemUnchanged:true,remaining:['Windows filesystem','actual CLI/discovery admission','finite metadata safety limits']}));
}finally{if(complete)rmSync(root,{recursive:true});else console.error('Retained generated catalog qualification:',root);}
