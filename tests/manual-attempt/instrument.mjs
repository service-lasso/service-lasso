// Mechanically modify disposable generated JS, never shipped source or helper.
export function instrumentIdentity(source,sinkUrl){
 const nl=source.includes('\r\n')?'\r\n':'\n';
 source=source.replaceAll('\r\n','\n');
 const imports=`import { openInspection as qualificationOpen, observeAttempt as qualificationObserve, observeTerminal as qualificationTerminal } from ${JSON.stringify(sinkUrl)};\n`;
 const loop='    let lastNativeProgressAttempt = null;\n    for (let attempt = 1;; attempt += 1) {';
 const receipt='                ? lastCommandPartialCopyReceipt\n                : null;\n            if (error && typeof error === "object") {';
 const terminal='                throw error;';
 if(source.split(loop).length!==2||source.split(receipt).length!==2)throw new Error('Unexpected generated identity boundaries');
 const inserted=`                ? lastCommandPartialCopyReceipt\n                : null;\n            if (qualificationInspection !== null && entered && lastNativeProgressAttempt === attempt && lastNativeProgress?.resultCompletedAt != null && (observedRetry === "root_command_partial_copy" || observedRetry === "descendant_command_partial_copy")) {\n                qualificationObserve(qualificationInspection, qualificationPhase, attempt, observedRetry, currentCommandPartialCopyReceipt);\n            }\n            if (error && typeof error === "object") {`;
 source=source.replace(loop,'    let lastNativeProgressAttempt = null;\n    const qualificationPhase = process.env.SERVICE_LASSO_QUALIFICATION_QUERY_SCOPE === "selected" && process.env.SERVICE_LASSO_QUALIFICATION_QUERY_ENABLED === "1" ? dependencies.qualificationPhase : null;\n    const qualificationInspection = qualificationOpen(qualificationPhase);\n    for (let attempt = 1;; attempt += 1) {').replace(receipt,inserted);
 const start=source.indexOf('export async function inspectWindowsProcessTree('),end=source.indexOf('\nasync function inspectDarwinProcess(',start);
 if(start<0||end<0)throw new Error('Unexpected generated inspection boundaries');
 let region=source.slice(start,end);if(region.split(terminal).length!==3)throw new Error('Unexpected terminal throw boundaries');
 const report='                if (qualificationInspection !== null) qualificationTerminal(qualificationInspection, qualificationPhase, attempt, entered, observedRetry, lastRetry, lastRetryAttempt === attempt, lastNativeProgressAttempt === attempt ? lastNativeProgress : null);\n';
 region=region.replaceAll(terminal,report+terminal);
 return (imports+source.slice(0,start)+region+source.slice(end)).replaceAll('\n',nl);
}
export function instrumentSupervisor(source){
 const nl=source.includes('\r\n')?'\r\n':'\n';
 source=source.replaceAll('\r\n','\n');
 for(const [variable,phase] of [['initialTree','initial_tree_inspection'],['stabilizedTree','stabilized_tree_inspection']]){
  const marker=`                const ${variable} = await inspectFixtureTree(record, ownership.identity, {\n                    deadlineMs:`;
  if(source.split(marker).length!==2)throw new Error('Unexpected generated supervisor boundaries');
  source=source.replace(marker,`                const ${variable} = await inspectFixtureTree(record, ownership.identity, {\n                    qualificationPhase: "${phase}",\n                    deadlineMs:`);
 }
 return source.replaceAll('\n',nl);
}
