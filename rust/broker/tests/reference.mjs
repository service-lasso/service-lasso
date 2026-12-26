// Compare valid transport choices only. No service is started or contacted.
import {resolveSecretsBrokerTransport} from '../../../dist/runtime/broker/operator-config.js';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';

const pipe=String.raw`\\.\pipe\fixture`;
const socket='/fixture.sock';
const service={manifest:{id:'@secretsbroker',ports:{service:45678}}};
let count=0;
for(const kind of ['loopback-http','unix-socket','windows-named-pipe']){
  for (const named of ['',pipe]) for(const unix of ['',socket]){
    const env={SECRETSBROKER_NAMED_PIPE:named,SECRETSBROKER_UNIX_SOCKET:unix};
    const ipc={kind,socketPath:kind==='unix-socket'?socket:pipe};
    const reference=resolveSecretsBrokerTransport(service,env,{ipc});
    const native=JSON.parse(execFileSync(process.argv[2],[named,unix,kind],{encoding:'utf8',timeout:5000}));
    assert.equal(native,reference.kind);
    count++;
  }
}
console.log('PASS',count,'reference Broker transport selections');
