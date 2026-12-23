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
const expected=cases.map(([m,platform])=>{
  const line=selectPlatformCommandline(m.commandline,platform);
  return line?parseCommandlineArgs(line):null;
});
const actual=JSON.parse(execFileSync(process.argv[2],[],{input:JSON.stringify(cases),encoding:'utf8',timeout:15000}));
deepStrictEqual(actual,expected);
console.log(JSON.stringify({ok:true,declarations,total:cases.length}));
