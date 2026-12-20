# Service Lasso

![Service Lasso brings your services together: manifests, runtime, browser controls, and secrets.](docs/static/img/service-lasso-overview.svg)

[![Docs build](https://github.com/service-lasso/service-lasso/actions/workflows/docs-site.yml/badge.svg?branch=develop)](https://github.com/service-lasso/service-lasso/actions/workflows/docs-site.yml?query=branch%3Adevelop) [![Node.js 22+](https://img.shields.io/badge/Node.js-22%2B-43853d?logo=nodedotjs&logoColor=white)](https://nodejs.org/) [![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

**Run the services your app needs. Manage them in one place.**

Service Lasso installs, configures, starts, and monitors local services for you. Give it a service manifest; it handles downloads, dependencies, and startup order, with a browser UI to see what's running.

Use it to bring up a local app stack or ship supporting services with a Node, web, or desktop app. Manage native service processes through the UI, CLI, or HTTP API.

## Quick start

```sh
git clone https://github.com/service-lasso/service-lasso
cd service-lasso
npm ci
npm start          # keep this running
npm run tui        # in a second terminal, same folder
```

`npm start` prints where Service Lasso is running. The very first time, it also
shows a link to finish a one-time setup in your browser; on the first-run screen,
use both copy buttons; Continue unlocks after both values are copied and you tick
"I saved this token". Then `npm run tui` builds the latest official TUI `develop`
Rust operator from source. On Linux the official source signs in through the existing same-user
Core session; elsewhere use `--connect` to sign in, or export your
ordinary operator token as `SERVICE_LASSO_API_TOKEN`. Needs Node.js 22+, Git and
stable Rust with Cargo (edition 2024). The first build can take a while.
Use `npm run tui:go` for remote OAuth, saved profiles and Go-only operations.
It needs Go matching the companion go.mod. `SERVICE_LASSO_TUI_GO` may
name an absolute Go executable. `npm run cli` uses the installed client.

## Install from a release

Each stable release on the [Releases page](https://github.com/service-lasso/service-lasso/releases/latest)
ships `service-lasso-bundled-<tag>-<platform>` archives (Core, its production
`node_modules` and the baseline `services/`) for `linux`, `win32` and
`darwin`, plus `SHA256SUMS.txt` and CycloneDX SBOMs. With Node.js 22:

```sh
tar xzf service-lasso-bundled-<tag>-linux.tar.gz
cd service-lasso-bundled-<tag>
node dist/cli.js start
```

On Windows, extract the `-win32.zip` and run `node dist\cli.js start`.

## Start the recommended stack from a clone

Install **Node.js 22.12+**, **npm**, and **Git**. Internet access is needed for
service releases on the first start. Core itself does not require Go.

```sh
git clone --single-branch --branch main https://github.com/service-lasso/service-lasso.git
cd service-lasso
npm ci
npm start
```

Keep this terminal open. This builds Core and uses its owned baseline startup to
install/configure the recommended services from `services/`, with persistent data
in `workspace/`. Core prefers the API at **http://127.0.0.1:17883** and
automatically picks another free port when that port is busy, so a second clone
can run alongside an existing Core. Startup reports the actual API URL. First-use downloads can take several minutes. Unsupported provider
artifacts are explicitly skipped; this is the real managed stack, not a fixture.

Open the **Service Admin** URL reported by startup (default
**http://127.0.0.1:17700/**). Complete first-run setup and privately save its
credentials and recovery information. Regular services wait for onboarding.
Successful setup resumes the selected prepared baseline services automatically
in the same runtime; no manual restart is needed. Saved autostart settings govern
subsequent ordinary Core starts; they do not widen this managed baseline selection.
`--noautostart` keeps this launch API-only. Use Admin to inspect
any service-specific prerequisites or failures. Once running, try the [Echo service](http://127.0.0.1:4010/).
[First-run help →](docs/quick-start.md)

From another terminal in the same checkout:

```sh
npm run status
npm stop
npm start
# Or restart the same workspace in one foreground command:
npm restart
```

Ctrl+C in the start terminal also shuts down the owned runtime. Stop/restart use
Core's workspace ownership checks and retain data. Use the same
`SERVICE_LASSO_WORKSPACE_ROOT` (and `SERVICE_LASSO_SERVICES_ROOT` if customized)
for every command. `SERVICE_LASSO_PORT` sets the preferred API port; Core falls
back to another free port when it is already in use, so point clients at the
actual URL reported by startup. An explicit port, for example
`npm start -- --port 18080`, is treated the same way. Pass
`--port-policy fixed` if you require that exact port and want startup to fail
instead of moving. The separate [demo commands](docs/demo/README.md) use their own
demo workspace.

If another program or another checkout already holds the preferred port, Core
simply chooses a free port and reports it. The running Core and its workspace are
left alone; do not delete another instance's workspace or stop an unrelated
process.

Baseline failures name the service, lifecycle action, observed startup phase and a
safe reason (for example `phase=health_check reason=required_readiness_failed`).
`github_release_metadata_rate_limited` means wait for the public API limit to
reset before retrying. An unclassified failure reports `<action>_failed` rather
than exposing exception text. Startup stops at the first failure and rolls back
its owned work; later services have not been proved running. Inspect that
service's private diagnostics in the same workspace before retrying.

## CLI and TUI for that same instance

Core prepares the pinned `@tui` and `@cli` releases during baseline startup.
It launches each installed binary in your terminal on demand. The CLI release
supports Windows x64 and Linux x64.

Run the TUI from the same checkout and workspace environment as Core:

```sh
node dist/cli.js tui
```

This command launches the installed release. The launcher finds the Core instance
for the selected workspace, including on a custom port. On Linux with an
onboarded Core running under the same user, it opens Stack automatically.
For development, `npm run tui -- <flags>` fetches the official companion TUI
`refs/heads/develop` on every launch, prints the resolved full commit, and builds
it under ignored `.operator-tools/live-tui/`. Fetch/build errors stop the launch;
there is no stale packaged fallback. It discovers this checkout's Core API and
preserves flags and terminal IO. The canonical official source can use the existing Linux same-user session,
with a loopback and generation check. Rust uses numeric loopback HTTP endpoints
and tries Core's local identity when no credential is available. Press F6 or run
`npm run tui -- --connect` for manual setup. Go retains automatic interactive
sign-in when no environment token is provided. Explicit local source never
receives that automatic session.
To work on local TUI edits, set `SERVICE_LASSO_TUI_SOURCE` to the root of that Git
checkout. That explicit override builds its working tree without fetching or
changing it. Packaged commands and release pins remain independent.

With a paired @tui release, `service-lasso tui` opens Rust for the detected
local numeric loopback Core. The provider checks the Rust executable before
launch. Use `service-lasso tui --go` for the compatibility client or
`service-lasso tui --rust --demo` for offline exploration after installation.
Older Go-only provider releases ignore the local Rust preference.

For remote sign-in, use `node dist/cli.js tui --connect`, confirm the HTTPS target,
then enter the OAuth bearer credential in the masked field. Existing named
profiles, explicit URLs and environment credentials are also supported.

To list services from the same checkout, run:

```sh
node dist/cli.js cli operator services
```

`npm run cli -- operator services` invokes the same installed binary. On Linux,
the local CLI signs in automatically after onboarding and credential
acknowledgement when both processes run under the same user. Use `--core-url`
or `--connection` to select a different instance. When you set custom services
or workspace roots, export them in both the startup and operator terminals.
Use Arrow keys, Tab and Enter to navigate the attached TUI, then `q` to quit.

### Release-backed client providers

`service-lasso tui` and `service-lasso cli` are available when Core's package
command is on `PATH`. The launcher checks that the installed binary matches
the checked-in release tag, platform and archive checksum.

## API-only development alternate

```sh
npm start -- --noautostart
# Or invoke the explicit serve entrypoint with your own port:
npm run serve -- --noautostart --port 18080
```

The opt-out skips service startup for this launch and preserves the saved
startup preference. `npm run dev` retains the development server flow.

## Make it yours

**[Add PostgreSQL and connect an app →](docs/getting-started/intermediate-make-todo-app-durable.md)** · [Let your agent do it →](docs/agent-prompts.md)

- **Bring your services.** Describe how to install and run each one in a `service.json` manifest. [Write a service →](docs/service-authoring/overview.md)
- **Choose ready-made services.** Browse databases, runtimes, proxies, and other services you can add to your app. [Service catalog →](docs/service-catalog.md)
- **Embed the runtime.** Use the npm package or start from a Node, web, Electron, or Tauri reference app. [CLI, API, and npm →](docs/runtime/README.md) · [App templates →](docs/reference-apps.md)

[Demo commands, ports, and troubleshooting →](docs/demo/README.md)

## Go further

| When you need to… | Read |
| --- | --- |
| Run services, check health, logs, recovery, or backups | [Run and manage services](docs/operations/README.md) |
| Create a release-backed service | [Build a service](docs/service-authoring/overview.md) |
| Add Lasso to an application | [Use Service Lasso in your app](docs/integration/README.md) |
| Look up stable contracts | [Technical reference](docs/reference/README.md) |
| Set up access and secret boundaries | [Security and access](docs/security/README.md) |
| Build, test, or contribute | [Contribute and maintain](docs/contributing/README.md) |

Secrets support and validation status: [capability ledger](docs/reference/secrets-capability-ledger.md). Report vulnerabilities privately using [Security Advisories](SECURITY.md).

Apache-2.0 · [License](LICENSE)
