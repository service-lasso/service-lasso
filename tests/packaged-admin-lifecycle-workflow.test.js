import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { parseDocument } from "yaml";
import { ADMIN_HARNESS_REVISION, ADMIN_RELEASE, BROKER_RELEASE } from "../scripts/published-package-qualification-lib.mjs";

const workflowUrl = new URL(
  "../.github/workflows/packaged-admin-lifecycle.yml",
  import.meta.url,
);
const candidateExpression = "${{ github.event_name == 'pull_request' && github.event.pull_request.head.sha || github.sha }}";
const eventExpression = "${{ github.sha }}";

function assertCandidateProjection(source) {
  const document = parseDocument(source, { uniqueKeys: true });
  assert.equal(document.errors.length, 0, document.errors.map(String).join("\n"));
  const workflow = document.toJS();
  assert.deepEqual(workflow.env, {
    QUALIFICATION_CANDIDATE_SHA: candidateExpression,
    QUALIFICATION_EVENT_SHA: eventExpression,
  });
  const lifecycleCheckout = workflow.jobs["packaged-admin-lifecycle"].steps.find((step) => step.name === "Check out candidate Core");
  const aggregateCheckout = workflow.jobs["require-packaged-admin-lifecycle"].steps.find((step) => step.name === "Check out exact aggregate verifier");
  assert.equal(lifecycleCheckout.with.ref, "${{ env.QUALIFICATION_CANDIDATE_SHA }}");
  assert.equal(aggregateCheckout.with.ref, "${{ env.QUALIFICATION_CANDIDATE_SHA }}");
  const custody = workflow.jobs["require-packaged-admin-lifecycle"].steps.find((step) => step.name === "Validate current-run receipt custody");
  assert.deepEqual(custody.env, {
    PACKAGED_ARTIFACTS_ROOT: "${{ runner.temp }}/packaged-admin-lifecycle-artifacts",
    QUALIFICATION_CANDIDATE_SHA: "${{ env.QUALIFICATION_CANDIDATE_SHA }}",
    QUALIFICATION_EVENT_SHA: "${{ env.QUALIFICATION_EVENT_SHA }}",
  });
}

