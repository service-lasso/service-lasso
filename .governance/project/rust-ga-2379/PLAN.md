# Service Lasso · Autonomous Rust GA delivery plan
29 December 2026 · Proposed execution only · [GA tracker #2379](https://github.com/service-lasso/service-lasso/issues/2379) · [Installed qualification #2384](https://github.com/service-lasso/service-lasso/issues/2384)

[Machine-readable queue](queue.json) · [Installed qualification requirements](../../specs/SPEC-2384-installed-qualification.md) · [Release authority](../../rules/gov-09-release-authority.mdc)

## What success means

A clean machine can install, run, update, recover and roll back Core, API, MCP, CLI and TUI using Rust product executables. Service Lasso downloads operator artifacts from the configured catalog when needed. Keep the CLI and TUI archives out of npm. Separate test drivers, browser assets and user-selected managed runtimes from the product runtime. Do not require Node or Go to launch the five products. Trace executable paths and child processes as well as checking package contents.

The coordinator can report **Technically Ready for GA** for a specific verified candidate. The release owner decides GA, publication, promotion, deployment and live migration separately. Do not infer those decisions from a green workflow, previous release authorization or silence.

## Starting evidence

Remote develop heads at planning time were Core ca1ec295, CLI d0837fbe and TUI 08e9d27c. Refresh all repositories, Admin catalog identities and active ownership before execution. The [previous checkpoint](https://github.com/service-lasso/service-lasso/issues/2379#issuecomment-8146127796) reports green development CI. Its product MCP test still runs the Node package.

The full private Linux run at e5b692cd passed 124 of 129 checks. That result belongs only to that revision. Five aggregate checks hide many obligations. Migration has seven supported and ten refusal-only cases with three classes outstanding. HTTP has 19 focused comparisons and two continuity results, leaving six areas. Providers have seven cases and four unresolved issues. Clients have six CLI reads, reconnect, embedded and upgrade results, with Admin and host coverage pending. The installed Admin failure is shared by two gates. Preserve the original result and failed logs.

## Operating model

One persistent coordinator owns contracts, evidence, the queue, merge order, release boundaries and recovery after interruption. Use up to three disposable children under the current four-agent cap. Explicitly start each child with model gpt-6.1-terra and fork_turns none. Use reasoning_effort low for read-only discovery and the first wave, and allow medium or high for implementation and review. Supply a complete scoped brief. No nested delegation. The first three assignments are read-only and can retire after their evidence is recorded. The coordinator handles reviews so all three child slots can implement in parallel. Never use the same author as reviewer.

A worker owns one bounded issue through clean closure. Split broad queue rows into reviewable child issues when necessary. Each row is a planning identifier, not a newly filed ticket. Before assignment, search the owning repository for an existing issue, PR, spec, branch and worker. Reuse valid work through its owner. Never take over a foreign branch. Isolate private candidate changes into reviewed, issue-specific deltas. Never merge the private integration history wholesale.

### Dispatch loop

1. Read AGENTS, the parallel-issue-delivery skill, ordered governance and owning specs. Refresh only develop and permitted issue refs. Inventory active workers, open PRs, required rulesets, host availability, disk and evidence. Record the full SHA for every starting input.
2. Persist a coordinator-owned run ledger outside product checkouts. For every job record repository, issue, spec requirements, dependency proofs, owner, exclusive files, worktree, branch, starting SHA, tests, expected behaviors, actual result, evidence path, reviewer, reviewed SHA, CI run IDs, merge SHA, postmerge result, limitations and cleanup disposition. Keep raw private data outside issues and logs. queue.json is the initial plan. Copy it to a run-specific directory before changing state.
3. Select ready work by critical dependency, then age. Prioritize the installed Admin blocker, native runtime inventory and migration. Require all prerequisites, free file ownership and the required authority. Serialize shared gateway dispatch, workspace formats, public API schemas, controller expectations, catalog pins and workflow changes; this serialization is worker coordination (ordering and locking between workers), not an approval stop. Independent tests and fixtures may proceed in parallel. A worker may propose a contract change but cannot silently adopt it.
4. Start from current develop on one issue branch and isolated worktree. Require active spec, intent and backlog mapping before contract changes. Write a failing executable case, implement, test success and failure, sign and push each commit immediately to the explicit issue ref. No direct integration branch writes. No development access to main.
5. Review exact candidate bytes independently. Record findings and reproduce the critical case. Re-review any changed behavior. Open or refresh the issue-linked PR. Inspect current required checks and applicable scope-specific jobs. Rehearse the merge tree and coordinate shared edits. Use the normal eligible merge with exact head matching. Never bypass protections.
6. Confirm integrated bytes, rerun acceptance against the merge and update the issue. Clean only owned disposables after preserving required evidence. Retire the worker only after verified closure. Keep broad issues open when a component landed without its caller or production behavior. Fill the next free slot immediately.
7. On interruption, reload the ledger, verify current GitHub state, ownership and local worktrees, and invalidate stale dependent evidence. Resume existing work without duplicate assignments. A genuine blocker retains an owner and next action. Continue independent jobs. Send updates on merges, regressions, changed blockers or decisions.

### Worker brief

Give each worker the exact issue URL, repo, allowed ref, base SHA, path, owned files, spec sections, dependencies, acceptance commands and fixtures, failure cases, denied actions, evidence destination, reviewer and merge slot. Require one report with original and final results, hashes, PR and merge links, outstanding boundaries and cleanup. For a read-only reviewer, require an independent reproduction and findings or explicit pass. Do not create a commit for review.

## Execution order

- **First wave** — BASE, ADMIN-TRACE and MIG-MAP. Produce a revision map, a reproducible browser failure and the three migration fixture contracts. No speculative rewrite.
- **Implementation** — Use the dependency table below. Start runtime inventory and scope reconciliation early. Open the six HTTP areas separately. Keep the two existing continuity cases as regression tests. Compare unchanged reference and native responses for status, headers, schema, authorization, side effects and restart. Include pending Audit gateway adoption under #2584. Check that actual emitted errors are safe for operators.
- **Integration** — Run focused checks after each merge. At each coherent candidate run the full controller without focused flags. A green standalone projection or generated hook decision cannot replace the actual gateway or durable executor. Exercise real browser sessions, scheduled workflows and installed clients unattended. Keep failure evidence and never edit exclusions solely to improve the count.
- **Qualification** — Freeze exact source revisions, toolchains, prior versions, artifact hashes, catalog entries and build run IDs. Run a fresh install without a checkout, caches or product-side Node/Go. Test supervised death during active work, update interruption, wrong artifact refusal, reconnect, rollback and previous-reader compatibility. Check no duplicated effects, orphan processes, private data leaks or changes to original fixtures. Repeat on every applicable native host.
- **Owner decision** — Deliver a signed manifest, per-host results, traceability from requirements to tests, residual risks, rollback commands tested against that candidate and the decision record. A candidate Admin publication or repin for qualification only may proceed under the recorded owner default; any GA or release publication needed for a mandatory installed-package gate stops at that specific boundary for owner authority. Verify published bytes and rerun installed smoke tests before claiming the gate passed.

## Rules that prevent false completion

The [current GA platform scope](https://github.com/service-lasso/service-lasso/blob/ca1ec295d14451272bf2326ad51a5d4a200ea9d8/.governance/project/CURRENT_GA_PLATFORM_SCOPE.md) requires Windows and Linux. Reconcile the exact architecture list with asset policy and supported targets including x64 and ARM64. macOS is deferred for the current owner scope. Retain it wherever existing workflows require it. A missing Mac job cannot be marked successful. #1613 is closed documentation, not evidence that all validators changed. Use a separate implementation issue for any remaining discrepancy.

Do not count a retry after runner non-acquisition as a product test until it executes. Inspect annotations, preserve failures and retry the affected job only when supported. MCP product aggregation requires same-attempt artifacts from every OS, so rerun that workflow as a unit. Stop repeated unchanged retries and investigate the platform constraint. No runner mutation or reduced test requirements. Product failures require a regression case and fix or documented independent diagnosis.

Before changing installer journal semantics (#2465), registry authority (#2623), Broker recovery ownership (#2585) or publishing Admin, apply the recorded owner defaults and raise only questions the defaults do not cover, with the options and impact. Keep live credentials, real user workspaces, live cutover and release actions out of rehearsals.

Final acceptance requires all original controller obligations accounted for, every new applicable check passed, zero unexplained exclusions, exact candidate and prior-reader identity, valid native runtime evidence, complete product and host coverage, independent review, protected checks and reproducible recovery. If the suite stays unchanged, require 129/129 as the floor; this does not forbid adding legitimate new checks, and a larger suite must pass in full. Never transfer a pass from another revision. A green count alone cannot establish GA.

### Owner defaults for autonomous execution

- #2585 (BROKER): Broker socket cleanup is approved only after the child process tree has exited and endpoint identity was witnessed under the existing lease (no PID or foreign-socket adoption).
- #2623 (DISCOVERY): Use the existing verified registry authorities; escalate only if a new authority is genuinely required.
- #2465 (CLI): Keep lifecycle-v1 and previous-reader refusal unless the owner overrides, so CLI can proceed without stalling.
- Admin (#2317/#2436): Publishing or repinning a candidate Admin release for qualification only is authorized; the final GA release publication decision stays separate.
- Platform scope: Windows and Linux (x64 and ARM64 where the asset policy ships them), with macOS deferred and never counted as a pass.

## Dispatch table

Core issue numbers are unprefixed. CLI and TUI references belong to their own repositories. ALL means every preceding row. Resolve exact owning issue and file locks at dispatch.

| ID | Tracker | Depends on | Work and acceptance |
|---|---|---|---|
| BASE | #2379 #2384 | Ready | **Candidate manifest and controller**. Reproduce the full run and map private-only changes to their owning issues and develop equivalents. Record exact pins, exclusions and failures. |
| ADMIN-TRACE | #2436 | Ready | **Installed Admin browser harness**. Identify the first failing catalog identity or sign-in assertion behind invalidInstalledAdminEvidence. Compare the installed archive and source UI separately. |
| MIG-MAP | #2209 #2286 | Ready | **Previous readers and migration fixtures**. Map three remaining data classes to prior writers, target readers, recovery and actual rollback cases. Verify originals remain intact. |
| SCOPE | #2379 #1613-reference | BASE | **Platform scope and validators**. Check current applicability against actual workflows. Reconcile inventory, producers, validators and retention coherently. Demonstrate refusal of a missing required host. |
| RUNTIME | #2384 | BASE | **Installed runtime inventory**. Trace the entrypoint and children of all five products without Node or Go. Identify each remaining fallback and its owning test. |
| ADMIN | #2436 #2379 | ADMIN-TRACE, BASE | **Installed browser authentication**. Catalog install, fresh browser login, denial, durable audit, restart, logout and reauthentication on the real installed UI. Note the catalog-pinned Admin 2026.12.10-5af1452 fails real Chromium sign-in while staged 3b1a3be5 passes (#2317/#2436), so ADMIN depends on publishing a candidate Admin release or repinning the catalog. Owner default: publishing or repinning a candidate Admin release for qualification only is authorized; the final GA release publication decision stays separate. No source substitution. |
| DATA | #2209 | MIG-MAP, BASE | **Service databases and files**. Exercise supported engines, interrupted copy, restore and actual application readback. Refuse unknown data without loss. |
| LEDGER | #2286 | MIG-MAP, BASE | **Protected state and operator history**. Verify exclusive ownership, interruption, restart, revocation and previous-reader rollback. No duplicated effects or private data in reports. |
| WRITES | #2209 | MIG-MAP, BASE | **Lifecycle reverse migration**. Perform native writes, restore the prior reader and compare effects. Refuse ambiguous histories before mutation. |
| AUTH | #2248 | BASE | **HTTP authentication and permissions**. Compare role-specific successful and refused responses, login, logout and session expiry. |
| DISCOVERY | #2248 #2623 #2584 | BASE | **HTTP discovery and security, including Audit gateway adoption (#2584)**. Compare public runtime metadata, owner identity, stale entries and security projections. Include Audit gateway adoption (#2584). Owner default: use the existing verified registry authorities; escalate only if a new authority is genuinely required. |
| CONFIG | #2248 | BASE | **HTTP configuration**. Prove edit, restore, replay, stale plan refusal and exact previous-reader hash. |
| UPDATES | #2248 | BASE | **HTTP updates**. Compare check, download, install, cancellation, failure reporting and restart. |
| DIAG | #2248 | BASE | **HTTP diagnostics**. Exercise collection, redaction, export and bounded failure behavior. |
| INGRESS | #2248 | BASE | **HTTP trusted ingress**. Verify permitted viewer use, disabled default, expiration and replay refusal. |
| BROKER | #2266 #2585 | BASE | **Broker-backed providers**. Exercise provision, rotation, revocation, crash recovery and refusal of foreign ownership. Owner default: Broker socket cleanup is approved only after the child process tree has exited and endpoint identity was witnessed under the existing lease (no PID or foreign-socket adoption). |
| ENDPOINTS | #2267 #2515 | BASE | **Endpoint selectors and provider environments**. Compare aliases, dependencies, precedence, missing values and restart behavior. Include #2515: guarded reconciliation of generated configuration for ranged endpoints, and live recovery proof beyond the private staging slice merged in #2684. |
| HOOKS | #2268 #2552 | BASE | **Durable hooks and interactive services**. Wire phase decisions through execution. Verify health policy, blocked hooks, interrupted install, rollback, retry and isolation. |
| SETUP | #2261 | BROKER, ENDPOINTS | **MCP provider setup**. Exercise approval, refusal, replay and interrupted setup via both SDK transports. Verify one durable effect. #2261 was independently verified on 2026-12-27, so BASE/the coordinator should verify that evidence rather than redo #2261 work unnecessarily. |
| CORE | #2202 #2384 | RUNTIME | **Core API and supervisor**. Run startup, workflow, scheduling, missed runs, cancellation, restart and worker recovery without a JS or Go product fallback. |
| CLI | #2465 CLI#1 CLI#8 | RUNTIME | **Canonical CLI**. Compare argv, exit codes, structured output and effects. Install via catalog and verify recovery and reconnect. #2465 has an open owner hold on the I6 persistence and output contract. Owner default: keep lifecycle-v1 and previous-reader refusal unless the owner overrides, so CLI can proceed without stalling. |
| MCP | #2384 | RUNTIME | **Installed Rust MCP**. Run both transports against the full frozen inventory and denied operations. Prove reconnect and resume with the Node product absent. |
| TUI | TUI#375 TUI#376 | RUNTIME | **Rust-only TUI**. Verify single-binary archive, all seven tabs against Lab frames and interactions, live Core data, resize, terminal restoration, PTY and ConPTY reconnect. |
| RECOVERY | #2384 #2209 | CORE, CLI, MCP, TUI, HOOKS | **Update and rollback**. Run catalog-only clean install, interrupted update, bad artifact refusal, automatic recovery, TUI reconnect and rollback. Verify original services and data. |
| INTEGRATE | #2379 | ALL | **One candidate**. Build one coherent set from reviewed sources. Run the full controller, negative receipt controls and previous-reader checks. No mixed or partial proof. |
| HOSTS | #2384 #2379 | INTEGRATE, SCOPE | **Native client matrix**. Run actual installed Admin, CLI, TUI, MCP, embedded and upgrade paths on every required native OS and architecture. Bind evidence to the same candidate. Default platform scope: Windows and Linux (x64 and ARM64 where the asset policy ships them), with macOS deferred and never counted as a pass. |
| DECISION | #2379 | HOSTS | **Independent readiness review**. Verify every required receipt, CI, rollback, risks and decision records. Produce the exact-candidate technical report for the owner. |
