// Owned e2e identity and release fixtures for the ordinary operator fixture worker (#2138).
// Nothing here weakens Core: the guarded server verifies these tokens with its normal
// OAuth path (issuer, audience, exp, asymmetric signature via JWKS), and released-service
// registration reads loopback metadata only through Core's explicit test-only option.
import {createServer} from 'node:http';
import {once} from 'node:events';
import {createHash,generateKeyPairSync,randomUUID,sign} from 'node:crypto';

export const GUARDED_AUDIENCE='service-lasso-operator-e2e';
export const OBSERVER_SCOPES=Object.freeze(['service-lasso:read']);
export const OBSERVER_SUBJECT='operator-e2e-observer';
export const OBSERVER_CLIENT='service-lasso-tui-e2e';

const b64=value=>Buffer.from(JSON.stringify(value)).toString('base64url');

// Loopback OAuth issuer that publishes one fresh ES256 key. The private key never leaves memory.
export async function startIdentityProvider(){
 const {privateKey,publicKey}=generateKeyPairSync('ec',{namedCurve:'P-256'});const kid=randomUUID();
 const jwks=JSON.stringify({keys:[{...publicKey.export({format:'jwk'}),kid,alg:'ES256',use:'sig'}]});
 const server=createServer((req,res)=>{if(req.method==='GET'&&new URL(req.url??'/','http://127.0.0.1').pathname==='/jwks'){res.setHeader('content-type','application/json');res.setHeader('cache-control','no-store');res.end(jwks);}else{res.statusCode=404;res.end();}});
 server.listen(0,'127.0.0.1');await once(server,'listening');const issuer=`http://127.0.0.1:${server.address().port}`;
 function mint({subject,clientId,scopes,lifetimeSeconds}){const now=Math.floor(Date.now()/1000);const header=b64({alg:'ES256',typ:'JWT',kid});const payload=b64({iss:issuer,aud:GUARDED_AUDIENCE,sub:subject,client_id:clientId,scope:scopes.join(' '),iat:now,nbf:now,exp:now+lifetimeSeconds,jti:randomUUID()});const signature=sign('sha256',Buffer.from(`${header}.${payload}`),{key:privateKey,dsaEncoding:'ieee-p1363'}).toString('base64url');return {token:`${header}.${payload}.${signature}`,expiresAt:new Date((now+lifetimeSeconds)*1000).toISOString()};}
 return {server,issuer,jwksUri:`${issuer}/jwks`,mint};
}

export function guardedIdentityEnvironment(identity,resourceOrigin){
 return {SERVICE_LASSO_MCP_MODE:'guarded',SERVICE_LASSO_MCP_OAUTH_ISSUER:identity.issuer,SERVICE_LASSO_MCP_OAUTH_JWKS_URI:identity.jwksUri,SERVICE_LASSO_MCP_OAUTH_AUDIENCE:GUARDED_AUDIENCE,SERVICE_LASSO_MCP_RESOURCE_URI:`${resourceOrigin}/api/mcp`};
}

// One approved-publisher release served from the owned loopback fixture so positive
// operator/v2 registration needs no network or credentials.
export function releaseRegistrationFixture(){
 const repo='service-lasso/lasso-archive',tag='v0.0.0-operator-e2e',commit='0e2e'.repeat(10),serviceId='register-e2e';
 const manifestBytes=JSON.stringify({id:serviceId,name:'Register E2E',description:'Owned e2e released-service registration fixture',version:'0.0.0',enabled:true,autostart:false,executable:process.execPath,args:['-e','setInterval(()=>{},1000)'],healthcheck:{type:'process'},
  artifact:{kind:'archive',source:{type:'github-release',repo,tag},platforms:{linux:{assetName:'register-e2e-linux.tar.gz',archiveType:'tar.gz',command:'register-e2e',checksum:{algorithm:'sha256',value:'1'.repeat(64)}},darwin:{assetName:'register-e2e-darwin.tar.gz',archiveType:'tar.gz',command:'register-e2e',checksum:{algorithm:'sha256',value:'2'.repeat(64)}},win32:{assetName:'register-e2e-win32.zip',archiveType:'zip',command:'register-e2e.exe',checksum:{algorithm:'sha256',value:'3'.repeat(64)}}}}},null,2)+'\n';
 const manifestSha256=createHash('sha256').update(manifestBytes).digest('hex');
 function handle(req,res,base){const pathname=new URL(req.url??'/','http://127.0.0.1').pathname;if(req.method!=='GET')return false;
  if(pathname===`/repos/${repo}/git/ref/tags/${encodeURIComponent(tag)}`){res.setHeader('content-type','application/json');res.end(JSON.stringify({ref:`refs/tags/${tag}`,object:{type:'commit',sha:commit}}));return true;}
  if(pathname===`/repos/${repo}/releases/tags/${encodeURIComponent(tag)}`){res.setHeader('content-type','application/json');res.end(JSON.stringify({tag_name:tag,draft:false,prerelease:false,assets:[{name:'service.json',browser_download_url:`${base}/register-assets/service.json`}]}));return true;}
  if(pathname==='/register-assets/service.json'){res.setHeader('content-type','application/json');res.end(manifestBytes);return true;}
  return false;}
 return {repo,tag,commit,serviceId,manifestSha256,handle};
}
