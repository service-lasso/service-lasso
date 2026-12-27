// Custody belongs only to the child returned by spawn, never a persisted PID.
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
export async function bounded(promise,ms,fallback){
  let timer;
  try{return await Promise.race([promise,new Promise(resolve=>{timer=setTimeout(()=>resolve(fallback),ms);})]);}
  finally{clearTimeout(timer);}
}
export function fixture(command,args,env,{startupMs=20000,shutdownMs=10000,killMs=2000,onEvent,privateInput}={}){
  if(onEvent!==undefined&&typeof onEvent!=='function')throw new Error('fixture observer must be callable');
  const child=spawn(command,args,{env,stdio:['pipe','pipe','inherit']});
  child.stdin.on('error',()=>{});
  if(privateInput)child.stdin.write(privateInput);
  const exited=new Promise(resolve=>{
    child.once('exit',()=>resolve(null));
    child.once('error',()=>resolve(null));
  });
  const done=new Promise(resolve=>child.once('close',(code,signal)=>resolve({code,signal})));
  child.on('error',()=>{});
  let lines,observerFailed=false,observedBytes=0,observedEvents=0,failObserver;
  const observationFailure=new Promise(resolve=>{failObserver=()=>{observerFailed=true;resolve(null);};});
  if(onEvent)child.stdout.on('data',block=>{
    if(observerFailed)return;
    observedBytes+=block.length;
    if(observedBytes>65536){failObserver();lines?.close();}
  });
  lines=createInterface({input:child.stdout});
  if(onEvent)lines.on('line',line=>{
    if(observerFailed)return;
    if(++observedEvents>256||Buffer.byteLength(line,'utf8')>16384){failObserver();return;}
    try{onEvent(JSON.parse(line));}catch{failObserver();}
  });
  const first=new Promise(resolve=>lines.once('line',resolve));
  const ready=(async()=>{
    const result=await bounded(Promise.race([first,exited,observationFailure]),startupMs,null);
    if(observerFailed)throw new Error('fixture event observation failed');
    if(typeof result!=='string')throw new Error('fixture readiness unavailable');
    const {api}=JSON.parse(result),url=new URL(api);
    if(url.protocol!=='http:'||url.hostname!=='127.0.0.1'||!url.port||url.username||url.password||url.pathname!=='/'||url.search||url.hash)throw new Error('fixture must bind loopback');
    return url.origin;
  })();
  return {ready,async interruptOwner(){
    if(child.exitCode!==null||child.signalCode!==null||!child.kill("SIGKILL"))return false;
    const result=await bounded(done,killMs,null);
    lines.close();
    return result?.signal==="SIGKILL"&&result.code===null;
  },async close(){
    child.stdin.end();
    const result=await bounded(done,shutdownMs,null);
    if(result){lines.close();return result.code===0&&result.signal===null&&!observerFailed;}
    // A forced or unconfirmed shutdown can never authorize workspace removal.
    child.kill('SIGKILL');
    const killed=await bounded(done,killMs,null);
    lines.close();
    if(!killed){child.stdin.destroy();child.stdout.destroy();child.stderr?.destroy();child.unref();}
    return false;
  }};
}