test("AC-4BY.2 packaged Admin workflow binds exact checksum releases to three-OS browser acceptance", async () => {
  const workflow = await readFile(workflowUrl, "utf8");
  const document = parseDocument(workflow, { uniqueKeys: true });
  assert.equal(document.errors.length, 0, document.errors.map(String).join("\n"));
  const parsed = document.toJS();
  assertCandidateProjection(workflow);
  const expectedPaths = [
    ".github/workflows/packaged-admin-lifecycle.yml",
    "services/@serviceadmin/service.json",
    "services/@secretsbroker/service.json",
    "src/runtime/**",
    "src/server/**",
    "scripts/consume-admin-trusted-unlock-receipt.mjs",
    "scripts/admin-receipt-provider-observer.mjs",
    "scripts/admin-receipt-provider-bootstrap.mjs",
    "scripts/record-packaged-admin-first-custody.mjs",
    "scripts/project-packaged-admin-first-custody.mjs",
    "scripts/private-first-custody-v3-lib.mjs",
    "scripts/native-tool-journal-v4-lib.mjs",
    "scripts/exact-native-file-identity-lib.mjs",
    "scripts/first-custody-git-replay-lib.mjs",
    "scripts/public-first-custody-projection-lib.mjs",
    "scripts/resolve-pnpm-action-entrypoint.mjs",
    "scripts/establish-admin-trusted-unlock-receipt-caller.mjs",
    "scripts/record-admin-trusted-unlock-prebrowser-failure.mjs",
    "scripts/retain-packaged-admin-lifecycle-receipt.mjs",
    "scripts/verify-packaged-admin-lifecycle-artifacts.mjs",
    "scripts/published-package-qualification-lib.mjs",
    "tests/fixtures/real-admin-browser-runner.mjs",
    "tests/consume-admin-trusted-unlock-receipt.test.js",
    "tests/admin-receipt-provider-observer.test.js",
    "tests/resolve-pnpm-action-entrypoint.test.js",
    "tests/packaged-admin-lifecycle-receipt-custody.test.js",
    "tests/packaged-admin-lifecycle-first-custody-execution.test.js",
    "tests/private-first-custody-v3.test.js",
    "tests/public-first-custody-projection.test.js",
    "tests/packaged-admin-lifecycle-workflow.test.js",
    "tests/prebrowser-failure-execution.test.js",
    "package.json",
    "package-lock.json",
  ];

  assert.match(workflow, /^name: Packaged Admin Lifecycle Acceptance$/m);
  assert.deepEqual(Object.keys(parsed.on).sort(), ["pull_request", "push", "workflow_dispatch"]);
  for (const trigger of ["pull_request", "push"]) {
    assert.deepEqual(parsed.on[trigger].branches, ["develop"]);
    assert.deepEqual(parsed.on[trigger].paths, expectedPaths);
  }
  assert.match(
    workflow,
    /os: ubuntu-latest[\s\S]*?os: windows-latest[\s\S]*?os: macos-latest/,
  );
  assert.match(workflow, /record-packaged-admin-first-custody\.mjs[\s\S]*?Set up Node/);

  assert.match(workflow, /repository: service-lasso\/lasso-serviceadmin/);
  assert.match(
    workflow,
    /ADMIN_REVISION: "5af14528960f8709882a63cbe1b549aa9b82c0f2"/,
  );
  assert.match(
    workflow,
    /ADMIN_HARNESS_REVISION: "f05a704c36b70e61ac98ea84e128398d3114b5a9"/,
  );
  assert.match(workflow, /ref: \$\{\{ env\.ADMIN_HARNESS_REVISION \}\}/);
  assert.match(workflow, /timeout-minutes: 60/);
  assert.equal(
    parsed.jobs["packaged-admin-lifecycle"].env.ADMIN_PLATFORM,
    "${{ matrix.admin_platform }}",
  );
  for (const marker of [
    "SERVICE_LASSO_INSTANCE_REGISTRY_PATH",
    "SERVICE_LASSO_HOST_PORT_REGISTRY_PATH",
    "QUALIFICATION_EVIDENCE_ROOT",
    "QUALIFICATION_INITIAL_RECEIPT_PATH",
  ]) assert.doesNotMatch(workflow.slice(workflow.indexOf("    env:"), workflow.indexOf("\n    steps:")), new RegExp(`${marker}:`));
  assert.match(
    workflow,
    /Establish unique qualification custody before dependencies[\s\S]*?qualification_root="\$RUNNER_TEMP\/packaged-admin-lifecycle-\$GITHUB_RUN_ID-\$GITHUB_JOB-\$GITHUB_RUN_ATTEMPT-\$ADMIN_PLATFORM"[\s\S]*?QUALIFICATION_WORKSPACE_ROOT=\$QUALIFICATION_WORKSPACE_ROOT[\s\S]*?SERVICE_LASSO_INSTANCE_REGISTRY_PATH=\$SERVICE_LASSO_INSTANCE_REGISTRY_PATH[\s\S]*?SERVICE_LASSO_HOST_PORT_REGISTRY_PATH=\$SERVICE_LASSO_HOST_PORT_REGISTRY_PATH[\s\S]*?record-packaged-admin-first-custody\.mjs[\s\S]*?test -s "\$QUALIFICATION_INITIAL_RECEIPT_PATH"/,
  );
  assert.match(
    workflow,
    /SERVICE_LASSO_TEST_CORE_INITIAL_PROJECTION=\$QUALIFICATION_INITIAL_PROJECTION_PATH[\s\S]*?pnpm test:secrets:real-first-run-browser/,
  );
  assert.match(
    workflow,
    /name: Initialize exact Admin qualification custody[\s\S]*?SERVICE_LASSO_QUALIFICATION_CORE_HEAD=\$core_head[\s\S]*?pnpm test:secrets:real-first-run-browser/,
  );
  assert.match(
    workflow,
    /initializeQualificationCustody[\s\S]*?prepare_admin_mode first-run[\s\S]*?prepare_admin_mode real-browser[\s\S]*?prepare_admin_mode stopped-lifecycle/,
  );
  assert.match(
    workflow,
    /SERVICE_LASSO_TEST_EVIDENCE_ROOT="\$SERVICE_LASSO_QUALIFICATION_EXTERNAL_ROOT\/evidence"[\s\S]*?mkdir -p "\$SERVICE_LASSO_TEST_EVIDENCE_ROOT" "\$SERVICE_LASSO_TEST_SUPPORT_ROOT"[\s\S]*?pnpm test:secrets:real-first-run-browser/,
  );
  const custody=parsed.jobs["packaged-admin-lifecycle"].steps.find(step=>step.name==="Establish unique qualification custody before dependencies");assert.match(custody.run,/test -s "\$QUALIFICATION_INITIAL_PROJECTION_PATH"[\s\S]*?mkdir -p "\$SERVICE_LASSO_TEST_SERVICES_ROOT" "\$SERVICE_LASSO_TEST_EVIDENCE_ROOT" "\$SERVICE_LASSO_TEST_SUPPORT_ROOT"/u);assert.equal(parsed.jobs["packaged-admin-lifecycle"].env.QUALIFICATION_PLATFORM,"${{ matrix.admin_platform }}");
  assert.doesNotMatch(workflow, /(?:timeout|deadline)[^\n]*?(?:real-browser|consume-admin-trusted-unlock-receipt)/iu);
  assert.match(
    workflow,
    /prepare_admin_mode real-browser[\s\S]*?SERVICE_LASSO_ADMIN_RECEIPT_TIMEOUT_MS=1200000[\s\S]*?consume-admin-trusted-unlock-receipt\.mjs/,
  );
  assert.match(
    workflow,
    /test "\$admin_revision" = "\$ADMIN_HARNESS_REVISION"/,
  );
  assert.match(workflow, /ADMIN_RELEASE_TAG: "2026\.12\.10-5af1452"/);
  assert.match(workflow, /BROKER_RELEASE_TAG: "2026\.10\.15-3590178"/);
  assert.match(
    workflow,
    /BROKER_REVISION: "35901785afe832eb21ba071cc2c4882c7fbbb13b"/,
  );
  assert.equal(ADMIN_RELEASE.id, "476153323");
  assert.equal(ADMIN_RELEASE.revision, "5af14528960f8709882a63cbe1b549aa9b82c0f2");
  assert.equal(ADMIN_HARNESS_REVISION, "f05a704c36b70e61ac98ea84e128398d3114b5a9");
  assert.equal(BROKER_RELEASE.revision, "35901785afe832eb21ba071cc2c4882c7fbbb13b");

  for (const digest of [
    "d7cc882d7f051921b1c56dfe73c102044d062f97224d6446fb0d29ceb98f7999",
    "5f26655d31966a78e15cbad87d08a4964cdeb8c1c11e5cf433fc189bc0c82227",
    "84afd3f69aff3ba4de9f502686e6ce21cd0da54c81c9b01d8d264bd4b8551f81",
    "0be11e53feb902871c407bd4bed7f557ec5aa11b52e769e703f9f7555350c852",
    "5827a621bca6173d2d578e1acf9a4f074fc836bc5c89e73a15aedbf259124614",
    "bfb5cf5a3f80964dbc947f84d6129c3b1d6caa39effe9af49c0090ba2c509a23",
  ]) {
    assert.match(workflow, new RegExp(digest));
  }

  assert.equal(
    (workflow.match(/& node dist\/cli\.js install \$serviceId/g) ?? []).length,
    1,
  );
  assert.match(
    workflow,
    /Invoke-CoreInstall '@serviceadmin' \$servicesRoot \$workspaceRoot/,
  );
  assert.match(
    workflow,
    /Invoke-CoreInstall '@secretsbroker' \$servicesRoot \$workspaceRoot/,
  );
  assert.match(workflow, /checksum\.source -ne 'release-asset'/);
  assert.match(
    workflow,
    /checksum\.expected\.ToLowerInvariant\(\) -ne \$expectedSha/,
  );
  assert.match(
    workflow,
    /checksum\.actual\.ToLowerInvariant\(\) -ne \$expectedSha/,
  );
  assert.match(workflow, /SERVICE_LASSO_TEST_ADMIN_ROOT/);
  assert.match(workflow, /consume-admin-trusted-unlock-receipt\.mjs/);
  assert.match(
    workflow,
    /consume-admin-trusted-unlock-receipt\.mjs[\s\S]*?--receipt[\s\S]*?-- "\$ADMIN_PNPM_NODE" "scripts\/verify-real-broker-browser\.mjs"/,
  );
  assert.match(workflow, /id: pnpm-action-pinned-entrypoint[\s\S]*?dest: \$\{\{ runner\.temp \}\}\/pnpm-action-pinned-entrypoint/);
  assert.match(workflow, /PNPM_ACTION_BIN_DEST: \$\{\{ steps\.pnpm-action-pinned-entrypoint\.outputs\.bin_dest \}\}/);
  assert.match(workflow, /ADMIN_PLATFORM: \$\{\{ matrix\.admin_platform \}\}/);
  assert.doesNotMatch(workflow, /PNPM_HOME\/pnpm\.cjs|node_modules\/pnpm\/bin\/pnpm\.cjs/);
  assert.match(workflow, /node "\$GITHUB_WORKSPACE\/scripts\/establish-admin-trusted-unlock-receipt-caller\.mjs"/);
  assert.match(workflow, /SERVICE_LASSO_REQUIRE_TEST_BROKER_BINARY: "1"/);
  assert.match(workflow, /& chmod \+x \$brokerBinary\.FullName/);
  assert.doesNotMatch(workflow, /& chmod \+x --/);

  for (const command of [
    "pnpm test:secrets:real-first-run-browser",
    "pnpm test:secrets:real-stopped-lifecycle-browser",
    "pnpm test:secrets:real-lockout-browser",
  ]) {
    assert.equal(
      (workflow.match(new RegExp(command.replaceAll(":", "\\:"), "g")) ?? [])
        .length,
      1,
    );
  }
  assert.doesNotMatch(workflow, /-- pnpm test:secrets:real-browser/);
  assert.match(
    workflow,
    /if \[ "\$RUNNER_OS" = "Windows" \]; then[\s\S]*?real-lockout-browser/,
  );

  assert.match(workflow, /retainedContent = 'metadata_only'/);
  assert.match(workflow, /adminHarness = \[ordered\]@\{/);
  assert.match(workflow, /revision = \$env:ADMIN_HARNESS_REVISION/);
  assert.match(
    workflow,
    /uses: actions\/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9[\s\S]*?if-no-files-found: error[\s\S]*?retention-days: 90/,
  );
  assert.match(workflow, /mutationRetry = \$false/);
  assert.match(workflow, /comprehensive_lifecycle/);
  assert.doesNotMatch(
    workflow,
    /continue-on-error:\s*true|--force|Start-Sleep|screenshots|videos/i,
  );
  assert.match(
    workflow,
    /test '\$\{\{ needs\.packaged-admin-lifecycle\.result \}\}' = 'success'/,
  );
});

test("AC-4BY.2 producer retains each finite pre-browser failure with the matrix platform before record, upload, and aggregate", async () => {
  const workflow = await readFile(workflowUrl, "utf8");
  assert.match(workflow, /node "\$GITHUB_WORKSPACE\/scripts\/establish-admin-trusted-unlock-receipt-caller\.mjs"/);
  assert.match(workflow, /ADMIN_PLATFORM: \$\{\{ matrix\.admin_platform \}\}[\s\S]*?establish-admin-trusted-unlock-receipt-caller\.mjs/);
  assert.match(workflow, /if: always\(\)[\s\S]*?admin-trusted-unlock-prebrowser-failure\.json[\s\S]*?if-no-files-found: error/);
  assert.match(workflow, /require-packaged-admin-lifecycle:[\s\S]*?if: always\(\)[\s\S]*?test '\$\{\{ needs\.packaged-admin-lifecycle\.result \}\}' = 'success'/);
});

test("AC-4BY.2 rejects YAML scalar continuations that silently remove receipt-custody triggers", async () => {
  const workflow = await readFile(workflowUrl, "utf8");
  const malformed = workflow.replace(
    "\n      - scripts/retain-packaged-admin-lifecycle-receipt.mjs",
    "\n       - scripts/retain-packaged-admin-lifecycle-receipt.mjs",
  );
  const document = parseDocument(malformed, { uniqueKeys: true });
  assert.equal(document.errors.length, 0, document.errors.map(String).join("\n"));
  const paths = document.toJS().on.pull_request.paths;
  assert.ok(!paths.includes("scripts/retain-packaged-admin-lifecycle-receipt.mjs"));
});

test("AC-4BY.2 rejects parsed PR-head and synthetic-merge identity regressions", async () => {
  const workflow = await readFile(workflowUrl, "utf8");
  for (const [label, invalid] of [
    ["candidate projection", workflow.replace("QUALIFICATION_CANDIDATE_SHA: ${{ github.event_name == 'pull_request' && github.event.pull_request.head.sha || github.sha }}", "QUALIFICATION_CANDIDATE_SHA: ${{ github.sha }}")],
    ["candidate checkout", workflow.replace("ref: ${{ env.QUALIFICATION_CANDIDATE_SHA }}", "ref: ${{ github.sha }}")],
    ["aggregate event projection", workflow.split("\n").map((line) => line.trim() === "QUALIFICATION_EVENT_SHA: ${{ env.QUALIFICATION_EVENT_SHA }}" ? line.replace("QUALIFICATION_EVENT_SHA", "QUALIFICATION_CANDIDATE_SHA") : line).join("\n")],
  ]) assert.throws(() => assertCandidateProjection(invalid), label);
});
