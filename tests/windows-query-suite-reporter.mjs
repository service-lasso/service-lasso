// Discard test output, names other than the fixed selected phase, and errors.
const selected='API restart persists stopped state when ordinary replacement enrollment fails';
export default async function* (source){
 let passed=0,failed=0;
 for await(const event of source){
  if(event.type==='test:pass')passed++;
  if(event.type==='test:fail')failed++;
  if(event.data?.name===selected&&event.data?.nesting===0){
   if(event.type==='test:start')yield JSON.stringify({kind:'windows-query-suite-phase',phase:'selected_start'})+'\n';
   if(event.type==='test:pass'||event.type==='test:fail')yield JSON.stringify({kind:'windows-query-suite-phase',phase:event.type==='test:pass'?'selected_pass':'selected_fail'})+'\n';
  }
 }
 yield JSON.stringify({kind:'windows-query-suite-summary',passed,failed})+'\n';
}
