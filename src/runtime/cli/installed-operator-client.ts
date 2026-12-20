import { resolveActivatedOperatorExecutable } from "../updates/pinned-operator-release.js";
import { requestLocalTuiSession } from "../auth/local-tui-session.js";
import { spawn } from "node:child_process";
import { readFile, realpath, stat } from "node:fs/promises";
import { isIP } from "node:net";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { resolveRuntimeConfig, type RuntimeConfig } from "../config.js";
import { discoverServices } from "../discovery/discoverServices.js";
import { discoverRuntimeLane } from "../instance/registry.js";
import { selectArtifactPlatform } from "../setup/artifact-platform.js";
import { parseLifecycleState } from "../state/rehydrate.js";
import { readStoredState } from "../state/readState.js";

export type InstalledOperatorClient = "cli" | "tui";

const providers = {
  cli: { id: "@cli", repository: "service-lasso/service-lasso-cli", originEnv: "SERVICE_LASSO_CORE_URL" },
  tui: { id: "@tui", repository: "service-lasso/service-lasso-tui", originEnv: "SERVICE_LASSO_API_URL" },
} as const;

class UnpreparedProviderError extends Error {}

function contained(root: string, target: string): boolean {
  const relative = path.relative(root, target);
  return Boolean(relative) && relative !== ".." && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative);
}

function hasFlag(args: readonly string[], ...flags: string[]): boolean {
  return args.some(arg => flags.some(flag => arg === flag || arg.startsWith(flag + "=")));
}

function isHelpOrVersion(args: readonly string[]): boolean {
  if (hasFlag(args, "--help", "-help", "-h", "--version", "-V", "-v")) return true;
  const first = args.find(arg => !arg.startsWith("-"));
  return first === "help" || first === "version";
}

function clientLabel(client: InstalledOperatorClient): string {
  return client === "tui" ? "TUI" : "CLI";
}

function cannotPrepare(client: InstalledOperatorClient): Error {
  return new Error(
    `Service Lasso could not get the ${clientLabel(client)} ready from its pinned release. Check your internet connection, then run "npm run ${client}" again.`,
  );
}

function selectCheckoutTarget(client: InstalledOperatorClient, args: readonly string[], env: NodeJS.ProcessEnv): boolean {
  if (hasFlag(args, "--help", "-help", "-h", "--version", "-V") || env[providers[client].originEnv]) return false;
  if (hasFlag(args, "--connections", "--profile") || env.SERVICE_LASSO_API_PROFILE || env.SERVICE_LASSO_CONNECTIONS_CONFIG) return false;
  if (client === "tui") {
    return !hasFlag(args, "--api", "-api", "-connections", "-profile", "--connect", "-connect", "--demo", "--setup");
  }
  if (hasFlag(args, "--core-url", "--connection", "--token-env") || env.SERVICE_LASSO_CONNECTION) return false;
  const [group, action] = args.filter(arg => !arg.startsWith("-"));
  return group === "instance" || group === "operator"
    || (group === "service" && ["list", "register", "operation"].includes(action));
}

// The installed CLI owns the connection values and validation. Check only
// whether it has a saved selection, because the checkout environment would
// otherwise override that selection in its existing precedence order.
async function cliHasSavedTarget(): Promise<boolean> {
  try {
    const config = JSON.parse(await readFile(path.join(homedir(), ".service-lasso-cli", "config.json"), "utf8"));
    if (!config || typeof config !== "object" || Array.isArray(config)) return true;
    return Boolean(config.coreUrl || config.defaultConnection);
  } catch (error) {
    return (error as NodeJS.ErrnoException | undefined)?.code !== "ENOENT";
  }
}

async function checkoutTarget(config: RuntimeConfig): Promise<{ origin: string; generationId: string } | null> {
  const lane = await discoverRuntimeLane(config);
  if (lane.classification !== "selected" || !lane.endpoint) return null;
  const url = URL.parse(lane.endpoint);
  if (!url || url.protocol !== "http:" || url.username || url.password ||
      url.pathname !== "/" || url.search || url.hash) return null;
  const loopback = ["localhost", "[::1]"].includes(url.hostname)
    || (isIP(url.hostname) === 4 && url.hostname.startsWith("127."));
  return loopback && lane.selectedGenerationId ? { origin: url.origin, generationId: lane.selectedGenerationId } : null;
}

