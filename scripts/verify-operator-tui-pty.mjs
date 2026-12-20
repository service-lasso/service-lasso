import { randomBytes } from "node:crypto";
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { extractPlatformReleaseArchive, runCommand, stageReleaseArtifact } from "./release-artifact-lib.mjs";
import { verifyRetainedOperatorTools } from "./operator-tool-packaging-lib.mjs";
import { createOwnedUnavailableEndpoint } from "./operator-tui-conpty-endpoint.mjs";

import { createGaProbeCatalog, verifyGaProbeCatalog, isolateGaProbeRegistries } from "./operator-tool-ga-probe.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

if (!process.platform.startsWith("linux") && process.platform !== "darwin") {
  console.log(JSON.stringify({ ok: true, classification: "not_applicable", reason: "PTY qualification is run on Linux and macOS only." }));
  process.exit(0);
}

const architecture = process.arch === "x64" ? "amd64" : process.arch === "arm64" ? "arm64" : null;
if (!architecture) throw new Error(`unsupported TUI qualification architecture: ${process.arch}`);
const platform = process.platform === "darwin" ? `darwin-${architecture}` : "linux-amd64";
const tempRoot = await mkdtemp(path.join(os.tmpdir(), "service-lasso-tui-pty-"));
const outputRoot = path.join(tempRoot, "artifacts");
const extractRoot = path.join(tempRoot, "tui");
let extractedCoreArchive;
const pythonProbe = path.join(tempRoot, "tui-pty-probe.py");
let apiServer;
let restoreRegistries;
let catalogProof;
let unavailableEndpoint;
const previousLocalAdminToken = process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;
let primaryFailure, primaryFailureRecorded = false;

