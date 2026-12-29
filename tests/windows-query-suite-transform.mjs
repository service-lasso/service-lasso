// Qualification-only transformation. All original test statements remain intact.
export const gateOpen="  const previousQualificationObservation = process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;\n  try {\n    process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED = '1';\n";
export const gateClose="  } finally {\n    if (previousQualificationObservation === undefined) delete process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED;\n    else process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED = previousQualificationObservation;\n  }\n";
export function gateRestartFixture(source){
 const target='test("API restart persists stopped state when ordinary replacement enrollment fails", {';
 const next='test("managed unexpected root exit terminates the remaining verified process tree",';
 if(source.split(target).length!==2||source.split(next).length!==2)throw new Error('Unexpected suite fixture boundaries');
 const begin=source.indexOf(target),end=source.indexOf(next,begin);if(end<0)throw new Error('Unexpected suite fixture order');
 let section=source.slice(begin,end);
 const newline=source.includes('\r\n')?'\r\n':'\n';
 const open='}, async () => {'+newline,close='});'+newline+newline;
 if(section.split(open).length!==2||!section.endsWith(close))throw new Error('Unexpected suite fixture shape');
 section=section.replace(open,open+gateOpen.replaceAll('\n',newline));section=section.slice(0,-close.length)+gateClose.replaceAll('\n',newline)+close;
 return source.slice(0,begin)+section+source.slice(end);
}