async function prepareViaCoreApi(id: string, origin: string, token: string): Promise<void> {
  for (const action of ["install", "config"] as const) {
    const response = await fetch(`${origin}/api/services/${encodeURIComponent(id)}/${action}`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({ confirm: true }),
      signal: AbortSignal.timeout(120_000),
    });
    const payload = await response.json().catch(() => null) as { ok?: boolean } | null;
    if (!response.ok || payload?.ok === false) throw new Error(`Core could not ${action} ${id}.`);
  }
}

function runCaptured(args: readonly string[]): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    const child = spawn(process.execPath, args, {
      cwd: process.cwd(), env: process.env, shell: false, stdio: ["ignore", "pipe", "pipe"],
    });
    let stderr = "";
    child.stdout?.resume();
    child.stderr?.setEncoding("utf8");
    child.stderr?.on("data", (chunk: string) => { stderr = (stderr + chunk).slice(-4096); });
    child.once("error", reject);
    child.once("exit", (status) => {
      if (status === 0) resolve();
      else reject(new Error(stderr.trim() || `Checkout Core CLI exited with status ${status ?? "unknown"}.`));
    });
  });
}

async function prepareViaCheckoutCli(id: string, config: RuntimeConfig): Promise<void> {
  const cliPath = fileURLToPath(new URL("../../cli.js", import.meta.url));
  const roots = ["--services-root", path.resolve(config.servicesRoot), "--workspace-root", path.resolve(config.workspaceRoot)];
  await runCaptured([cliPath, "install", id, ...roots]);
  const [
    { ensureRuntimeConfig },
    { createServiceRegistry },
    { rehydrateDiscoveredServices },
    { writeServiceState },
    { configService },
  ] = await Promise.all([
    import("../config.js"),
    import("../manager/DependencyGraph.js"),
    import("../state/rehydrate.js"),
    import("../state/writeState.js"),
    import("../lifecycle/actions.js"),
  ]);
  const runtimeConfig = await ensureRuntimeConfig(resolveRuntimeConfig({
    servicesRoot: config.servicesRoot, workspaceRoot: config.workspaceRoot, version: config.version,
  }));
  const discovered = await discoverServices(runtimeConfig.servicesRoot);
  await rehydrateDiscoveredServices(discovered);
  const registry = createServiceRegistry(discovered);
  const service = registry.getById(id);
  if (!service) throw new Error(`Checkout Core could not find ${id}.`);
  const state = parseLifecycleState(service, await readStoredState(service.serviceRoot));
  if (!state?.installed) throw new Error(`Checkout Core could not install ${id}.`);
  if (!state.configured) {
    const result = await configService(service, registry, { workspaceRoot: runtimeConfig.workspaceRoot });
    await writeServiceState(service, result.state);
    if (!result.ok) throw new Error(result.message);
  }
}

async function prepareProviderForLaunch(
  client: InstalledOperatorClient,
  config: RuntimeConfig,
  id: string,
): Promise<void> {
  const target = await checkoutTarget(config).catch(() => null);
  if (!target) throw cannotPrepare(client);
  console.error(`Getting the ${clientLabel(client)} ready…`);
  try {
    if (process.platform === "linux") {
      const token = await requestLocalTuiSession({
        workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot),
        generationId: target.generationId, origin: target.origin,
      }).catch(() => null);
      if (token) {
        await prepareViaCoreApi(id, target.origin, token);
        return;
      }
    }
    await prepareViaCheckoutCli(id, config);
  } catch {
    throw cannotPrepare(client);
  }
}

