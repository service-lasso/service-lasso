# #2465 · Actual reference and current native owner contract

Reference source: 2930fb00acb077ff5c255086acfbc05e5acf8d53 (only this issue's
spec differs from develop ee34693d). Built dist/cli.js SHA256
9962e99a0dd0976e49a59978179515aadf5c7ddc751195e926ec9608809c4bda,
Node 22, `npm ci --ignore-scripts` and `npm run build`, umask 022.

Generated isolated artifactless service declares one install file, a separate
config file and an unavailable executable. Actual canonical install cold/warm
JSON and text all exit 0. Only the install file is materialized; configured and
running remain false. Artifactless install cannot be replaced by archive-only
receipt success. No baseline catalog or external producer was used.

Native source-built installed archive: 645e20cca640ee075fbcd871b3bfdfe695826705,
version 0.1.0-dev.645e20c, archive SHA256
344c1d189956e0bd676e1d520976df02441d74eecf081eb567b9b5c79893c8a6.
Closed six-member archive was verified before private home-rooted staging. Actual
canonical launcher runs with PATH empty. Authenticated existing owner install
returns 409 lifecycle_rejected for the same artifactless declaration, producing
neither install nor config file. Confirmed normal canonical stop exits 0. This
is a demonstrated compatibility gap, not an accepted native install result.

| Reference result | Current native owner | Required owner contract |
| --- | --- | --- |
| action/serviceId/ok/message | small receipt or denial | actual committed action/outcome |
| installed/configured/running | native booleans | explicit install, without config/start |
| installArtifacts.files/updatedAt/artifact | digest/reused/size only | committed materialization and admitted artifact metadata |
| configArtifacts/setup/runtime | separate legacy lifecycle state | authoritative existing native state; do not invent values |
| lastAction/actionHistory | existing native audit/history differs | reviewed bounded projection from actual committed evidence |
| servicesRoot/workspaceRoot | owner has resolved roots | exact authenticated physical lane/resolved request roots |
| statePaths | 14 legacy catalog .state paths | no invented compatibility files or nonexistent paths |

Legacy statePaths names are stateRoot, service, meta, install, updates, recovery,
health, setup, config, runtime, backups, artifacts, updateCandidates and extracted.
They refer to actual catalog/service/.state locations. Native lifecycle authority
is the leased workspace snapshot/journal. Their equivalence is unresolved; an
adapter must not project fictitious legacy files to conceal that difference.

Durable generated receipts and original stdout/stderr live under
`/home/maxbarrass/projects/service-lasso/_verification/core2465/`:
artifactless-reference.json, cold/warm/text.stdout and artifactless-native-gap.json.
The private fixture roots named in those receipts are retained by cli110 until
issue closure. No production catalog/default, publication or migration occurred.
