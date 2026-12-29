// Closed classification: no incomplete or skipped observation becomes a pass.
export function suiteOutcome({invalid,incomplete,code,error,summaries,phases,rootSeen,requireRoot=true}){
 if(invalid||incomplete||error||code===null||summaries.length!==1||(requireRoot&&!rootSeen))return 'unobserved';
 const sequence=phases.join(',');
 if(sequence!=='selected_start,selected_pass'&&sequence!=='selected_start,selected_fail')return 'unobserved';
 const summary=summaries[0];
 if(code===0&&summary.failed===0&&sequence==='selected_start,selected_pass')return 'passed';
 if(code!==0&&summary.failed>0)return 'failed';
 return 'unobserved';
}
