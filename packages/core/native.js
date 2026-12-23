// Opt-in embedding client. The gateway alone owns the listener and state.
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {realpath, stat} from 'node:fs/promises';
import {isAbsolute, join} from 'node:path';
import {createInterface} from 'node:readline';

export async function startNative(options) {
  const {native, servicesRoot, workspaceRoot, ...extra} = options;
  const {bin, admin, observer, ...unknown} = native;
  if (Object.keys(extra).length || Object.keys(unknown).length ||
      ![admin,observer].every(v => typeof v === 'string' && /^[a-f0-9]{64}$/.test(v)) ||
      admin === observer || process.platform !== 'linux') throw new Error('Unsupported native options');
  for (const path of [bin,servicesRoot,workspaceRoot]) {
    if (!isAbsolute(path) || await realpath(path) !== path || !(await stat(path)).isDirectory())
      throw new Error('Expected canonical native directories');
  }
  if ((await stat(workspaceRoot)).mode & 0o077) throw new Error('Private workspace required');
  const child = spawn(join(bin,'lasso-gateway'),[workspaceRoot,servicesRoot,
    join(bin,'lasso-process-custodian'),join(bin,'lasso-api')],{
      stdio:['pipe','pipe','ignore'], env:{PATH:'', SERVICE_LASSO_API_TOKEN:admin,LASSO_OBSERVER_TOKEN:observer}
    });
  child.stdin.on('error', () => {}); // A startup refusal may close the pipe first.
  const exited = new Promise(resolve => {
    child.once('error', () => resolve(false));
    child.once('exit', (code,signal) => resolve(code === 0 && signal === null));
  });
  const lines = createInterface({input:child.stdout});
  let stopping;
  const stop = () => stopping ??= (async () => {
    child.stdin.end();
    const timer = setTimeout(() => child.kill('SIGKILL'),10000);
    try { if (!await exited) throw new Error('Native gateway shutdown failed'); }
    finally { clearTimeout(timer); }
  })();
  try {
    const line = await Promise.race([
      once(lines,'line',{signal:AbortSignal.timeout(15000)}).then(([value]) => value),
      exited.then(() => { throw new Error('Native gateway startup failed'); })
    ]);
    const {event,api} = JSON.parse(line);
    if (event !== 'ready' || !/^http:\/\/127\.0\.0\.1:\d+$/.test(api) || child.exitCode !== null)
      throw new Error('Invalid gateway readiness');
    // Gateway readiness precedes opening the operator ledger. A successful
    // authenticated inventory proves that the supervisor can serve work.
    const response = await fetch(api + '/api/services', {
      headers: {'x-service-lasso-admin-token':observer},
      redirect:'error', signal:AbortSignal.timeout(10000)
    });
    if (response.status !== 200 || !Array.isArray((await response.json()).services))
      throw new Error('Native supervisor admission failed');
    return {url:api,port:Number(new URL(api).port),ownerPid:child.pid,stop};
  } catch (error) {
    await stop().catch(() => {});
    throw error;
  }
}
