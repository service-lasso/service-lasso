// Chromium lifecycle owned by the generated enrollment controller. No live profile.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {once} from 'node:events';
import {isAbsolute} from 'node:path';

const key='service-lasso.local-operator-session';
const required=['/api/setup/status','/api/runtime/security','/api/runtime/auth/local',
  '/api/dashboard','/api/dashboard/services','/api/operator/inbox/counts',
  '/api/runtime/instance','/api/network','/api/metrics',
  '/api/services/%40secretsbroker/operations/telemetry'];
const credential=()=>randomBytes(32).toString('hex');
const bounded=async(promise,ms)=>{
  let timer;
  try{return await Promise.race([promise,new Promise((_,reject)=>{
    timer=setTimeout(()=>reject(new Error('Admin teardown deadline')),ms);
  })]);}finally{clearTimeout(timer);}
};
export async function stopBrowser(owner,grace=8000,force=4000){
  const child=owner.process();
  const exited=()=>child.exitCode!=null||child.signalCode!=null;
  const confirm=async()=>{
    if(!exited())await once(child,'exit',{signal:AbortSignal.timeout(force)});
    assert.ok(exited());
  };
  try{
    await bounded(owner.close(),grace);
    await confirm();
    return 'closed';
  }catch{
    try{
      if(!exited())await bounded(owner.kill(),force);
      await confirm();
      return 'forced';
    }catch{return 'unconfirmed';}
  }
}
export function browserTrial({chromium,startServiceAdminServer,distDir}) {
  assert.ok(isAbsolute(distDir));
  let prior=null,retained=false,failure=null;
  const launches=[];
  async function exercise({api,observer}) {
    assert.match(api,/^http:\/\/127\.0\.0\.1:\d+$/);
    assert.ok(launches.length<2);
    const server=await startServiceAdminServer({
      port:0,host:'127.0.0.1',nativeSessions:true,runtimeApiBaseUrl:api,distDir,
    });
    let owner,page,responses;
    let step="launch";
    try{
      owner=await chromium.launchServer({host:'127.0.0.1',timeout:15000});
      const browser=await chromium.connect(owner.wsEndpoint(),{timeout:10000});
      page=await browser.newPage();
      page.setDefaultTimeout(12000);
      const origin='http://127.0.0.1:'+server.address().port;
      responses=new Map();
      await page.route('**/*',route=>{
        const url=new URL(route.request().url());
        return url.origin===origin?route.continue():route.abort();
      });
      page.on('response',response=>{
        const url=new URL(response.url());
        if(url.origin===origin&&required.includes(url.pathname))responses.set(url.pathname,response.status());
      });
      step="token-form";
      await page.goto(origin);
      const field=page.locator('#local-admin-token');
      await field.waitFor({state:'visible'});
      const check=async(token,write=false)=>page.evaluate(async({token,write})=>{
        const headers={'content-type':'application/json'};
        if(token)headers['x-service-lasso-admin-token']=token;
        return (await fetch(write?'/api/services/demo/start':'/api/services',{
          method:write?'POST':'GET',headers,body:write?'{"confirm":true}':undefined,
          redirect:'error',signal:AbortSignal.timeout(5000)})).status;
      },{token,write});
      assert.equal(await check(null),401);
      if(prior)assert.equal(await check(prior),401);
      const login=async(token,status)=>{
        await field.fill(token);
        const result=page.waitForResponse(r=>r.url()===origin+'/api/runtime/auth/local'&&r.request().method()==='POST');
        await page.getByRole('button',{name:'Continue with token',exact:true}).click();
        assert.equal((await result).status(),status);
      };
      step="invalid-login";
      await login(credential(),401);
      assert.ok(await page.evaluate(key=>!sessionStorage.getItem(key),key));
      step="observer-login";
      await login(observer,200);
      step="dashboard";
      await page.getByRole('heading',{name:'Dashboard',exact:true}).first().waitFor();
      await page.getByText('local-observer-token',{exact:true}).first().waitFor();
      step="session-and-denial";
      const token=await page.evaluate(key=>sessionStorage.getItem(key),key);
      assert.ok(token&&token!==observer&&token!==prior,'expected fresh browser session');
      assert.equal(await check(token),200);
      assert.equal(await check(token,true),403);
      // Observe real background reads. Never replace missing requests with synthetic data.
      step="dashboard-routes";
      const deadline=Date.now()+4500;
      while(required.some(path=>!responses.has(path)) && Date.now()<deadline)
        await page.waitForTimeout(100);
      const evidence=dashboardEvidence(responses);
      if(!prior){
        prior=token;
      }else{
        step="logout";
        await page.locator('button[aria-haspopup="menu"]').filter({hasText:'Local instance'}).first().click();
        await page.getByRole('menuitem',{name:'Sign out'}).click();
        const revoke=page.waitForResponse(r=>r.url()===origin+'/api/runtime/auth/logout'&&r.request().method()==='POST');
        await page.getByRole('button',{name:'Sign out',exact:true}).click();
        assert.equal((await revoke).status(),200);
        await field.waitFor({state:'visible'});
        assert.equal(await check(token),401);
        assert.ok(await page.evaluate(key=>!sessionStorage.getItem(key),key));
        step="reauthentication";
        await login(observer,200);
        step='reauthentication-continue';
        await page.getByRole('link',{name:'Continue to Service Admin',exact:true}).click();
        step='reauthentication-dashboard';
        await page.getByRole('heading',{name:'Dashboard',exact:true}).first().waitFor();
        const renewed=await page.evaluate(key=>sessionStorage.getItem(key),key);
        assert.ok(renewed&&renewed!==token&&renewed!==prior);
        assert.equal(await check(renewed),200);
      }
      launches.push({dashboard:true,observerDenied:true,invalidLoginDenied:true,...evidence});
    }catch(error){
      failure={step,kind:error?.name==='TimeoutError'?'timeout':error?.name==='AssertionError'?'assertion':'error',
        endpoints:dashboardEvidence(responses||new Map()).endpoints};
      throw error;
    }finally{
      try{
        if(owner){
          retained=true;
          const outcome=await stopBrowser(owner);
          retained=outcome==='unconfirmed';
          assert.equal(outcome,'closed','Chromium teardown failed');
        }
      }
      finally{
        const closed=once(server,'close',{signal:AbortSignal.timeout(5000)});
        server.close();server.closeAllConnections();await closed;
      }
    }
  }
  return {exercise,retain:()=>retained,failure:()=>failure,receipt(){
    assert.equal(launches.length,2);
    return {launches,restartRevoked:true,logoutRevoked:true,reauthenticated:true,complete:launches.every(row=>!row.gaps.length)};
  }};
}

// Only fixed route names and HTTP status codes may enter the public receipt.
export function dashboardEvidence(responses){
  const endpoints=required.map(path=>{
    const status=responses.get(path);
    return {path,status:Number.isInteger(status)&&status>=100&&status<=599?status:null};
  });
  return {endpoints,gaps:endpoints.filter(row=>row.status!==200)};
}

export function requireCompleteTrials(fresh,populated){
  assert.equal(fresh.complete,true,'fresh dashboard incomplete');
  assert.equal(populated.complete,true,'populated dashboard incomplete');
}
