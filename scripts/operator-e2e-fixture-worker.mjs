// Private clean-environment child. Token is never an argument or public output.
import {verifyPrivateDirectory,writePrivateJsonFile} from './operator-e2e-fixture-private.mjs';
import {startIdentityProvider,guardedIdentityEnvironment,releaseRegistrationFixture,OBSERVER_SCOPES,OBSERVER_SUBJECT,OBSERVER_CLIENT} from './operator-e2e-fixture-oauth.mjs';
import {mkdir,lstat,realpath,readFile,writeFile,unlink,access} from 'node:fs/promises';
import {randomBytes,createHash} from 'node:crypto';
import {once} from 'node:events';
import {pathToFileURL} from 'node:url';
import path from 'node:path';
import net from 'node:net';
import {createServer} from 'node:http';
const config=JSON.parse(process.env.SERVICE_LASSO_FIXTURE_CONFIG);delete process.env.SERVICE_LASSO_FIXTURE_CONFIG;
const out=config.out;const started=Date.now();let stage='private-root';const mark=value=>{stage=value;process.stderr.write(`ORDINARY_WORKER_STAGE:${stage}:${Date.now()-started}\n`);};let observedPort;let server;let catalogFixture;let guardedServer;let guardedPort;let identityProvider;let initialization;let timer;let closing;let startupFinished;let finishStartup;const requests=[];let writes=Promise.resolve();
startupFinished=new Promise(r=>finishStartup=r);
async function close(reason){if(closing)return closing;closing=(async()=>{clearTimeout(timer);await startupFinished;await initialization?.catch(()=>{});if(server?.listening){const ended=once(server,'close');server.close();server.closeIdleConnections?.();server.closeAllConnections?.();await ended;}if(guardedServer?.listening){const ended=once(guardedServer,'close');guardedServer.close();guardedServer.closeIdleConnections?.();guardedServer.closeAllConnections?.();await ended;}if(identityProvider?.server.listening){const ended=once(identityProvider.server,'close');identityProvider.server.close();identityProvider.server.closeAllConnections?.();await ended;}if(catalogFixture?.listening){const ended=once(catalogFixture,'close');catalogFixture.close();catalogFixture.closeAllConnections?.();await ended;}await writes;let absent=true;for(const credential of ['connection.json','guarded-identity.json']){await unlink(path.join(out,credential)).catch(e=>{if(e.code!=='ENOENT')throw e;});try{await access(path.join(out,credential));absent=false;}catch(e){if(e.code!=='ENOENT')throw e;}}delete process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;const portIsClosed=port=>new Promise(resolve=>{const socket=net.connect({host:'127.0.0.1',port});socket.once('connect',()=>{socket.destroy();resolve(false);});socket.once('error',e=>resolve(e.code==='ECONNREFUSED'));socket.setTimeout(1000,()=>{socket.destroy();resolve(false);});});let portClosed=true;for(const port of [observedPort,guardedPort])if(port&&!await portIsClosed(port))portClosed=false;await writeFile(path.join(out,'worker-cleanup.json'),JSON.stringify({status:absent&&portClosed?'complete':'failed',serverClosed:!server?.listening&&!guardedServer?.listening,portClosed,credentialRemoved:absent,reason}),{mode:0o600});process.stdin.pause();})();return closing;}
// Owned offline catalog (#2133): one approved package whose release archive is
// served from loopback, so operator/v2 catalog install runs end to end without
// the public catalog or GitHub. Lives only for this worker.
async function startCatalogFixture(root){
 // Synthetic protocol-test Cores have no archive writer; they run without the catalog fixture.
 const writer=path.join(root,'dist/runtime/files/safe-zip.js');try{await access(writer);}catch(error){if(error.code==='ENOENT')return null;throw error;}
 const {ZipArchive}=await import(pathToFileURL(writer).href);
 const zip=new ZipArchive();
 zip.addFile('package/service.json',Buffer.from(JSON.stringify({id:'catalog-e2e',name:'Catalog E2E',description:'Owned e2e catalog archive fixture',version:'1.0.0',enabled:true,autostart:false,healthcheck:{type:'process'}},null,2)+'\n'));
 zip.addFile('package/README.txt',Buffer.from('Owned e2e catalog archive fixture\n'));
 const bytes=zip.toBuffer();let base;const register=releaseRegistrationFixture();
 catalogFixture=createServer((req,res)=>{const pathname=new URL(req.url??'/','http://127.0.0.1').pathname;
  if(register.handle(req,res,base))return;
  if(req.method==='GET'&&pathname==='/repos/service-lasso-e2e/catalog-e2e/releases'){res.setHeader('content-type','application/json');res.end(JSON.stringify([{tag_name:'v1.0.0',draft:false,prerelease:false,assets:[{name:'catalog-e2e.zip',browser_download_url:base+'/assets/catalog-e2e.zip'}]}]));}
  else if(req.method==='GET'&&pathname==='/assets/catalog-e2e.zip'){res.setHeader('content-type','application/zip');res.end(bytes);}
  else{res.statusCode=404;res.end();}});
 catalogFixture.listen(0,'127.0.0.1');await once(catalogFixture,'listening');base='http://127.0.0.1:'+catalogFixture.address().port;
 const catalogUrl=path.join(out,'tmp','e2e-catalog.json');
 await writeFile(catalogUrl,JSON.stringify({schemaVersion:'1',catalogId:'operator-e2e',updatedAt:'2026-12-11',
  defaults:{publisher:'Service Lasso E2E',trustStatus:'approved',manifestPath:'service.json',releaseAsset:{namePattern:'^catalog-e2e\\.zip$',required:true}},
  entries:[{packageId:'catalog-e2e-package',displayName:'Catalog E2E package',summary:'Owned e2e catalog archive fixture',category:'utilities',
   repository:{owner:'service-lasso-e2e',name:'catalog-e2e',url:'https://example.invalid/service-lasso-e2e/catalog-e2e'}}]},null,2)+'\n',{mode:0o600});
 return {catalogUrl,githubApiBaseUrl:base,register};
}
function requestStop(reason){void close(reason).catch(()=>{process.exitCode=1;});}
process.stdin.setEncoding('utf8');process.stdin.on('data',b=>{if(b.includes('stop'))requestStop('requested');});process.stdin.once('end',()=>requestStop('stdin-end'));process.once('SIGTERM',()=>requestStop('signal'));process.once('SIGINT',()=>requestStop('signal'));process.stdin.resume();timer=setTimeout(()=>requestStop('deadline'),config.timeout);
try{
 mark('private-root');await verifyPrivateDirectory(out);
 // The controller exclusively created these before exposing profile paths to
 // child startup. Verify the owned roster rather than adopting existing paths.
 const names=['home','config','cache','tmp','workspace','services','registry','appdata','localappdata'];if(!config.runtimeDirectories||Object.keys(config.runtimeDirectories).sort().join(',')!==[...names].sort().join(','))throw Error('Invalid owned directory roster');
 for(const name of names){mark('private-directory-'+name);const directory=path.join(out,name);const expected=config.runtimeDirectories[name];const info=await lstat(directory,{bigint:true});const resolved=await realpath(directory);const equal=process.platform==='win32'?path.normalize(resolved).toLowerCase()===path.normalize(directory).toLowerCase():resolved===directory;if(!info.isDirectory()||info.isSymbolicLink()||!equal||String(info.dev)!==expected.dev||String(info.ino)!==expected.ino)throw Error('Owned directory identity changed');}
 await verifyPrivateDirectory(out);
 Object.assign(process.env,{HOME:path.join(out,'home'),USERPROFILE:path.join(out,'home'),XDG_CONFIG_HOME:path.join(out,'config'),XDG_CACHE_HOME:path.join(out,'cache'),APPDATA:path.join(out,'appdata'),LOCALAPPDATA:path.join(out,'localappdata'),TMPDIR:path.join(out,'tmp'),TEMP:path.join(out,'tmp'),TMP:path.join(out,'tmp'),SERVICE_LASSO_WORKSPACE_ROOT:path.join(out,'workspace'),SERVICE_LASSO_SERVICES_ROOT:path.join(out,'services'),SERVICE_LASSO_INSTANCE_REGISTRY_PATH:path.join(out,'registry','instances.json'),SERVICE_LASSO_HOST_PORT_REGISTRY_PATH:path.join(out,'registry','ports.json'),SERVICE_LASSO_LOCAL_ADMIN_TOKEN:randomBytes(32).toString('base64url')});
 mark('artifact');
 const artifact=path.join(config.root,'dist/server/index.js');if(createHash('sha256').update(await readFile(artifact)).digest('hex')!==config.artifactSHA256)throw Error('Artifact changed');
 mark('import');
 const core=await import(pathToFileURL(artifact).href);if(closing)throw Error('Stopped before startup');
 mark('catalog-fixture');
 const catalog=await startCatalogFixture(config.root);if(closing)throw Error('Stopped before startup');
 mark('constructor');
 server=core.createApiServer({host:'127.0.0.1',workspaceRoot:process.env.SERVICE_LASSO_WORKSPACE_ROOT,servicesRoot:process.env.SERVICE_LASSO_SERVICES_ROOT,autostart:false,monitor:false,updateScheduler:false,...(catalog?{serviceCatalogUrl:catalog.catalogUrl,serviceCatalogGithubApiBaseUrl:catalog.githubApiBaseUrl,operatorReleaseRegistrationLoopbackOriginForTests:catalog.githubApiBaseUrl}:{})});
 server.on('request',(request,response)=>{const row={sequence:requests.length+1,method:request.method,pathname:new URL(request.url??'/', 'http://127.0.0.1').pathname,statusCode:null,authHeaderKind:request.headers['x-service-lasso-admin-token']?'local-admin-header':request.headers.authorization?'authorization':'none'};requests.push(row);response.once('finish',()=>{row.statusCode=response.statusCode;const snapshot=JSON.stringify(requests,null,2);writes=writes.then(()=>writeFile(path.join(out,'request-observations.json'),snapshot,{mode:0o600}));});});
 const initializationAPI=typeof core.waitForApiServerInitialization==='function';if(config.sourceBuilt&&!initializationAPI)throw Error('Source build missing owned initialization API');
 mark('initialization');
 initialization=initializationAPI?core.waitForApiServerInitialization(server):Promise.resolve();await initialization;if(closing)throw Error('Stopped during startup');
 mark('listen');
 server.listen(0,'127.0.0.1');await once(server,'listening');const address=server.address();if(!address||typeof address!=='object')throw Error('No bound address');observedPort=address.port;const url=`http://127.0.0.1:${address.port}`;
 mark('authentication');
 const observations=[];for(const token of [false,true]){const r=await fetch(url+'/api/runtime/security',{headers:token?{'x-service-lasso-admin-token':process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN}:{},signal:AbortSignal.timeout(5000)});const x=await r.json();observations.push({status:r.status,kind:x.auth?.actor?.kind,authenticated:x.auth?.actor?.authenticated,configured:x.auth?.policy?.localTokenConfigured});}
 if(observations[0].status!==200||observations[0].kind!=='local-root'||observations[1].status!==200||observations[1].kind!=='local-token'||observations[1].authenticated!==true||observations[1].configured!==true)throw Error('Actual local token not admitted');
 await writeFile(path.join(out,'auth-observation.json'),JSON.stringify(observations),{mode:0o600});if(closing)throw Error('Stopped during auth');
 mark('credential-write');
 await writePrivateJsonFile(path.join(out,'connection.json'),{url,token:process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN});
 // Guarded OAuth server (#2138): same roots, real MCP OAuth verification, low-privilege observer identity.
 if(catalog){
  mark('identity-provider');identityProvider=await startIdentityProvider();if(closing)throw Error('Stopped before guarded startup');
  mark('guarded-listen');
  const reserve=createServer();reserve.listen(0,'127.0.0.1');await once(reserve,'listening');guardedPort=reserve.address().port;reserve.close();await once(reserve,'close');
  const guardedUrl=`http://127.0.0.1:${guardedPort}`;
  guardedServer=core.createApiServer({host:'127.0.0.1',workspaceRoot:process.env.SERVICE_LASSO_WORKSPACE_ROOT,servicesRoot:process.env.SERVICE_LASSO_SERVICES_ROOT,autostart:false,monitor:false,updateScheduler:false,mcpHttpIdentity:{env:guardedIdentityEnvironment(identityProvider,guardedUrl)}});
  const guardedRequests=[];guardedServer.on('request',(request,response)=>{const row={sequence:guardedRequests.length+1,method:request.method,pathname:new URL(request.url??'/','http://127.0.0.1').pathname,statusCode:null,authHeaderKind:request.headers['x-service-lasso-admin-token']?'local-admin-header':request.headers.authorization?'authorization':'none'};guardedRequests.push(row);response.once('finish',()=>{row.statusCode=response.statusCode;const snapshot=JSON.stringify(guardedRequests,null,2);writes=writes.then(()=>writeFile(path.join(out,'guarded-request-observations.json'),snapshot,{mode:0o600}));});});
  if(initializationAPI)await core.waitForApiServerInitialization(guardedServer);
  guardedServer.listen(guardedPort,'127.0.0.1');await once(guardedServer,'listening');if(closing)throw Error('Stopped during guarded startup');
  mark('guarded-authentication');
  const observer=identityProvider.mint({subject:OBSERVER_SUBJECT,clientId:OBSERVER_CLIENT,scopes:OBSERVER_SCOPES,lifetimeSeconds:Math.ceil(config.timeout/1000)+120});
  const probe=async(headers,method='GET',pathname='/api/operator/v2/discovery')=>(await fetch(guardedUrl+pathname,{method,headers:{...headers,...(method==='POST'?{'content-type':'application/json'}:{})},body:method==='POST'?'{}':undefined,signal:AbortSignal.timeout(5000)})).status;
  const guardedObservations={observerRead:await probe({authorization:`Bearer ${observer.token}`}),unauthenticatedMutation:await probe({},'POST','/api/operator/v2/register/preview'),forgedMutation:await probe({authorization:`Bearer ${observer.token.slice(0,-8)}AAAAAAAA`},'POST','/api/operator/v2/register/preview')};
  if(guardedObservations.observerRead!==200||guardedObservations.unauthenticatedMutation!==401||guardedObservations.forgedMutation!==401)throw Error('Guarded OAuth identity not enforced');
  await writeFile(path.join(out,'guarded-auth-observation.json'),JSON.stringify(guardedObservations),{mode:0o600});
  mark('guarded-credential-write');
  await writePrivateJsonFile(path.join(out,'guarded-identity.json'),{url:guardedUrl,authMode:'oauth-bearer',token:observer.token,expiresAt:observer.expiresAt,actorId:OBSERVER_SUBJECT,clientId:OBSERVER_CLIENT,scopes:[...OBSERVER_SCOPES]});
  await writeFile(path.join(out,'register-fixture.json'),JSON.stringify({repo:catalog.register.repo,tag:catalog.register.tag,expectedCommit:catalog.register.commit,expectedManifestSha256:catalog.register.manifestSha256,serviceId:catalog.register.serviceId}),{mode:0o600});
 }
 process.stdout.write(JSON.stringify({ready:true,url,initializationAPI})+'\n');
}catch(error){const code=['ENOENT','EEXIST','EPERM','EACCES','ECONNREFUSED','EADDRINUSE','ENOTDIR','ordinary_fixture_windows_private_setup'].includes(error.code)?error.code:'other';process.stderr.write(`ORDINARY_WORKER_FAILURE:${stage}:${code}:${Date.now()-started}\n`);process.exitCode=1;process.stderr.write('Private Core fixture startup failed.\n');requestStop('startup-failure');}finally{finishStartup();}
