# SPEC-1543 Operator v2 retain-data service removal

Status Active. Development. Core #1543, operator parity plan and SPEC-006.

- SR-1. The existing per-service removal form reports live availability, six
  retention categories, and a removal-only revision. Require authenticated
  workspace read access. Grant mutation to administrators with the guarded
  configuration-write scope and Core service registration permission.
  Reserve Core's @ namespace, baseline services and providers. Refuse any registered
  dependent, active/uncertain service custody, or an unsafe source. Windows
  cannot grant a revision until retained-tree ACL custody is proven.
- SR-2. The existing service preview and execute routes admit only
  `service_remove_retain_data` with preview input `{ retainData: true }`. Bind approval to the live
  definition, directory and manifest identity, process ownership, dependency
  graph, workspace, generation and allocation. Execute requires the exact plan,
  guarded actor/client confirmation, and explicit sensitive confirmation.
- SR-3. Use the existing durable operation, readback, audit and exact retry
  contract. Under runtime mutation serialization and workspace lifecycle custody,
  recheck the plan and atomically move the exact service directory out of active
  discovery into a private same-filesystem location. Active registration and all
  in-tree installed runtime artifacts disappear together. After detachment the
  runtime monitor and update scheduler must not restart, probe, or update the
  removed service, even though the generation's boot registry still carries its
  last known definition. Retain original
  config, data, backups, logs, private recovery and artifact bytes in custody.
  Preserve external paths and generation-wide reservations. No purge, service
  stop, shell hook, or automatic restore is part of removal. An interrupted
  dispatch without authoritative completion is unknown and is never rerun.
- SR-4. Prove availability, policy and stale binding denials, retained data,
  projection absence, and operation retry/readback with unit and real HTTP
  evidence through the v2 product runner.
