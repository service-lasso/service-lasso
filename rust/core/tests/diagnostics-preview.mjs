// Generated local CLI comparison. No output path or export command is admitted.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdtempSync,
  mkdirSync,
  writeFileSync,
  readdirSync,
  readFileSync,
  rmSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { randomUUID } from "node:crypto";
const program = resolve(process.argv[2]);
const root = mkdtempSync(join(tmpdir(), "preview-trial-"));
const servicesRoot = join(root, "services"),
  workspaceRoot = join(root, "workspace");
const secret = randomUUID();
const inventory = new Map();
function add(id, totals) {
  const dir = join(servicesRoot, id);
  const logs = join(dir, "logs", "runtime");
  mkdirSync(logs, { recursive: true });
  const env = totals[0] ? { Z_LAST: secret, ALPHA: secret } : {};
  const globalenv = totals[1] ? { REGION: secret } : {};
  const manifest = {
    id,
    name: id,
    description: "Generated local service",
    executable: "unused",
    env,
    globalenv,
  };
  writeFileSync(join(dir, "service.json"), JSON.stringify(manifest));
  for (const [i, name] of ["service", "stdout", "stderr"].entries()) {
    if (totals[i])
      writeFileSync(
        join(logs, name + ".log"),
        ("token=" + secret + "\r\n   \n").repeat(totals[i]),
      );
  }
  inventory.set(id, {
    id,
    root: dir,
    totals,
    envKeys: Object.keys(env),
    globalenvKeys: Object.keys(globalenv),
    brokerPresent: false,
    commandRedacted: false,
  });
}
function snapshot() {
  return readdirSync(root, { recursive: true, withFileTypes: true })
    .map((entry) => {
      const path = join(entry.parentPath, entry.name);
      return [path, entry.isFile() ? readFileSync(path).toString("hex") : null];
    })
    .sort();
}
function invoke(facts, refuse = false) {
  const r = spawnSync(program, [], {
    env: { ...process.env, PATH: "" },
    input: JSON.stringify(facts),
    encoding: "utf8",
    timeout: 15000,
  });
  assert.ifError(r.error);
  assert.equal(r.signal, null);
  assert.ok(!r.stdout.includes(secret) && !r.stderr.includes(secret));
  if (refuse) {
    assert.equal(r.status, 1);
    assert.equal(r.stdout, "");
    return r.stderr;
  }
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stderr, "");
  return JSON.parse(r.stdout);
}
function paired(selected) {
  const args = [
    "dist/cli.js",
    "diagnostics",
    "bundle",
    selected ?? "baseline",
    "--preview",
    "--services-root",
    servicesRoot,
    "--workspace-root",
    workspaceRoot,
  ];
  const reference = (...flags) => {
    const result = spawnSync(process.execPath, [...args, ...flags], {
      encoding: "utf8",
      timeout: 30000,
    });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    assert.ok(!result.stdout.includes(secret));
    return result.stdout;
  };
  const raw = reference("--json"),
    data = JSON.parse(raw);
  const services = data.services.map((s) => inventory.get(s.serviceId));
  assert.equal(services.length, selected ? 1 : inventory.size);
  const facts = {
    generatedAt: data.generatedAt,
    version: data.runtime.version,
    servicesRoot,
    workspaceRoot,
    selected,
    services,
  };
  const actual = invoke(facts);
  assert.deepEqual(actual.json, data);
  assert.equal(JSON.stringify(actual.json, null, 2) + "\n", raw);
  assert.equal(actual.text, reference());
  return facts;
}
let complete = false;
try {
  mkdirSync(servicesRoot);
  paired(null);
  add("@demo", [43, 1, 40]);
  add("plain", [0, 0, 0]);
  const before = snapshot();
  paired(null);
  paired("plain");
  const facts = paired("@demo");
  const [s] = facts.services;
  for (const patch of [
    { selected: "plain" },
    { services: [] },
    { services: [{ ...s, totals: [1, 2] }] },
    { services: [{ ...s, totals: [1, 2, 2 ** 53] }] },
    { services: [{ ...s, envKeys: ["x", "x"] }] },
    { services: [{ ...s, envKeys: ["a\nb"] }] },
    { services: [{ ...s, command: secret }] },
    { selected: null, services: [s, { ...s, id: "_40demo" }] },
    { selected: null, services: [s, { ...s, id: "@DEMO" }] },
    { services: [{ ...s, root: workspaceRoot + "/other" }] },
    { generatedAt: "not-a-date" },
    ...["..", ".", "../alias", "NUL", "a\\b", " ".repeat(257)].map((id) => ({
      selected: id,
      services: [{ ...s, id }],
    })),
  ]) {
    invoke({ ...facts, ...patch }, true);
  }
  // Both the metadata and JSON projection fit. Only the final JSON + text
  // envelope crosses the limit, so require the precise pre-write refusal.
  const many = Array.from({ length: 5 }, (_, i) => ({
    ...s,
    id: "fixture" + i,
    root: join(servicesRoot, "fixture" + i),
    envKeys: Array.from({ length: 512 }, (_, j) => "A".repeat(220) + j),
  }));
  assert.match(
    invoke({ ...facts, selected: null, services: many }, true),
    /encoded preview exceeds limit/,
  );
  assert.deepEqual(snapshot(), before);
  console.log(
    "PASS four paired local CLI JSON and text previews, 18 refusals, unchanged fixture",
  );
  complete = true;
} finally {
  if (complete) rmSync(root, { recursive: true, force: true });
  else console.error("Retained failed preview trial", root);
}
