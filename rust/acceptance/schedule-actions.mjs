// A full scheduling receipt requires actual child effects and refusals.
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {fileURLToPath} from "node:url";
import {isAbsolute, resolve} from "node:path";

export function actionProof(bin, prior, python) {
  assert.ok([bin, prior, python].every(p => typeof p === "string" && isAbsolute(p)));
  assert.notEqual(resolve(prior), resolve(bin));
  const run = (driver, ...args) => {
    const path = fileURLToPath(new URL("../api/tests/" + driver + ".py", import.meta.url));
    const child = spawnSync(python, ["-Bu", path, bin, ...args], {
      encoding:"utf8", timeout:210000, maxBuffer:262144, killSignal:"SIGKILL"
    });
    assert.ifError(child.error);
    const line = [...child.stderr.matchAll(/File "[^"\n]*\.py", line ([0-9]+)/g)].at(-1)?.[1];
    assert.equal(child.status, 0, driver + " failed at Python line " + (line ?? "unknown"));
    const row = JSON.parse(child.stdout);
    assert.equal(row.ok, true);
    return row;
  };
  const direct = run("direct_schedule", prior);
  for (const key of ["priorRefused","recurrence","permissionDenied","restart","cancelled","manualRefused","referenceRequired"])
    assert.equal(direct[key], true);
  assert.ok(direct.actions.every(a => ["plain","handler"].includes(a)));
  for (const mode of ["plain","handler"])
    assert.ok(direct.actions.filter(a => a === mode).length >= 2);
  for (const args of [[],["--platform-actions"]]) {
    const stored = run("stored_schedule",prior,...args);
    assert.deepEqual(stored,{ok:true,effects:1,rollbackRefused:true,driftRefused:true});
  }
  assert.deepEqual(run("external_occurrences"), {
    ok:true, externalOccurrences:4, replay:true, restart:true, sourceBound:true,
    stalePayloadDenied:true, recurrence:false
  });
  return ["direct-command-handler-recurrence","denied-unbound-schedule-permission",
    "command-handler-private-reference-revocation","external-command-handler-single-occurrence"];
}

