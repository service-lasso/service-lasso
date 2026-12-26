# Packed native embedding (#2304)

Active under #2289, #2253 and SPEC-2202 R5–R7. The npm scaffold and
workspace must expose the same six functions and TypeScript overloads.
Generate the entry and declarations from the canonical wrapper, rewriting
only their relative dist layout. Ship the explicit JS embedding adapter
without Rust binaries or archives. Preserve vendor catalog pin and payload
validation, the CLI entry, package metadata and existing defaults. Never
fall back to JS when explicit native options are invalid.

Build, stage, inspect, pack and install the ordinary artifact in an empty
generated consumer. Run the real isolated embedding suite against that
installed entry, including failure and shutdown cases. Compare declarations
and runtime names and reject missing adapter bytes. Require #2301 to land
before integration. No registry publication or live workspace.
