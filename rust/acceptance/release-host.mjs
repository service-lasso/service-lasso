// Qualification host identity only. No target override or production authority.
import {spawnSync} from 'node:child_process';
const hosts={
 'linux-x64':{platform:'linux',arch:'x64',triple:'x86_64-unknown-linux-gnu'},
 'darwin-x64':{platform:'darwin',arch:'x64',triple:'x86_64-apple-darwin'},
 'darwin-arm64':{platform:'darwin',arch:'arm64',triple:'aarch64-apple-darwin'},
};
try{
 if(process.argv.length!==4)throw Error();
 const [target,triple]=process.argv.slice(2),expected=hosts[target];
 if(!expected||expected.triple!==triple||process.platform!==expected.platform||process.arch!==expected.arch)throw Error();
 const compiler=spawnSync('rustc',['-vV'],{encoding:'utf8',timeout:10000,maxBuffer:65536});
 if(compiler.error||compiler.signal!==null||compiler.status!==0)throw Error();
 const host=[...compiler.stdout.matchAll(/^host: (.+)$/gm)].map(m=>m[1]);
 if(host.length!==1||host[0]!==triple)throw Error();
 console.log(JSON.stringify({target,triple,nodePlatform:process.platform,nodeArch:process.arch,rustHost:host[0],hostMatched:true,qualified:false}));
}catch{
 process.stderr.write('generated release host mismatch\n');process.exitCode=2;
}
