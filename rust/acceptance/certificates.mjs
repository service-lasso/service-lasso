// SPEC-2622 C1-C3. Generated roots only. Run after npm build and Rust bin builds.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {link,mkdir,mkdtemp,readdir,readFile,rm,symlink,unlink,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {isAbsolute,join} from 'node:path';
import {fixture} from './http-fixtures.mjs';

process.umask(0o077);
const [bin,client]=process.argv.slice(2);
assert.ok(isAbsolute(bin)&&isAbsolute(client));
const path='/api/operator/v2/certificates';
const unavailable=kind=>({kind,status:'unavailable',days:null,algorithm:null});
for(const installed of [false,true]){
  const root=await mkdtemp(join(tmpdir(),'cert-inventory-'));
  const owners=[];
  let passed=false;
  const token=()=>randomBytes(32).toString('hex');
  const admin=token(),observer=token();
  const launch=(cmd,args,env)=>{
    const owner=fixture(cmd,args,env);
    owners.push(owner);
    return owner.ready;
  };
  try{
    const catalog=join(root,'catalog'),home=join(root,'home');
    const native=join(root,'native'),reference=join(root,'reference');
    const id=installed?'@localcert':'demo',provider=join(catalog,id),data=join(provider,'data');
    for(const dir of [catalog,home,native,reference,provider,data])await mkdir(dir,{mode:0o700});
    await writeFile(join(provider,'service.json'),JSON.stringify({id,name:id,description:'Private certificate fixture',version:'1',executable:join(bin,'lasso-process-fixture'),args:['sleep']}));
    const env={PATH:'',HOME:home,USERPROFILE:home,SERVICE_LASSO_WORKSPACE_ROOT:reference};
    const api=await launch(join(bin,'lasso-gateway'),[native,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
    const ref=await launch(process.execPath,[join(import.meta.dirname,'http-reference.mjs'),reference,catalog],{...env,SERVICE_LASSO_LOCAL_ADMIN_TOKEN:admin});
    async function call(origin,key,suffix='',status=200){
      const result=await fetch(origin+path+suffix,{headers:{'x-service-lasso-admin-token':key},signal:AbortSignal.timeout(10000)});
      assert.equal(result.status,status);
      const text=await result.text();
      for(const secret of [root,admin,observer,'PRIVATE KEY','fixture.invalid','BEGIN CERTIFICATE'])assert.ok(!text.includes(secret));
      if(status===200){
        const body=JSON.parse(text);
        assert.equal(body.contractVersion,'service-lasso-operator.v2');
        assert.ok(body.requestId&&Number.isFinite(Date.parse(body.generatedAt)));
        return body.data;
      }
    }
    const compare=async rows=>{
      for(const [origin,key] of [[ref,admin],[api,admin],[api,observer]])assert.deepEqual(await call(origin,key),{rows},origin===api?"Rust":"Node");
    };
    await compare(installed?[unavailable('leaf'),unavailable('authority')]:[]);
    for(const origin of [api,ref])await call(origin,admin,'?path=ignored',400);
    await call(api,token(),'',401);
    if(!installed){passed=true;continue;}
    const leaf=join(data,'mkcert.pem'),ca=join(data,'rootCA.pem');
    for(const [file,days,algo] of [[leaf,14,['rsa:2048']],[ca,90,['ec','-pkeyopt','ec_paramgen_curve:prime256v1']]]){
      execFileSync('openssl',['req','-new','-x509','-nodes','-newkey',...algo,'-subj','/CN=fixture.invalid','-days',String(days),'-keyout',join(home,days+'.key'),'-out',file],{stdio:'ignore',timeout:15000,env:{HOME:home,PATH:process.env.PATH}});
    }
    const authority={kind:'authority',status:'valid',days:90,algorithm:'ECDSA'};
    await compare([{kind:'leaf',status:'expiring',days:14,algorithm:'RSA'},authority]);
    execFileSync(client,[],{env:{FIXTURE_URL:api,FIXTURE_OBSERVER:observer},timeout:15000});
    const bytes=await readFile(leaf);
    const bad=()=>compare([unavailable('leaf'),authority]);
    for(const buf of [Buffer.from('invalid'),Buffer.concat([bytes,Buffer.alloc(32769)])]){
      await writeFile(leaf,buf);
      await bad();
    }
    for(const buf of [Buffer.concat([Buffer.from('unexpected\n'),bytes]),Buffer.concat([bytes,bytes])]){
      await writeFile(leaf,buf);
      assert.deepEqual(await call(api,observer),{rows:[unavailable('leaf'),authority]});
    }
    await unlink(leaf);
    const external=join(home,'outside.pem');
    await writeFile(external,bytes);
    for(const alias of [symlink,link]){
      await alias(external,leaf);
      await bad();
      await unlink(leaf);
    }
    assert.deepEqual(await readFile(external),bytes);
    await writeFile(leaf,bytes);
    for(const operation of ['start','stop']){
      const response=await fetch(api+'/api/services/@localcert/'+operation,{method:'POST',headers:{'Content-Type':'application/json',Authorization:'Bearer '+admin},body:'{"confirm":true}',signal:AbortSignal.timeout(10000)});
      assert.equal(response.status,200);
    }
    const generations=join(native,'.service-lasso/native-state/services/run/@localcert');
    const ids=(await readdir(generations)).filter(id=>/^[a-f0-9]{64}$/.test(id));
    assert.equal(ids.length,1);
    const active=join(generations,ids[0],'data');
    await mkdir(active,{recursive:true,mode:0o700});
    for(const [file,days,algo] of [[join(active,'mkcert.pem'),10,['rsa:2048']],[join(active,'rootCA.pem'),60,['ec','-pkeyopt','ec_paramgen_curve:prime256v1']]]){
      execFileSync('openssl',['req','-new','-x509','-nodes','-newkey',...algo,'-subj','/CN=fixture.invalid','-days',String(days),'-keyout',join(home,days+'.key'),'-out',file],{stdio:'ignore',timeout:15000,env:{HOME:home,PATH:process.env.PATH}});
    }
    const activeRows=[{kind:'leaf',status:'expiring',days:10,algorithm:'RSA'},{kind:'authority',status:'valid',days:60,algorithm:'ECDSA'}];
    const inspect=async origin=>{for(const key of [admin,observer])assert.deepEqual(await call(origin,key),{rows:activeRows});};
    await inspect(api);
    assert.equal(await owners.shift().close(),true);
    const restarted=await launch(join(bin,'lasso-gateway'),[native,catalog,join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{...env,SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer});
    await inspect(restarted);
    await unlink(join(active,'mkcert.pem'));
    for(const key of [admin,observer])assert.deepEqual(await call(restarted,key),{rows:[unavailable('leaf'),activeRows[1]]});
    passed=true;
  }finally{
    const results=await Promise.allSettled(owners.reverse().map(async owner=>owner.close()));
    const clean=results.every(r=>r.status==='fulfilled'&&r.value===true);
    if(passed&&clean)await rm(root,{recursive:true,force:true});
    else{
      console.error('Retained generated certificate fixture',root,{clean});
      if(passed)throw Error('unconfirmed fixture shutdown');
    }
  }
}
console.log('certificate inventory, reference and Rust TUI client passed');
