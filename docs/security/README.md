---
title: Security and access
slug: /security
---

# Security and access

This section describes the Core boundaries for local operator access, service secret metadata, audit history, and isolation. It does not claim service-specific security behavior or capability maturity beyond the cited canonical records.

- [Vault setup and key custody](../reference/vault-key-bootstrap.md) describes the supported first-run custody and recovery boundary.
- [Users and permissions](../reference/first-run-vault-bootstrap-permissions.md) defines local and remote first-run access rules.
- [Service secret access](../reference/service-secret-access-policy.md) defines assignment and policy metadata without exposing secret values.
- [Audit history](../reference/audit.md) describes durable metadata-only evidence.
- [Process and resource isolation](../reference/resource-isolation-model.md) defines the supported isolation ladder and honest degradation rules.
- [Service environment isolation](service-environment-isolation.md) explains custom `env` blocks, Windows process access, and Linux procfs hardening, including the same-UID limits of `hidepid`.
- [Vault TLS CA](vault-tls-ca.md) describes the built-in vault-sealed TLS CA, namespace isolation, Traefik wiring, PKCS#12 passphrase delivery, mkcert migration, and the public-only trust helper.
- [X.509 code signing and Linux ELF verification](x509-code-signing-and-elf-verification.md) describes code-signing certificate chain validation, certificate continuity, per-binary ELF digest manifests, insecure overrides, and audit events.
- [Supported capabilities and limitations](../reference/runtime-capabilities.md) is the runtime capability API contract. Consult the [capability ledger](../reference/secrets-capability-ledger.md) for maturity and release-readiness evidence.

- [Operate and recover Secrets Broker](broker-operator-tasks.md) centralizes bounded setup, recovery, source and adapter tasks with exact source provenance.