try {
  const staged = await stageReleaseArtifact({ repoRoot, outputRoot });
  const coreArchive = staged.platformArchives.find((archive) => archive.platform === process.platform);
  if (!coreArchive) throw new Error(`missing ${process.platform} Core release archive`);
  extractedCoreArchive = await extractPlatformReleaseArchive({ archivePath: coreArchive.archivePath, artifactName: staged.artifactName, platform: process.platform });
  const extractedCoreRoot = extractedCoreArchive.extractedRoot;
  const verifiedOperatorTools = await verifyRetainedOperatorTools({ artifactRoot: extractedCoreRoot });
  const operatorTools = verifiedOperatorTools.manifest;
  const tui = operatorTools.tools.find((tool) => tool.command === "service-lasso-tui" && tool.status === "available");
  const asset = tui?.assets?.find((candidate) => candidate.platform === platform);
  if (!asset || !/^[A-Za-z0-9._-]+\.tar\.gz$/u.test(asset.name) || !/^[a-f0-9]{64}$/u.test(asset.sha256)) throw new Error(`missing exact ${platform} TUI archive in staged Core artifact`);
  const stableGa = tui.receiptKind === "stable-ga";
  const archivePath = path.join(extractedCoreRoot, asset.relativePath);
  await mkdir(extractRoot, { recursive: true });
  await runCommand("tar", ["-xzf", archivePath, "-C", extractRoot]);
  const files = await readdir(extractRoot, { recursive: true });
  const executable = files.find((entry) => entry === "service-lasso-tui");
  if (!executable) throw new Error("TUI archive did not contain its expected executable");
  const connectedToken = randomBytes(32).toString("base64url");
  const unavailableToken = randomBytes(32).toString("base64url");
  unavailableEndpoint = await createOwnedUnavailableEndpoint();
  process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN = connectedToken;
  restoreRegistries = isolateGaProbeRegistries(tempRoot);
  const probeServicesRoot = stableGa ? await createGaProbeCatalog(tempRoot) : path.join(repoRoot, "services");
  const stagedCore = await import(pathToFileURL(path.join(extractedCoreRoot, "packages", "core", "index.js")).href);
  apiServer = await stagedCore.startApiServer({
    port: 0,
    servicesRoot: probeServicesRoot,
    workspaceRoot: path.join(tempRoot, "workspace"),
    autostart: false, monitor: false, updateScheduler: false,
  });
  if (stableGa) catalogProof = await verifyGaProbeCatalog(apiServer.url, connectedToken);

  await writeFile(pythonProbe, `
import fcntl, json, os, pty, select, signal, struct, sys, termios, time
exe = sys.argv[1]
api_url = sys.argv[3]
connected_token = os.environ.get("SERVICE_LASSO_PTY_CONNECTED_TOKEN", "fixture-connected-token-value")
unavailable_url = sys.argv[4] if len(sys.argv) > 4 else "http://127.0.0.1:1"
unavailable_token = os.environ.get("SERVICE_LASSO_PTY_UNAVAILABLE_TOKEN", "fixture-unavailable-token-value")
probe_home = sys.argv[5] if len(sys.argv) > 5 else os.getcwd()
stable_ga = len(sys.argv) > 6 and sys.argv[6] == "stable-ga"
def run_case(name, connected, rust=False):
    pid, fd = pty.fork()
    if pid == 0:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
        env = {"PATH": os.environ.get("PATH", ""), "HOME": probe_home, "XDG_CONFIG_HOME": probe_home, "XDG_STATE_HOME": probe_home, "TERM": "xterm-256color"}
        env["SERVICE_LASSO_API_URL"] = api_url if connected else unavailable_url
        env["SERVICE_LASSO_API_TOKEN"] = connected_token if connected else unavailable_token
        if rust: env["SERVICE_LASSO_TUI_CLIENT"] = "rust"
        os.execve(exe, [exe], env)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
    status = None
    reaped = False
    primary_error = None
    buffer = b""
    def read_until(needles, timeout, alternatives=()):
        nonlocal buffer
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            ready, _, _ = select.select([fd], [], [], min(0.25, deadline - time.monotonic()))
            if ready:
                try: chunk = os.read(fd, 4096)
                except OSError: break
                buffer = (buffer + chunk)[-65536:]
                screen = __import__("re").sub(bytes([27]) + __import__("re").escape(b"[") + rb"[0-?]*[ -/]*[@-~]", b"", buffer)
                if all(needle in screen for needle in needles) and (not alternatives or any(needle in screen for needle in alternatives)): return True
        return False
    try:
        required = [b"Service Lasso", b"Stack"] if stable_ga else [b"Service Lasso TUI"]
        alternatives = ()
        if stable_ga:
            if rust: required = [b"1 Stack", b"2 Dashboard", b"3 Graph"]
            if connected: required.extend([b"Bundle proof", b"bundle-proof", b"Current" if rust else b"live"])
            elif rust: required.extend([b"Core inventory unavailable", b"F5 retry"])
            else: required.append(b"runtime connection failed")
        else: required.append(b"Runtime identity:" if connected else b"Runtime API unavailable")
        if not read_until(required, 20, alternatives): raise RuntimeError(name + " startup state was not rendered")
        if connected and b"Runtime API unavailable" in buffer: raise RuntimeError("connected Core dashboard rendered an unavailable state")
        if connected:
            if not stable_ga:
                os.write(fd, b"d")
                time.sleep(0.3)
            os.write(fd, b"?")
            expected_help = [b"Keyboard help", b"Esc / ?"] if stable_ga else [b"d dashboard", b"esc back"]
            if rust: expected_help = [b"Keyboard and mouse", b"Esc Close"]
            if not read_until(expected_help, 10): raise RuntimeError(name + " keyboard navigation did not render help")
        if connected and stable_ga:
            os.write(fd, bytes([27]))
            time.sleep(0.3)
        os.write(fd, b"q")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            waited, value = os.waitpid(pid, os.WNOHANG)
            if waited == pid:
                status = value
                reaped = True
                break
            ready, _, _ = select.select([fd], [], [], 0.05)
            if ready:
                try: os.read(fd, 65536)
                except OSError: pass
        if status is None:
            raise RuntimeError(name + " q did not exit within the bounded terminal window")
        if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0: raise RuntimeError(name + " did not exit cleanly")
    except BaseException as error:
        primary_error = error
        raise
    finally:
        cleanup_error = None
        try:
            if not reaped:
                try:
                    waited, value = os.waitpid(pid, os.WNOHANG)
                    if waited != pid:
                        os.kill(pid, signal.SIGKILL)
                        waited, value = os.waitpid(pid, 0)
                    if waited != pid: raise RuntimeError("owned PTY child was not reaped")
                    status = value
                    reaped = True
                except BaseException as error:
                    cleanup_error = error
        finally:
            try: os.close(fd)
            except OSError as error:
                if cleanup_error is None: cleanup_error = error
        if cleanup_error is not None:
            if primary_error is None: raise RuntimeError("owned PTY cleanup failed") from cleanup_error
            try: print("owned PTY cleanup failed", file=sys.stderr)
            except OSError: pass
run_case("safe_unavailable", False)
run_case("connected_dashboard", True)
if stable_ga:
    run_case("rust_unavailable", False, True)
    run_case("rust_connected", True, True)
print(json.dumps({"ok": True, "platform": sys.argv[2], "safeStartup": "unavailable", "connectedDashboard": "rendered", "navigation": "help", "exit": "q"}))
`, "utf8");
  const probe = await runCommand("python3", [pythonProbe, path.join(extractRoot, executable), platform, apiServer.url, unavailableEndpoint.url, tempRoot, stableGa ? "stable-ga" : "historical"], { env: { PATH: process.env.PATH, SERVICE_LASSO_PTY_CONNECTED_TOKEN: connectedToken, SERVICE_LASSO_PTY_UNAVAILABLE_TOKEN: unavailableToken } });
  const result = JSON.parse(probe.stdout.trim());
  if (!result?.ok) throw new Error("PTY probe did not report success");
  console.log(JSON.stringify({ ...result, evidence: "direct-pty", artifact: staged.artifactName, ...(catalogProof ? { catalogProof } : {}) }));
} catch (original) {
  primaryFailureRecorded = true; primaryFailure = original; throw original;
} finally {
  const failures = [];
  for (const cleanup of [
    () => apiServer?.stop(),
    () => restoreRegistries?.(),
    () => unavailableEndpoint?.close(),
    () => extractedCoreArchive?.cleanup(),
    () => rm(tempRoot, { recursive: true, force: true }),
    () => {
      if (previousLocalAdminToken === undefined) delete process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN;
      else process.env.SERVICE_LASSO_LOCAL_ADMIN_TOKEN = previousLocalAdminToken;
    },
  ]) {
    try { await cleanup(); } catch (original) { failures.push(original); }
  }
  if (failures.length) throw new AggregateError([...(primaryFailureRecorded ? [primaryFailure] : []), ...failures], "PTY qualification settlement failed");
}
