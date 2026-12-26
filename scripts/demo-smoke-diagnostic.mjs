import { projectStagingReportLine } from "./staging-diagnostics.mjs";

const classes = new Set(['not_applicable','owned_listener','wrong_process_listener','wrong_generation_listener','listener_disappeared','listener_owner_unverifiable','ownership_evidence_mismatch']);
const phases = new Set(['dependency_resolution','port_selection','artifact_acquisition','env_merge','process_spawn','health_check','terminal_outcome']);

export function assertDemoSmokeActionResult(response, serviceId, action) {
  const body = response?.body;
  if (response?.status === 200 && body?.ok === true && (action !== 'start' || body.state?.running === true)) return;
  const events = body?.state?.runtime?.startTrace?.current?.events;
  const failed = Array.isArray(events) ? events.find(event => event?.status === 'failed' && phases.has(event.phase) && event.phase !== 'terminal_outcome') : null;
  const classification = failed?.metadata?.readinessAttribution;
  const count = failed?.metadata?.attributedEndpointCount;
  const diagnostic = {
    schema: 'service-lasso.demo-smoke-failure.v1',
    service: ['echo-service','@node','node-sample-service'].includes(serviceId) ? serviceId : 'unknown',
    action: ['install','config','start','stop'].includes(action) ? action : 'unknown',
    status: Number.isInteger(response?.status) && response.status >= 100 && response.status <= 599 ? response.status : 0,
    ok: body?.ok === true, running: body?.state?.running === true,
    phase: failed?.phase ?? 'action_response',
    classification: classes.has(classification) ? classification : 'unknown',
    checkedListeners: Number.isSafeInteger(count) && count >= 0 && count <= 65535 ? count : null,
  };
  throw new Error(`Demo smoke action refused: ${JSON.stringify(diagnostic)}`);
}

export function classifyDemoSmokeFailure(stage, stderr = '') {
  const result = { schema: 'service-lasso.demo-smoke-failure.v1', stage: ['source_preparation','release_metadata','smoke_subprocess','smoke_assertions'].includes(stage) ? stage : 'unknown' };
  const match = /Demo smoke action refused: (\{[^\r\n]*\})/u.exec(stderr);
  if (!match) return result;
  let parsed;
  try { parsed = JSON.parse(match[1]); } catch { return result; }
  if (parsed?.schema !== result.schema || !['echo-service','@node','node-sample-service','unknown'].includes(parsed.service)
      || !['install','config','start','stop','unknown'].includes(parsed.action)
      || !Number.isInteger(parsed.status) || (parsed.status !== 0 && (parsed.status < 100 || parsed.status > 599))
      || typeof parsed.ok !== 'boolean' || typeof parsed.running !== 'boolean'
      || !(phases.has(parsed.phase) || parsed.phase === 'action_response')
      || !(classes.has(parsed.classification) || parsed.classification === 'unknown')
      || !(parsed.checkedListeners === null || Number.isSafeInteger(parsed.checkedListeners) && parsed.checkedListeners >= 0 && parsed.checkedListeners <= 65535)) return result;
  return { ...result, service: parsed.service, action: parsed.action, status: parsed.status, ok: parsed.ok, running: parsed.running,
    phase: parsed.phase, classification: parsed.classification, checkedListeners: parsed.checkedListeners };
}

export function projectDemoSmokeReportLine(line) {
  const prefix = '# service-lasso.demo-smoke-failure.v1 ';
  if (!line.startsWith(prefix)) return null;
  let parsed;
  try { parsed = JSON.parse(line.slice(prefix.length)); } catch { return null; }
  if (parsed?.schema !== 'service-lasso.demo-smoke-failure.v1' || !['source_preparation','release_metadata','smoke_subprocess','smoke_assertions','unknown'].includes(parsed.stage)) return null;
  const projected = classifyDemoSmokeFailure(parsed.stage, `Demo smoke action refused: ${JSON.stringify(parsed)}`);
  const actionKeys = ['service','action','status','ok','running','phase','classification','checkedListeners'];
  if (actionKeys.some(key => Object.hasOwn(parsed, key)) && !actionKeys.every(key => Object.hasOwn(projected, key))) return null;
  return prefix + JSON.stringify(projected);
}

if (process.argv[1] && import.meta.url === (await import('node:url')).pathToFileURL((await import('node:path')).resolve(process.argv[1])).href) {
  if (process.argv[2] !== '--report') throw new Error('Expected bounded test report mode.');
  const { createInterface } = await import('node:readline');
  for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
    if (/^(not ok |# (tests|pass|fail|cancelled|skipped|todo|duration_ms) )/u.test(line)) console.log(line);
    else { const projected = projectDemoSmokeReportLine(line) ?? projectStagingReportLine(line); if (projected) console.log(projected); }
  }
}
