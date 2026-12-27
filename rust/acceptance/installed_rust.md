# Source archive rehearsal

Run on Linux x64 or ARM64 with Python 3.11 or newer, tmux, a trusted native process fixture
and a private working directory. Use the release controller's independent
candidate pins. Never build a trusted pin list from a download being verified.

    python3 -B rust/acceptance/installed_rust.py --pins "$PINS" --fixture "$FIXTURE" --tui "$TUI" --tui-sha256 "$TUI_SHA256"

The input JSON has exactly two keys, `prior` and `current`. Each contains
`core` and `cli` objects. Each of those contains `path` (the local tar.gz),
`sha256` (trusted lower-case archive digest), `version` and `revision` (full
source commit). The trusted fixture is the Rust lasso-process-fixture binary
from the process crate. Use the independently pinned development Rust TUI binary for the live recovery check. The controller verifies both pairs before executing
anything. The installed launcher, gateway, API and CLI come from the archives. All product processes run with an empty PATH.

The same isolated workspace visits prior, current, then prior. Each visit
proves REST reads and observer denial, MCP initialization, tool read and
denial, CLI list and refusal, real service startup and stop, and normal
owner exit. Replaying earlier start receipts must return the original result
while the service stays stopped. A failed visit exits nonzero and retains
the isolated workspace for investigation. Treat any retained state as private.

A zero exit only covers this rehearsal. The receipt always has `qualified=false`.
Catalog installation of both clients, other native targets, the
installed release gate and migration evidence remain separate requirements.

On each visit the controller opens a private tmux session. It verifies the
live Stack inspector, Linux process ancestry and executable hashes before
signalling the specific worker via pidfd. The recovered epoch and worker
must change while service and terminal PIDs stay unchanged. Two additional
uptime readings and fresh API, CLI and MCP reads confirm recovery. The TUI
is a source build. It cannot satisfy the installed catalog client gate.

Before crediting a visit, the controller waits for the held Linux pidfds
of the gateway, both API workers, service custodian, demonstrated service
and TUI to report exit. A clean launcher status alone is insufficient.

## Signed worker trial with Rust candidates

Run `python3 -B rust/acceptance/rust_channel_refusals.py "$PINS"` then
`python3 -B rust/acceptance/rust_channel.py "$PINS"` on Linux x64 or ARM64 with tmux,
Python cryptography and the checkout's SDK dependencies. Supply a trusted
local JSON object with these three fields.

* `archives` is one verified Core and Rust CLI pair in the format above.
* `tui` identifies an independently trusted Rust TUI build by `path` and
  `sha256`. A hash establishes identity against the supplied pin. It cannot
  establish the implementation language of an arbitrary executable.
* `fixtures` maps `lasso-process-fixture`, `examples/unstable` and
  `examples/channel-candidate` to separate Rust build pins of the same form.

Source pins must come from trusted builds. The gateway, API, custodian,
CLI and TUI run with an empty PATH. Node runs the external SDK assertions.
A transient signing key tests worker replacement and rollback in isolation.
This receipt stays separate from the installed catalog and multi-host gates.

## Single-executable TUI archive trial

Run `python3 -B rust/acceptance/installed_suite_refusals.py "$PINS"` then
`python3 -B rust/acceptance/installed_suite.py "$PINS"` with the Linux x64 or ARM64
prerequisites above. The externally trusted JSON input has three fields.

* `releases` is the prior/current archive pair used in the returning rehearsal.
* `fixtures` is the signed channel fixture map.
* `tui` contains path, sha256, binarySha256, version and revision from an
  independently trusted #380 Linux development build. Do not derive these
  pins from the archive being tested.

The controller verifies the single canonical USTAR member, executes its
identity check with an empty PATH, then passes the same digest to both
existing trials. Receipts remain development evidence only. The current
release path and catalog, other hosts and complete TUI functionality are
independent gates.

