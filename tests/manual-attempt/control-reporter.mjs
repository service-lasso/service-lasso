// Never emit test names, paths, stdout, stderr, exception details or raw data.
export default async function* (source){
 let passed=0,failed=0,skipped=0;
 for await(const event of source){
  if(event.type==='test:pass'){if(Object.hasOwn(event.data??{},'skip')||Object.hasOwn(event.data??{},'todo'))skipped++;else passed++;}
  if(event.type==='test:fail')failed++;
 }
 yield JSON.stringify({kind:'manual-attempt-controls',passed,failed,skipped})+'\n';
}
