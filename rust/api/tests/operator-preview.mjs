import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { operatorV2Effects } from "../../../dist/server/operator-v2.js";

const binary = join(process.argv[2], "examples", "operator-preview" +
  (process.platform === "win32" ? ".exe" : ""));
const native = (action, id = "demo") => JSON.parse(
  execFileSync(binary, [action, id], {timeout: 5000, encoding: "utf8"}),
);
for (const action of [
  "service_start", "service_stop", "service_restart", "service_configure",
  "service_reload", "setup_step_run", "update_check", "update_download",
  "update_install",
]) {
  assert.deepEqual([native(action)], operatorV2Effects(action, []), action);
}
// The installed artifact still needs an independent configure request.
assert.equal(native("service_install"), "install_runtime");
assert.deepEqual(operatorV2Effects("service_install", []),
  ["install_runtime", "materialize_config"]);
for (const [action, id, effect] of [
  ["runtime_start_all", "runtime", "start_runtime"],
  ["runtime_stop_all", "runtime", "stop_runtime"],
  ["runtime_reload", "runtime", "reload_runtime"],
  ["runtime_set_autostart", "startup-on", "enable_autostart"],
  ["runtime_set_autostart", "startup-off", "disable_autostart"],
  ["runtime_set_autostart", "runtime", null],
  ["service_runtime_start_all", "runtime", null],
]) assert.equal(native(action, id), effect);
console.log("PASS operator effect names and separate native install/configure boundary");
