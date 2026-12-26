import assert from 'node:assert/strict';
import test from 'node:test';
import {spawnSync} from 'node:child_process';
import {mkdtempSync,existsSync,lstatSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,dirname,basename,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
for(const script of ['calendar-api.mjs','calendar-legacy.mjs'])test(script+' retains and reports a preparation failure before cleanup',()=>{
  const missing=mkdtempSync(join(tmpdir(),'lasso-calendar-missing-tools-'));let retained;
  try{
    const args=[fileURLToPath(new URL(script,import.meta.url)),missing];if(script==='calendar-legacy.mjs')args.push(missing);
    const child=spawnSync(process.execPath,args,{encoding:'utf8',timeout:20000});
    assert.equal(child.error,undefined,'the owned controller must actually exit');assert.equal(child.signal,null);assert.notEqual(child.status,0);
    assert.match(child.stderr,/native private workspace creation failed/);assert.ok(!child.stdout.includes('"ok":true'));
    retained=child.stderr.match(/^Retained generated calendar fixture pending confirmed cleanup: (.+)$/m)?.[1].trim();
    assert.ok(retained,'retained root must be reported before fallible cleanup');
    assert.equal(resolve(dirname(retained)),resolve(tmpdir()));assert.ok(basename(retained).startsWith('lasso-2279-calendar-'));
    assert.ok(existsSync(retained));assert.ok(lstatSync(retained).isDirectory()&&!lstatSync(retained).isSymbolicLink());
    // No native tool existed in this owned directory, so preparation could not
    // have launched a runtime. Only this expected test's retained root is removed.
    rmSync(retained,{recursive:true});retained=undefined;
  }finally{rmSync(missing,{recursive:true});if(retained)console.error('Retained unexpected calendar preparation evidence: '+retained);}
});