Run `python3 -B rust/acceptance/installed_routes.py "$PINS"` separately
using the same pins for offline routing. It copies catalog manifests into
a disposable root and seeds the verified-cache layout with the exact
candidate archives. The packaged launcher must verify the cached artifacts
before running either client. Missing entries, swapped executables and
changed source archives must fail. No cold download is credited.

### Installed keyboard reload (#2546)

Run `python3 -B rust/acceptance/installed_reload.py ABSOLUTE_SUITE_PINS ABSOLUTE_TUI_REPOSITORY`
on Linux x64 or ARM64. Use the trusted #2542 pins, including the process fixture.
The local TUI Git object database must contain the exact pinned TUI commit
with its reviewed reload test, terminal driver and decoder. No checkout or
live workspace is used. Two private homes exercise the packaged launcher,
Core and TUI. Each requires a live undeclared-action denial and a declared
reload with empty-confirmation refusal, one submission, one append, the same
service PID and confirmed shutdown. Failures retain the private trial.
The result describes development packages only.

## Catalog launch during worker recovery

Run `python3 -B rust/acceptance/installed_catalog.py "$PINS"` on the same
Linux x64 or ARM64 test host with the trusted installed-suite pins, a locked Rust
toolchain and tmux. The current visit uses the actual product launcher
and verified CLI and TUI payloads in a separate fresh client cache. Cargo
is used by the controller only for the #2554 local archive transport.
All deployed client processes receive an empty PATH. The two prior visits
retain their direct launch contract. Verify the middle receipt contains
both catalog archive hashes and check that the prior receipts match.

This tests local candidate archives. It cannot qualify public downloads,
release adoption, or the other native targets.

## One release set for the installed journeys

On Linux x64 or ARM64, run the following commands with an independently verified
pin file and a local TUI checkout containing its pinned revision. Keep the
receipt outside the source checkout.

    python3 -B rust/acceptance/installed_controller.py "$PINS" "$TUI_REPOSITORY" > "$RECEIPT"
    python3 -B rust/acceptance/installed_controller_refusals.py "$PINS" "$RECEIPT"

Use the installed-suite format with releases.prior and releases.current,
a tui archive pin including binarySha256, and fixtures for the process
fixture, unstable worker and channel candidate. Each fixture needs its
trusted path and SHA-256. The source checkout must contain the matching
acceptance drivers. The controller checks the pin file, archives and
fixture identities before and after each stage. It exercises installed
direct clients, launcher routing, live catalog clients, signed channel
rollback and keyboard reload. The negative controls mutate the resulting
receipts. Success is limited to the tested Linux development archives.

Run on Linux x64 or ARM64 with Python 3.11 and cryptography, tmux, Cargo and
the locked MCP client dependencies installed via npm ci. These tools
drive the trial externally. Failed trials retain private staging paths
reported on stderr for investigation. Keep those directories private.


Use one native Linux runner per architecture. The controller reads the
kernel machine directly and binds every archive, fixture, catalog platform
and receipt to that host. Provide the same pin schema on both hosts, with
independently verified builds for each. Header tests exercise selection and
refusal only. An x64 run gives no ARM64 execution evidence.

The installed controller also uses rustc to compile the two-process
cancellation fixture from the pinned TUI test sources. The installed Rust
launcher, gateway, API and terminal run with an empty PATH. Both command
and setup trials use private workspaces at 80×24 and 120×36, with a normal
response and a dropped cancellation response. The receipt requires eight
distinct trials, including one execute, one cancel and two observed exits
per trial. To isolate that journey, run the following command.

    python3 -B rust/acceptance/installed_cancellation.py "$PINS" "$TUI_REPOSITORY"

Before those eight trials the controller interrupts the keyboard driver
while the workload is live. Independent Linux process handles must confirm
exit of the launcher, gateway, API worker, terminal, custodian, command and
leaf after shutdown. A driver error alone cannot satisfy this control.
