// Qualification-only transformation. All original test statements remain intact.
export const fixtures={
 health:{file:'tests/lifecycle-actions.test.js',title:'start blocks on a failed required healthchecks item and names the check id',next:'enabled crash restart policy starts service again through readiness'},
 finalizer:{file:'tests/process-ownership.test.js',title:'whole-runtime shutdown reports safe service, pid, and finalization phase on failure',next:'whole-runtime shutdown classifies an unverifiable finalizer without retaining identity details'},
 'root-exit':{file:'tests/process-ownership.test.js',title:'managed Windows enrollment rejects and contains a root that exits during initial tree capture',next:'whole-runtime shutdown waits for a pending managed finalizer before cleanup'},
};
export const gateOpen="  const previousQualificationObservation = process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;\n  try {\n    process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED = '1';\n";
export const gateClose="  } finally {\n    if (previousQualificationObservation === undefined) delete process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;\n    else process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED = previousQualificationObservation;\n  }\n";
export function gateFixture(source,fixture){
 const selected=fixtures[fixture];if(!selected)throw new Error('Unknown suite fixture');
 const target='test("'+selected.title+'",',next='test("'+selected.next+'",';
 if(source.split(target).length!==2||source.split(next).length!==2)throw new Error('Unexpected suite fixture boundaries');
 const begin=source.indexOf(target),end=source.indexOf(next,begin);if(end<0)throw new Error('Unexpected suite fixture order');
 let section=source.slice(begin,end);
 const newline=source.includes('\r\n')?'\r\n':'\n',open='async () => {'+newline,close='});'+newline+newline;
 if(!section.includes(open)||!section.endsWith(close))throw new Error('Unexpected suite fixture shape');
 section=section.replace(open,open+gateOpen.replaceAll('\n',newline));section=section.slice(0,-close.length)+gateClose.replaceAll('\n',newline)+close;
 return source.slice(0,begin)+section+source.slice(end);
}
