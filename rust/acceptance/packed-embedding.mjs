// Stage only an ordinary local package. No release token or publication.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtemp,mkdir,readFile,writeFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,isAbsolute,resolve} from 'node:path';
import {getNpmCommand} from '../../scripts/npm-command-lib.mjs';
import {stagePublishedPackage,verifyOrdinaryPackedPayload} from '../../scripts/publish-package-lib.mjs';

const bin=process.argv[2];
assert.ok(bin&&isAbsolute(bin));
const repoRoot=resolve(import.meta.dirname,'../..');
const temp=await mkdtemp(join(tmpdir(),'lasso-packed-'));
const consumer=join(temp,'consumer');
let receipt;
try {
  const staged=await stagePublishedPackage({repoRoot,outputRoot:join(temp,'stage'),releaseMetadataToken:''});
  const payload=await verifyOrdinaryPackedPayload({repoRoot,packageArchivePath:staged.packageArchivePath});
  assert.equal(payload.catalogEntries,2);
  await mkdir(consumer);
  await writeFile(join(consumer,'package.json'),JSON.stringify({private:true,type:'module'}));
  const installer=getNpmCommand(['install','--ignore-scripts','--no-fund','--no-audit',staged.packageArchivePath]);
  execFileSync(installer.command,installer.args,
    {shell:false,cwd:consumer,timeout:180000,stdio:'pipe'});
  const pkg=join(consumer,'node_modules/@service-lasso/service-lasso');
  const metadata=JSON.parse(await readFile(join(pkg,'package.json'),'utf8'));
  assert.equal(metadata.name,'@service-lasso/service-lasso');
  assert.equal(metadata.version,staged.manifest.version);
  assert.ok(typeof metadata.version==='string' && metadata.version.length>0);
  for(const file of ['index.js','index.d.ts','native.js']){
    const source=await readFile(join(repoRoot,'packages/core',file),'utf8');
    assert.equal(await readFile(join(pkg,file),'utf8'),source.replaceAll('../../dist/','./dist/'));
  }
  await writeFile(join(consumer,'client.mts'),[
    'import {createRuntime,startApiServer,startRuntimeApp, type NativeOptions, type NativeServer} from "@service-lasso/service-lasso";',
    'declare const options: NativeOptions;',
    'const server: NativeServer = await startApiServer(options);',
    'const runtime: "native" = (await createRuntime(options)).mode;',
    'const app: NativeServer = (await startRuntimeApp(options)).apiServer;',
    'const old: "development" = (await startRuntimeApp()).mode;',
    'await Promise.all([app.stop(),server.stop()]);',
  ].join('\n'));
  execFileSync(process.execPath,[join(repoRoot,'node_modules/typescript/bin/tsc'),
    '--noEmit','--strict','--skipLibCheck','--module','nodenext','--target','es2022','client.mts'],
    {cwd:consumer,timeout:60000,stdio:'inherit'});
  const original=await readFile(new URL('./embedded.mjs',import.meta.url),'utf8');
  const installed=original.replace('../../packages/core/index.js','@service-lasso/service-lasso');
  assert.notEqual(original,installed);
  await writeFile(join(consumer,'trial.mjs'),installed);
  const result=JSON.parse(execFileSync(process.execPath,['trial.mjs',...process.argv.slice(2,4)],
    {cwd:consumer,timeout:120000,encoding:'utf8',env:{PATH:process.env.PATH,HOME:consumer}}));
  assert.equal(result.ok,true);
  assert.equal(result.launches,3);
  assert.equal(result.revokedAfterRestart,2);
  assert.equal(result.exports.length,6);
  receipt={ok:true,installed:true,versionMatched:true,payload,result};
}finally{
  if(receipt)await rm(temp,{recursive:true,force:true});
  else console.error('Retained failed packed embedding trial',temp);
}
console.log(JSON.stringify(receipt));
