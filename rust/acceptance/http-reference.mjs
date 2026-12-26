// Private child fixture: selected roots only, no autostart or remote provider.
import {once} from 'node:events';
import {createApiServer, waitForApiServerInitialization} from '../../dist/server/index.js';
import {resetLifecycleState} from '../../dist/runtime/lifecycle/store.js';
const [workspaceRoot,servicesRoot]=process.argv.slice(2);
const server=createApiServer({workspaceRoot,servicesRoot,host:'127.0.0.1',port:0,autostart:false,monitor:false,updateScheduler:false});
await waitForApiServerInitialization(server);
server.listen(0,'127.0.0.1');
await once(server,'listening');
console.log(JSON.stringify({api:`http://127.0.0.1:${server.address().port}`}));
process.stdin.resume();
await once(process.stdin,'end');
server.closeAllConnections();
await new Promise((resolve,reject)=>server.close(error=>error?reject(error):resolve()));
resetLifecycleState();
