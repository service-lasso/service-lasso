# Source archive rehearsal

Run on Linux x64 with Python 3.11 or newer, a trusted native process fixture
and a private working directory. Use the release controller's independent
candidate pins. Never build a trusted pin list from a download being verified.

    python3 -B rust/acceptance/installed_rust.py --pins "$PINS" --fixture "$FIXTURE"

The input JSON has exactly two keys, `prior` and `current`. Each contains
`core` and `cli` objects. Each of those contains `path` (the local tar.gz),
`sha256` (trusted lower-case archive digest), `version` and `revision` (full
source commit). The trusted fixture is the Rust lasso-process-fixture binary
from the process crate. The controller verifies both pairs before executing
anything. It uses only the archive payloads, with an empty product PATH.

The same isolated workspace visits prior, current, then prior. Each visit
proves REST reads and observer denial, MCP initialization, tool read and
denial, CLI list and refusal, real service startup and stop, and normal
owner exit. Replaying earlier start receipts must return the original result
while the service stays stopped. A failed visit exits nonzero and retains
the isolated workspace for investigation. Treat any retained state as private.

A zero exit only covers this rehearsal. The receipt always has `qualified=false`.
TUI, catalog installation, supervised recovery, other native targets, the
installed release gate and migration evidence remain separate requirements.