export async function launchInstalledOperatorClient(
  client: InstalledOperatorClient,
  args: readonly string[],
): Promise<number> {
  const { id, repository, originEnv } = providers[client];
  const config = resolveRuntimeConfig();
  const service = (await discoverServices(config.servicesRoot)).find(candidate => candidate.manifest.id === id);
  const artifact = service?.manifest.artifact;
  if (!service || service.manifest.role !== "provider" || service.manifest.enabled === false
      || artifact?.source.repo !== repository || !artifact.source.tag
      || artifact.source.channel || artifact.source.tag.toLowerCase() === "latest") {
    throw new Error(`No pinned release provider ${id} is configured in the selected services root.`);
  }

  const selected = selectArtifactPlatform(artifact.platforms);
  if (!selected) throw new Error(`Provider ${id} has no release for this host platform and architecture.`);
  const definition = selected.definition;
  const sha256 = definition.checksum?.value ?? definition.sha256;
  const unavailable = () => new UnpreparedProviderError(
    `Provider ${id} is not prepared from its pinned release. Install and configure it through Core before launching.`,
  );
  if (!sha256 || !definition.assetName || !definition.command) throw unavailable();

  const verify = async (): Promise<{ executable: string; activated: string | null }> => {
    const state = parseLifecycleState(service, await readStoredState(service.serviceRoot));
    const installed = state?.installArtifacts.artifact;
    if (!state?.installed || !state.configured) throw unavailable();
    const activated = await resolveActivatedOperatorExecutable(service).catch(() => { throw unavailable(); });
    if (activated) return { executable: activated, activated };
    if (!installed?.extractedPath
        || installed.sourceType !== "github-release" || installed.repo !== repository
        || installed.tag !== artifact.source.tag || installed.assetName !== definition.assetName
        || installed.archiveType !== definition.archiveType || installed.command !== definition.command
        || installed.checksum?.assetName !== definition.assetName
        || installed.checksum.expected !== sha256 || installed.checksum.actual !== sha256) {
      throw unavailable();
    }

    try {
      const root = await realpath(service.serviceRoot);
      const extracted = await realpath(installed.extractedPath!);
      const command = await realpath(path.resolve(extracted, definition.command!));
      if (contained(root, extracted) && contained(extracted, command) && (await stat(command)).isFile()) {
        return { executable: command, activated: null };
      }
    } catch {
      // Missing and replaced files have the same operator recovery.
    }
    throw unavailable();
  };

  let verified: { executable: string; activated: string | null };
  try {
    verified = await verify();
  } catch (error) {
    if (!(error instanceof UnpreparedProviderError) || isHelpOrVersion(args)) throw error;
    await prepareProviderForLaunch(client, config, id);
    try {
      verified = await verify();
    } catch (error) {
      if (error instanceof UnpreparedProviderError) throw cannotPrepare(client);
      throw error;
    }
  }
  const { executable, activated } = verified;

  const env = { ...process.env };
  const forwarded = [...(activated ? [] : definition.args ?? []), ...args];
  // Only the verified checkout target may opt a plain session into Rust.
  // Older pinned providers ignore this hint. Explicit flags retain their own semantics.
  if (client === "tui") delete env.SERVICE_LASSO_TUI_CLIENT;
  if (selectCheckoutTarget(client, forwarded, env) && !(client === "cli" && await cliHasSavedTarget())) {
    const target = await checkoutTarget(config).catch(() => {
      throw new Error("Cannot verify the running Core for this checkout. Run service-lasso instance or select an explicit connection.");
    });
    if (target) {
      env[originEnv] = target.origin;
      const origin = new URL(target.origin);
      if (client === "tui" && !forwarded.length && origin.hostname !== "localhost" && origin.port) {
        env.SERVICE_LASSO_TUI_CLIENT = "rust";
      }
      const sessionEnv = client === "tui" ? "SERVICE_LASSO_API_TOKEN" : "SERVICE_LASSO_CORE_TOKEN";
      const explicitCredential = client === "tui"
        ? hasFlag(forwarded, "--token-env", "-token-env") || env.SERVICE_LASSO_API_TOKEN_ENV || env.SERVICE_LASSO_API_TOKEN
        : env.SERVICE_LASSO_CORE_TOKEN || env.SERVICE_LASSO_CLI_LOCAL_ADMIN_TOKEN;
      if (process.platform === "linux" && !explicitCredential) {
        const token = await requestLocalTuiSession({
          workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot),
          generationId: target.generationId, origin: target.origin,
        }).catch(() => null);
        const current = await checkoutTarget(config);
        if (!current || current.generationId !== target.generationId || current.origin !== target.origin) {
          throw new Error(`The owning Core generation changed before ${client.toUpperCase()} launch.`);
        }
        if (token) env[sessionEnv] = token;
      }
    }
    else if (client === "tui") {
      const selector = forwarded[0] === "--rust" || forwarded[0] === "--go";
      forwarded.splice(selector ? 1 : 0, 0, "--connect");
    }
    else throw new Error("No running Core found for this checkout. Run service-lasso start or pass --core-url.");
  }

  return await new Promise<number>((resolve, reject) => {
    const child = spawn(executable, forwarded, { cwd: process.cwd(), env, shell: false, stdio: "inherit" });
    child.once("error", () => reject(new Error(`Unable to launch installed provider ${id}.`)));
    child.once("exit", (status) => resolve(status ?? 1));
  });
}
