// Discard test output, names other than the fixed selected phase, and errors.
import {fixtures} from './windows-query-suite-transform.mjs';
export default async function* (source){
 const fixture=process.env.SERVICE_LASSO_QUALIFICATION_SUITE,selected=fixtures[fixture]?.title;
 if(!selected)return;
 let passed=0,failed=0,skipped=0;
 for await(const event of source){
  const isSkipped=Object.hasOwn(event.data??{},'skip')||Object.hasOwn(event.data??{},'todo');
  if(event.type==='test:pass'){if(isSkipped)skipped++;else passed++;}
  if(event.type==='test:fail')failed++;
  if(event.data?.name===selected&&event.data?.nesting===0){
   if(event.type==='test:start')yield JSON.stringify({kind:'windows-query-suite-phase',fixture,phase:'selected_start'})+'\n';
   if(event.type==='test:pass'||event.type==='test:fail')yield JSON.stringify({kind:'windows-query-suite-phase',fixture,phase:event.type==='test:fail'?'selected_fail':isSkipped?'selected_skip':'selected_pass'})+'\n';
  }
 }
 yield JSON.stringify({kind:'windows-query-suite-summary',fixture,passed,failed,skipped})+'\n';
}
