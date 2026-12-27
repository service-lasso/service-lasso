import test from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const script=fileURLToPath(new URL('./release-host.mjs',import.meta.url));
const triples={'linux-x64':'x86_64-unknown-linux-gnu','darwin-x64':'x86_64-apple-darwin','darwin-arm64':'aarch64-apple-darwin'};
const current=process.platform+'-'+process.arch,other=Object.keys(triples).find(k=>k!==current);
function run(args){const p=spawnSync(process.execPath,[script,...args],{encoding:'utf8',timeout:15000,maxBuffer:65536});assert.ifError(p.error);assert.equal(p.signal,null);return p;}
test('actual Node and Rust host must match the closed declared row',()=>{
 const p=run([current,triples[current]??'unsupported']);assert.equal(p.status,0,p.stderr);
 assert.deepEqual(JSON.parse(p.stdout),{target:current,triple:triples[current],nodePlatform:process.platform,nodeArch:process.arch,rustHost:triples[current],hostMatched:true,qualified:false});
});
test('missing unknown swapped and mismatched host rows refuse without output',()=>{
 for(const args of [[],['unknown','unknown'],[current,'wrong'],[other,triples[other]],[current,triples[current],'extra'],[other,triples[current]]]){
  const p=run(args);assert.equal(p.status,2);assert.equal(p.stdout,'');assert.equal(p.stderr,'generated release host mismatch\n');
 }
});
