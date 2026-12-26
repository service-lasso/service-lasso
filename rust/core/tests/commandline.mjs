// Independent previous-owner tokenizer over actual checked-in declarations.
import {deepStrictEqual,ok} from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {discoverServices} from '../../../dist/runtime/discovery/discoverServices.js';
import {parseCommandlineArgs,selectPlatformCommandline} from '../../../dist/runtime/execution/commandline.js';

const root=fileURLToPath(new URL('../../../services/',import.meta.url));
const services=await discoverServices(root);
const cases=[];
for(const {manifest} of services)if(manifest.commandline){
  for(const platform of ['linux','win32','darwin'])cases.push([{commandline:manifest.commandline},platform]);
}
const declarations=cases.length;
ok(declarations>=9,'expected real platform commandlines');
for(const value of [
  '', '   ', 'one two', 'one\t\nthree', 'joined" words"done', "single 'two words'",
  String.raw`"C:\Program Files\Example\bin" "say \"yes\"" "a\\b"`,
  '😀 \ufeff x\u0085y', '"" a "" b', '"; echo still data" && $(example) | end',
]){
  cases.push([{commandline:{default:value}},'linux']);
  cases.push([{commandline:{linux:value,default:'fallback'}},'linux']);
}
// Action-level selection occurs before the mode check in the run API.
for(const platform of ["linux","win32","darwin"]){
  for(const mode of ["handler","command"]){
    for(const commandline of [
      {[platform]:'"/pinned directory/service" capture',default:"other exit"},
      {default:"/pinned/service fallback"},
      {[platform]:"",default:"/must/not/run"},
      {absent:"not selected"},
    ])cases.push([{mode,commandline},platform]);
  }
}
const expected=cases.map(([m,platform])=>{
  const line=selectPlatformCommandline(m.commandline,platform);
  return line?parseCommandlineArgs(line):null;
});
const actual=JSON.parse(execFileSync(process.argv[2],[],{input:JSON.stringify(cases),encoding:'utf8',timeout:15000}));
deepStrictEqual(actual,expected);
console.log(JSON.stringify({ok:true,declarations,total:cases.length}));
const {buildEndpointVariables}=await import('../../../dist/runtime/operator/endpoints.js');
const selected=services.filter(s=>s.manifest.endpoints?.length);
ok(selected.length>=3);
const projections=selected.map(s=>Object.fromEntries(buildEndpointVariables(s).map(({key,value})=>[key,value])));
const native=JSON.parse(execFileSync(process.argv[3],[],{encoding:'utf8',timeout:15000,
  input:JSON.stringify(selected.map(s=>({endpoints:s.manifest.endpoints})))}));
deepStrictEqual(native,projections);
console.log(JSON.stringify({ok:true,endpointServices:selected.length,selectors:projections.reduce((sum,o)=>sum+Object.keys(o).length,0)}));
