// Actual reference functions and controlled-source projections; HTTP is separate.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {join,isAbsolute} from 'node:path';
import {buildServiceNetwork} from '../../dist/runtime/operator/network.js';
import {buildEffectiveRouteMetadata} from '../../dist/runtime/operator/endpoints.js';
import {projectAdminNetwork,projectAdminRoutes} from '../../dist/server/operator-v2-admin-projections.js';
const bin=process.argv[2];assert.ok(isAbsolute(bin));
assert.ok(process.argv[3]===undefined||process.argv[3]==='--projections-only');
const pureOnly=process.argv[3]==='--projections-only';
const manifests=[
 {},{ports:{first:8123,second:8234}},
 {ports:{service:8123},portmapping:{Console:'${SERVICE_PORT}',Debug:' 8234 '}},
 {endpoints:[{id:'web',kind:'network',protocol:'http',transport:'tcp',bind:'127.0.0.1',exposure:'local',port:{default:8123}},{id:'link',kind:'url',target:'web'}]},
 {endpoints:[{id:'web',kind:'network',protocol:'https',exposure:'public',port:{default:8443}}]},
 {endpoints:[{id:'udp',kind:'network',protocol:'udp',exposure:'public',port:{default:5353}}]},
 {ports:{service:0}},
 {endpoints:[{id:'web',kind:'network',protocol:'http',port:{default:0,strategy:'automatic'}}]},
 {endpoints:[{id:'files',kind:'mount',label:'Files /tmp/private'},{id:'device',kind:'device'}]},
 {urls:[{label:'Home',url:'https://example.test/path'},{label:'Home',url:'http://example.test:8123/'},{label:'Ftp',url:'ftp://example.test:2121/'}]},
 {ports:{service:8123},healthcheck:{type:'http',url:'http://127.0.0.1:${SERVICE_PORT}/health'}},
 {endpoints:[{id:'password-PRIVATE',kind:'url',label:'PRIVATE',url:'https://example.test/?access_token=PRIVATE'}]},
 {endpoints:[{id:'web',kind:'url',url:'not a URL'}]},
];
const inputs=[];
for(const manifest of manifests)for(const running of [false,true]){
 const allocated={};if(running){for(const [key,value] of Object.entries(manifest.ports??{}))if(value>0)allocated[key]=value;for(const endpoint of manifest.endpoints??[])if(endpoint.kind==='network'&&endpoint.port?.default>0)allocated[endpoint.id]=endpoint.port.default;}
 inputs.push({id:'api',manifest:{id:'api',name:'Fixture',...manifest},running,allocated,ordinal:2});
}
const processResult=spawnSync(join(bin,'examples/operator-network-projection'),[],{input:inputs.map(v=>JSON.stringify(v)).join('\n')+'\n',encoding:'utf8',timeout:30000,maxBuffer:1024*1024});assert.equal(processResult.status,0,processResult.stderr);
const actual=processResult.stdout.trim().split('\n').map(s=>JSON.parse(s));assert.equal(actual.length,inputs.length);
for(const [index,input] of inputs.entries()){
 const service={manifest:input.manifest,serviceRoot:'/generated-reference-only',manifestPath:'/generated-reference-only/service.json'};
 const lifecycle={running:input.running,runtime:{ports:input.allocated}};
 const resolved=Object.keys(input.allocated).length?input.allocated:input.manifest.ports??{};
 const expected={network:projectAdminNetwork(buildServiceNetwork(service,{},resolved),lifecycle,input.ordinal),routes:projectAdminRoutes(buildEffectiveRouteMetadata(service,resolved),input.running,input.ordinal)};
 assert.deepEqual(actual[index],expected,'actual reference case '+index);
 assert.ok(!JSON.stringify(actual[index]).includes('PRIVATE'));
}
if(pureOnly)console.log(JSON.stringify({ok:true,scope:'controlled-source-actual-TypeScript-network-routes',cases:inputs.length,qualified:false,pending:['native-owned allocation','real HTTP actor-bound paging','actual Go and Rust readers','#2449 integration'],limits:['pure functions, no process or listening observation']}));

else await (await import('./operator-network-http.mjs')).run(bin,inputs.length);
