import {
  runLifecycleHookPhase,
  buildLifecycleHookExecutableBindings,
} from "../../dist/runtime/recovery/hooks.js";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
const [serviceRoot, phase] = process.argv.slice(2);
const manifest = JSON.parse(
  await readFile(join(serviceRoot, "service.json"), "utf8"),
);
const service = { manifest, serviceRoot };
const bindings = await buildLifecycleHookExecutableBindings(service, [phase]);
const { ok, blocked, steps } = await runLifecycleHookPhase(
  service,
  phase,
  bindings,
);
console.log(
  JSON.stringify({
    ok,
    blocked,
    steps: steps.map(({ ok, exitCode, timedOut, failurePolicy }) => ({
      ok,
      exitCode,
      timedOut,
      failurePolicy,
    })),
  }),
);
