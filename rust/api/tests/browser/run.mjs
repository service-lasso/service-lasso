// SPEC-2245 B1..B4: actual disposable Chromium and no-Node native gateway.
import assert from 'node:assert/strict';
import {spawn, execFileSync} from 'node:child_process';
import {mkdtemp, mkdir, writeFile, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join, isAbsolute} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
const bin = process.argv[2];
assert.ok(bin && isAbsolute(bin), 'ABSOLUTE_BIN_DIR required');
const root = await mkdtemp(join(tmpdir(), 'lasso-browser-'));
let gateway, browser, gatewayExit;
const credential = () => randomBytes(32).toString('hex');
const admin = credential(), observer = credential();
try {
  // Pinned test-only tooling, automatically acquired outside the product tree.
  const progress = process.argv[3] === '--combined' ? ['ignore', 2, 2] : 'inherit';
  const tooling = join(root, 'tooling');
  execFileSync('npm', ['install', '--prefix', tooling, '--ignore-scripts', '--no-audit', '--no-fund', 'playwright@1.66.1'], {stdio:progress});
  process.env.PLAYWRIGHT_BROWSERS_PATH = join(root, 'browsers');
  execFileSync(process.execPath, [join(tooling,'node_modules/playwright/cli.js'), 'install', 'chromium'], {stdio:progress});
  if (process.argv[3] === '--combined') {
    for (const suite of ['operator-login', 'managed-provisioning']) {
      const script = fileURLToPath(new URL(`../../../acceptance/${suite}.mjs`, import.meta.url));
      execFileSync(process.execPath, [script, bin, tooling, ...process.argv.slice(4)], {stdio:'inherit', timeout:240000});
    }
  }
  const {chromium} = await import(pathToFileURL(join(tooling,'node_modules/playwright/index.mjs')));
  const work = join(root,'work'), services = join(root,'services');
  await mkdir(work, {mode:0o700});
  await mkdir(join(services,'demo'), {recursive:true});
  await writeFile(join(services,'demo/service.json'), JSON.stringify({id:'demo',name:'Demo',executable:join(bin,'examples/log-emitter'),args:[]}));
  gateway = spawn(join(bin,'lasso-gateway'), [work,services,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')], {
    env:{PATH:'',SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer,LASSO_BROWSER_SESSION_TTL_SECONDS:'3'},stdio:['pipe','pipe','inherit']
  });
  gatewayExit = new Promise(resolve => {
    gateway.once('exit', (code, signal) => resolve({code, signal}));
    gateway.once('error', () => resolve({code:null, signal:'spawn-error'}));
  });
  const lines = createInterface({input:gateway.stdout});
  const [line] = await once(lines,'line',{signal:AbortSignal.timeout(15000)});
  const origin = JSON.parse(line).api;
  browser = await chromium.launch({headless:true});
  const context = await browser.newContext();
  const page = await context.newPage();
  // A disposable client fixture, not a substitute for the separately shipped Admin UI.
  await page.route(origin+'/browser-fixture', route => route.fulfill({contentType:'text/html',body:'<!doctype html><title>Native authentication proof</title><form><input name="token" type="password"><button>Sign in</button></form><output></output><script>document.querySelector("form").onsubmit=async e=>{e.preventDefault();const response=await fetch("/api/runtime/auth/local",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify({method:"token",token:document.querySelector("input").value})});document.querySelector("input").value="";const result=await response.json();window.sessionToken=result.session?.token;document.querySelector("output").textContent=String(response.status);}</script>'}));
  await page.goto(origin+'/browser-fixture');
  const login = async token => {
    await page.locator('output').evaluate(el=>el.textContent='');
    await page.locator('input').fill(token);
    await page.locator('button').click();
    await page.waitForFunction(()=>document.querySelector('output').textContent !== '');
    return page.locator('output').textContent();
  };
  const request = (path, method='GET', token=null) => page.evaluate(async ({path,method,token})=>{
    const r=await fetch(path,{method,headers:{'x-service-lasso-admin-token':token??window.sessionToken}});
    return {status:r.status,body:await r.text(),cacheControl:r.headers.get("cache-control")};
  },{path,method,token});
  assert.equal((await request('/api/services','GET','invalid')).status,401);
  assert.equal(await login(credential()),'401');
  assert.equal(await login(observer),'200');
  const observerSession=await page.evaluate(()=>window.sessionToken);
  assert.ok(typeof observerSession === 'string' && observerSession.length >= 32 && observerSession !== observer, 'issued session must be opaque and distinct');
  const read=await request('/api/services');
  assert.equal(read.status,200);
  assert.ok(read.body.includes('demo'));
  assert.equal((await request('/api/services/demo/start','POST')).status,403);
  for (const expected of [200,401]) {
    const logout = await request('/api/runtime/auth/logout','POST');
    assert.equal(logout.status,expected);
    assert.equal(logout.cacheControl,'no-store');
  }
  assert.equal((await request('/api/services','GET',observerSession)).status,401);
  assert.equal(await login(admin),'200');
  assert.equal((await request('/api/services')).status,200);
  await new Promise(resolve=>setTimeout(resolve,3100));
  assert.equal((await request('/api/services')).status,401);
  // Foreign origin is rejected by the actual gateway before authentication;
  // a real foreign browser page additionally receives no CORS access.
  const rejected=await fetch(origin+'/api/runtime/auth/local',{method:'POST',headers:{origin:'http://127.0.0.1:1','content-type':'application/json'},body:JSON.stringify({method:'token',token:admin})});
  assert.equal(rejected.status,403);
  await page.route('http://127.0.0.1:17821/foreign',route=>route.fulfill({contentType:'text/html',body:'<!doctype html><title>Foreign origin</title>'}));
  await page.goto('http://127.0.0.1:17821/foreign');
  assert.equal(await page.evaluate(async target=>{try{await fetch(target+'/api/services');return false;}catch{return true;}},origin),true);
  for(const secret of [admin,observer,observerSession]) assert.ok(!read.body.includes(secret));
} finally {
  try {
    try { await browser?.close(); }
    finally {
      if(gateway){
        gateway.stdin.end();
        let timeout;
        const result = await Promise.race([
          gatewayExit,
          new Promise(resolve => { timeout=setTimeout(()=>resolve(null),10000); })
        ]);
        clearTimeout(timeout);
        if(result === null){
          gateway.kill('SIGKILL');
          throw new Error('native gateway did not shut down within 10 seconds');
        }
        assert.ok(result.code === 0 && result.signal === null, 'native gateway must exit cleanly');
      }
    }
  } finally { await rm(root,{recursive:true,force:true}); }
}

if (process.argv[3] === '--combined') {
  console.log(JSON.stringify({suite:'token-session',ok:true,qualified:false,chromium:true,
    login:true,observerDenied:true,logout:true,expiry:true,originDenied:true,cleanShutdown:true}));
} else console.log('PASS SPEC-2245: real Chromium sign-in, authenticated read, permission denial, logout revocation, expiry, cross-origin refusal and clean native shutdown');
