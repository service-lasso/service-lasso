import { OperatorV2HealthObserver } from "./operator-v2-health.js";
import { resourceSamples } from "../runtime/operator/resources.js";
import { detachServiceForRemoval, inspectServiceRemoval, SERVICE_REMOVAL_ACTION, serviceRemovalEffects } from "../runtime/operator/service-removal.js";
import { handleOperatorV2CatalogInstall, listOperatorV2Catalog } from "./operator-v2-catalog.js";
import { handleOperatorV2Register, projectOperatorV2RegistrationOperation } from "./operator-v2-register.js";
import { buildConfigBackupsProjection, buildConfigDiffProjection, handleOperatorV2ConfigRestore, projectConfigDrift } from "./operator-v2-config-history.js";
import { loadOperatorV2SecretsBrokerRows } from "./operator-v2-secrets-broker.js";
import { listOperatorV2Instances } from "./operator-v2-instances.js";
import { certificateInventory } from "./operator-v2-certificates.js";
import { projectOperatorTelemetry } from "./operator-v2-telemetry.js";
import { OperatorTerminalLeases, dispatchOperatorTerminalRoute } from "./operator-v2-terminal.js";
import { projectAdminSecurity, projectAdminMcp, projectAdminNetwork, projectAdminInstalled, projectAdminRoutes } from "./operator-v2-admin-projections.js";
import { bindOperatorV2FleetFacade, buildOperatorV2FleetOperation, isOperatorV2RuntimeAction, operatorV2DefaultRuntimeActions, operatorV2FleetBody, operatorV2FleetCapability, operatorV2FleetPreview, operatorV2FleetRevision, operatorV2GuardedAvailability, operatorV2RuntimeActionPermission, operatorV2RuntimeActions, operatorV2MutationRequestFingerprint, projectOperatorV2Recovery } from "./operator-v2-fleet.js";
import { projectGraph, projectVariables, projectEndpoints, projectHealth, projectInbox, projectQueue, projectAudit, readProjectionHistory, projectionPage, projectionFilter, projectionAvailable, validateProjectionQuery, projectionSource } from "./operator-v2-projections.js";
import type { OperatorV2Availability } from "./operator-v2.js";
import { buildOperatorV2ConfigForm, buildOperatorV2SetupForm, buildOperatorV2ActionForm, buildOperatorV2UpdateForm, buildOperatorV2RemovalForm, observeOperatorUpdateStatus, readOperatorV2UpdateState } from "./operator-v2-forms.js";
import { CONFIG_PATCH_ACTION, handleOperatorV2ConfigPatchExecute, handleOperatorV2ConfigPatchPreview } from "./operator-v2-config-patch.js";
import { handleOperatorV2InboxPatch, handleOperatorV2QueueMutation, INBOX_REVIEW_CAPABILITIES } from "./operator-v2-reviews.js";
import { handleOperatorV2QueuePlanExecute, handleOperatorV2QueuePlanPreview, QUEUE_PLAN_ACTION, resolveQueuePlanRow } from "./operator-v2-queue-plan.js";
import { readOperatorV2Logs } from "../runtime/operator/v2-logs.js";
import { startLocalTuiSessionServer, verifyLocalTuiSession } from "../runtime/auth/local-tui-session.js";
import { validateServiceId } from "../runtime/discovery/validateManifest.js";
import { HttpCheckSampleRecorder } from "../runtime/health/samples.js";
import { observeFixtureStartupPath, observeFixtureStartupDiscovery, withFixtureStartupPathForTests, type FixtureStartupPathHook } from "../runtime/startup/fixture-path-observation.js";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { once } from "node:events";
import { AsyncLocalStorage } from "node:async_hooks";
import { createHash, createHmac, randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import { cp, lstat, readFile, realpath } from "node:fs/promises";
import { performance } from "node:perf_hooks";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createHealthResponse } from "./routes/health.js";
import { createServicesResponse } from "./routes/services.js";
import { createDependenciesResponse, createDependencyReverseLookupResponse } from "./routes/dependencies.js";
import { createRuntimeCapabilitiesResponse, createRuntimeSummaryResponse } from "./routes/runtime.js";
import { createServiceHealthHistoryResponse, createServiceHealthResponse } from "./routes/service-health.js";
import { createServiceLogsResponse } from "./routes/logs.js";
import { createServiceLogChunkResponse, createServiceLogInfoResponse, createServiceLogSearchResponse } from "./routes/log-reader.js";
import { createServiceMetricsResponse } from "./routes/metrics.js";
import {
  createRuntimeTelemetryPreviewResponse,
  createServiceTelemetryPreviewResponse,
} from "./routes/telemetry.js";
import { createRuntimeLogShippingPreviewResponse } from "./routes/log-shipping.js";
import { createServiceVariablesResponse } from "./routes/variables.js";
import { createServiceNetworkResponse } from "./routes/network.js";
import { createGlobalEnvResponse } from "./routes/globalenv.js";
import { createServiceMetaResponse, createServicesMetaResponse } from "./routes/service-meta.js";
import { createManagedWorkflowRegistryResponse } from "./routes/workflows.js";
import { createServiceWorkspaceRegistryResponse } from "./routes/files.js";
import {
  createDashboardServiceDetailResponse,
  createDashboardServicesResponse,
  createDashboardSummaryResponse,
} from "./routes/dashboard.js";
import { createOperatorNotificationsResponse } from "./routes/operator-notifications.js";
import {
  buildOperatorV2Detail,
  buildOperatorV2Discovery,
  operatorV2ReviewMutationAllowed,
  operatorV2QueuePlanAllowed,
  buildOperatorV2LifecycleAvailabilityFromActions,
  buildOperatorV2LifecycleAvailabilityReady,
  buildOperatorV2Operation,
  buildOperatorV2Preview,
  operatorV2Effects,
  buildOperatorV2ServicesPage,
  operatorV2ActionFromPhrase,
  operatorV2ActionToGuarded,
  operatorV2Envelope,
  operatorV2NonConfirmingActionIds,
} from "./operator-v2.js";
import type { DiscoveredService } from "../contracts/service.js";
import { discoverServices } from "../runtime/discovery/discoverServices.js";
import { DependencyGraph, createServiceRegistry } from "../runtime/manager/DependencyGraph.js";
import {
  buildServiceStopExecutableMutationBinding,
  configService,
  installService,
  restartService,
  startService,
  stopService,
  type ServiceStopExecutableMutationBinding,
} from "../runtime/lifecycle/actions.js";
import { prepareAndStartService, type PreparedStartSkipReason } from "../runtime/lifecycle/prepareStart.js";
import { buildInstallArtifactCandidateBinding } from "../runtime/setup/acquire.js";
import { artifactCommandArchitectureMismatch } from "../runtime/setup/executable-architecture.js";
import {
  buildServiceMutationDefinitionBinding,
  buildServiceMutationDefinitionRevision,
  buildServiceExecutableMutationBinding,
  buildServiceExecutableMutationRevision,
  type ExecutableInputFileDigest,
  type ServiceExecutableMutationBinding,
} from "../runtime/setup/definition-revision.js";
import { getLifecycleState, setLifecycleState } from "../runtime/lifecycle/store.js";
import { evaluateServiceHealth } from "../runtime/health/evaluateHealth.js";
import type { ServiceHealthResult } from "../runtime/health/types.js";
import { readServiceHealthHistory, recordServiceHealthTransitionResult } from "../runtime/health/history.js";
import { getServiceStatePaths } from "../runtime/state/paths.js";
import { buildPersistedServiceMeta, writeServiceMeta, readServiceMetaRevision, compareAndSwapServiceMeta } from "../runtime/state/meta.js";
import { writeServiceState } from "../runtime/state/writeState.js";
import { readRuntimeStartupSettings, writeRuntimeStartupSettings } from "../runtime/startup/settings.js";
import {
  buildServiceLogInfo,
  buildServiceLogs,
  getServiceRuntimeLogPaths,
  readServiceLogChunk,
  searchServiceLogs,
  type ServiceLogReadType,
} from "../runtime/operator/logs.js";
import { buildServiceStdinCapability, MAX_STDIN_INPUT_LENGTH } from "../runtime/operator/stdin.js";
import { buildDashboardService, buildDashboardSummary } from "../runtime/operator/dashboard.js";
import {
  buildAppServiceImportDryRunPlan,
  buildRuntimeOrchestrationDryRunPlan,
  buildUpdateInstallDryRunPlan,
} from "../runtime/operator/dry-run-plan.js";
import { buildBaselineDependencyDiagnostics } from "../runtime/operator/dependencyDiagnostics.js";
import { buildOperatorNotifications } from "../runtime/operator/notifications.js";
import { buildServiceMetrics } from "../runtime/operator/metrics.js";
import { resolveServiceEndpoints } from "../runtime/operator/endpoints.js";
import {
  buildApiRequestTelemetryPreview,
  createApiRequestTelemetryIdentity,
  buildRuntimeTelemetryPreview,
  buildServiceTelemetryPreview,
  classifyTelemetryRoute,
  normalizeExternalServiceTelemetrySignals,
  sendRuntimeTelemetryExport,
  sendRuntimeTelemetryMockExport,
  TELEMETRY_CORRELATION_ID_HEADER,
  TELEMETRY_TRACE_ID_HEADER,
  TELEMETRY_TRACEPARENT_HEADER,
  type ApiRequestTelemetryPreview,
  type RuntimeTelemetryPreview,
  type ServiceTelemetryPreview,
  type TelemetryContinuousExportRuntimeState,
} from "../runtime/operator/telemetry.js";
import {
  createRuntimeTelemetryExportScheduler,
  type RuntimeTelemetryExportScheduler,
} from "../runtime/operator/telemetry-scheduler.js";
import { buildRuntimeLogShippingPreview, sendRuntimeLogShippingMockExport } from "../runtime/operator/log-shipping.js";
import { buildServiceVariables, collectRuntimeGlobalEnv } from "../runtime/operator/variables.js";
import { operatorV2UpdateCandidateId } from "./operator-v2-forms.js";
import { isLoopbackAddress, resolveRuntimeRequestAuth, type RuntimeAuthPolicyStatus } from "../runtime/auth/request-policy.js";
import {
  clearLocalAuthMaterialCache,
  ensureLocalOperatorAuth,
  loadLocalAuthMaterial,
} from "../runtime/auth/local-operator-onboard.js";
import {
  acknowledgeLocalOperatorFirstRun,
  readFirstRunEnvelope,
  readLocalOperatorAuthState,
} from "../runtime/auth/local-auth-store.js";
import {
  FIRST_RUN_VAULT_FIELD_NAMES,
  LOCAL_ADMIN_TOKEN_HEADER,
  LOCAL_OPERATOR_SECRET_KV_PATH,
} from "../runtime/auth/local-auth-constants.js";
import { parseLocalAuthValidateInput, validateLocalAuth } from "../runtime/auth/local-auth-validate.js";
import {
  bootstrapLocalVault,
  isSetupBootstrapAllowed,
  readRuntimeSetupStatus,
  shouldBlockNormalAutostart,
  toPublicRuntimeSetupStatus,
} from "../runtime/setup/first-run.js";
import {
  loadSecretsBrokerRuntimeContext,
  provisionFirstRunGeneratedSecrets,
  SecretsBrokerBootstrapError,
  type SecretsBrokerRuntimeContext,
} from "../runtime/broker/runtime.js";
import { buildBrokerDecommissionDependencyEvidence } from "../runtime/broker/decommission.js";
import {
  SecretsBrokerManagementError,
} from "../runtime/broker/client.js";
import { buildServiceNetwork } from "../runtime/operator/network.js";
import { buildEffectiveRouteMetadata } from "../runtime/operator/endpoints.js";
import { appendAuditEvent, readAuditEvents, type AppendAuditEventInput } from "../runtime/audit/store.js";
import { executeOperatorCommandFacade } from "../runtime/operator/command-facade.js";
import {
  confirmOperatorCommandConfirmation,
  executeOperatorCommandConfirmation,
  issueOperatorCommandConfirmation,
} from "../runtime/operator/command-confirmations.js";
import { buildRestartSafetyPreflightReport } from "../runtime/operator/restart-safety-preflight.js";
import { buildServiceCompatibilityReport } from "../runtime/operator/catalog-compatibility.js";
import {
  parseRemoteServiceRegistrationRequest,
  readRemoteServiceRegistrationOperation,
  registerReleasedService,
  createStagedReleaseAssetImporter,
  claimStagedRegistrationOperation,
  completeStagedRegistrationOperation,
  parseReleaseRegistrationLoopbackOrigin,
  type ReleaseRegistrationSource,
} from "../runtime/operator/remote-service-registration.js";
import { StagedServiceTransfer, TransferError, type DirectChildImporter, type StageResolver } from "../runtime/release/staged-service-transfer.js";
import { readWorkspaceAuthority } from "../runtime/workspace/authority.js";
import { ServiceProducerReleaseResolver } from "../runtime/release/service-producer-release-resolver.js";
import { buildServiceConfigDriftReport } from "../runtime/operator/config-drift.js";
import { buildServiceConfigApplyPreflightReport } from "../runtime/operator/config-apply-preflight.js";
import {
  listServiceConfigRevisions,
  readServiceConfigDocument,
  saveServiceConfigDocument,
} from "../runtime/operator/service-config-editor.js";
import {
  buildSecretProviderAuthRequiredSummary,
  buildSecretReferenceAudit,
  buildSecretRotationReadinessReport,
  buildServiceSecretProviderAuthRequiredSummary,
  buildServiceSecretReferenceAudit,
  buildServiceSecretRotationReadinessReport,
} from "../runtime/operator/secret-audit.js";
import { buildSecretRotationImpactPlan } from "../runtime/operator/secret-rotation-plan.js";
import {
  executeSecretRotation,
  readSecretRotationExecutionState,
} from "../runtime/operator/secret-rotation-execution.js";
import {
  getServiceLassoMcpCapabilities,
  handleServiceLassoMcpStreamableHttpRequest,
  startServiceLassoMcpStdioAdapter,
  type RunningServiceLassoMcpStdioAdapter,
  type ServiceLassoMcpStdioOptions,
} from "../runtime/operator/mcp.js";
import type {
  McpGuardedActionFacade,
  McpGuardedActionFacadeResult,
  McpGuardedActionExecutionOptions,
  McpGuardedActionName,
  McpGuardedActionParameters,
  McpGuardedActionPlan,
} from "../runtime/operator/mcp-guarded-actions.js";
import {
  readGuardedConfirmationParameters,
  readGuardedConfirmationPlan,
  guardedActionPolicy,
  guardedActionExecutionId,
  currentMcpGuardedActionPlanId,
  assertMcpGuardedActionAuthorization,
  invokeMcpGuardedAction,
  McpGuardedActionError,
  preflightMcpGuardedActionExecution,
  readMcpGuardedActionExecution,
  type McpGuardedActionInput,
} from "../runtime/operator/mcp-guarded-actions.js";
import {
  readPassiveMcpOperations,
  McpOperationError,
  McpOperationService,
  isSafelyCancellableMcpAction,
  type McpOperationOutcome,
  type McpOperationPublicRecord,
} from "../runtime/operator/mcp-operations.js";
import {
  initializeReconciliationContextIdentity,
  ReconciliationContextIdentityError,
} from "../runtime/operator/reconciliation-context-identity.js";
import {
  MCP_MAX_REQUEST_BODY_BYTES,
  MCP_PROTECTED_RESOURCE_METADATA_PATH,
  McpHttpPolicyError,
  assertMcpHostAllowed,
  assertMcpOriginAllowed,
  assertMcpJsonContentType,
  assertMcpOperatingModeAllowsRequest,
  assertMcpRateLimit,
  assertMcpScopes,
  assertMcpTransportEnabled,
  authenticateMcpHttpRequest,
  authorizeMcpHttpRequest,
  createMcpRateLimiter,
  createMcpProtectedResourceMetadata,
  mcpPolicyErrorBody,
  requiredMcpScopesForRequest,
  resolveMcpOAuthConfiguration,
  resolveMcpOperatingMode,
  resolveMcpStdioAuthorization,
  type McpHttpAuthorization,
  type McpHttpIdentityOptions,
  type McpRateLimiter,
} from "../runtime/operator/mcp-auth.js";
import {
  mutateOperatorActionItem,
  readOperatorActionAcknowledgementHistory,
  readOperatorActionQueue,
  upsertOperatorActionItem,
  type OperatorActionInput,
  type OperatorActionItem,
  type OperatorActionMutationInput,
  type OperatorActionQueueState,
} from "../runtime/operator/action-queue.js";
import {
  bulkMutateOperatorInboxItems,
  countOperatorInboxItems,
  emitOperatorInboxDiagnosticsEvent,
  emitOperatorInboxSystemEvent,
  emitOperatorInboxUpdateEvent,
  emitOperatorInboxWorkflowEvent,
  listOperatorInboxItems,
  mutateOperatorInboxItem,
  readOperatorInbox,
  toServiceAdminInboxView,
  upsertOperatorInboxItem,
  type OperatorInboxActionAvailability,
  type OperatorInboxActionKind,
  type OperatorInboxFilter,
  type OperatorInboxInput,
  type OperatorInboxQuery,
  type OperatorInboxSeverity,
  type OperatorInboxSource,
  type OperatorInboxState,
  type OperatorInboxType,
  type OperatorInboxVisibility,
} from "../runtime/operator/inbox.js";
import {
  emitInboxBrokerAttentionFromKnownFacts,
  emitInboxForHealthTransition,
  emitInboxForLifecycleAction,
  emitInboxLifecycleFailure,
  emitInboxRuntimeSetup,
  emitInboxRuntimeSetupCompleted,
  emitInboxUpdateFailure,
  emitInboxUpdateInstallOutcome,
  knownBrokerFactsFromRuntime,
} from "../runtime/operator/inbox-emit.js";
import { buildDiagnosticsBundle } from "../runtime/diagnostics/bundle.js";
import { ProviderNotReadyError, resolveProviderExecution } from "../runtime/providers/resolveProvider.js";
import { buildRuntimeDoctorStatus } from "../runtime/doctor/status.js";
import { ensureRuntimeConfig, resolveRuntimeConfig, type RuntimeConfig } from "../runtime/config.js";
import { rehydrateDiscoveredServices } from "../runtime/state/rehydrate.js";
import {
  attachTerminalSession,
  authorizeTerminalSession,
  inspectTerminalSession,
  readTerminalOutput,
  resizeTerminalSession,
  stopAllManagedProcesses,
  TERMINAL_INPUT_LIMIT_BYTES,
  writeManagedProcessStdin,
  writeTerminalInput,
} from "../runtime/execution/supervisor.js";
import { isProviderRole } from "../runtime/roles.js";
import {
  bootstrapBaselineServices,
  DEFAULT_BASELINE_SERVICE_IDS,
  isSetupBootstrapService,
  serviceArtifactSupportsHostPlatform,
  shouldStartService,
  type BootstrapBaselineResult,
} from "../runtime/cli/bootstrap.js";
import type { LifecycleAction, LifecycleActionResult } from "../runtime/lifecycle/types.js";
import {
  claimRuntimeEndpointAllocation,
  getConfiguredPortRange,
  planAndReserveRuntimeEndpoints,
  readRuntimeEndpointAllocationPlan,
  releaseRuntimeEndpointAllocation,
  runtimeApiEndpointFromAllocation,
  servicePortsFromEndpointAllocation,
  RuntimeEndpointAllocationError,
  type RuntimeEndpointAllocationPolicy,
  type RuntimeEndpointAllocationPlan,
} from "../runtime/ports/allocation.js";
import {
  classifyRegisteredProcess,
  findProcessOwnership,
  recordProcessOwnership,
  transitionProcessOwnership,
} from "../runtime/process/registry.js";
import {
  clearRuntimeShutdown,
  notifyRuntimeStopped,
  registerRuntimeShutdown,
} from "../runtime/lifecycle/runtime-shutdown.js";
import { explainPortConflict } from "../runtime/ports/conflicts.js";
import { buildDoctorExecutableBindings, runAndRecordDoctorPreflight } from "../runtime/recovery/doctor.js";
import { readServiceRecoveryHistory } from "../runtime/recovery/history.js";
import {
  buildSetupStepExecutableMutationBinding,
  decideSetupStepSkip,
  listSetupStepIds,
  runServiceSetup,
  type SetupStepExecutableMutationBinding,
} from "../runtime/setup/steps.js";
import { listServiceActionRuns, parseServiceActionRunRequest, runServiceAction } from "../runtime/actions/runs.js";
import {
  actorHasPermission,
  enforcePermission,
  isPermissionGateError,
  permissionActorFromRuntimeAuth,
  type PermissionActor,
} from "../runtime/permissions/enforcement.js";
import {
  getDurableHttpMutationPolicy,
  getRuntimeOrchestrationActionPolicy,
} from "../runtime/permissions/durable-http.js";
import { getServiceLifecycleActionPolicy } from "../runtime/permissions/lifecycle.js";
import { buildManagedWorkflowRegistry } from "../runtime/workflows/registry.js";
import { buildServiceWorkspaceRegistry } from "../runtime/files/workspace-registry.js";
import {
  createArchiveSelectionExport,
  parseArchiveSelectionExportRequest,
  readArchiveExportArtifact,
} from "../runtime/files/archive-export.js";
import { createRuntimeServiceMonitor, type RuntimeServiceMonitor } from "../runtime/recovery/monitor.js";
import { createRuntimeUpdateScheduler, type RuntimeUpdateScheduler } from "../runtime/updates/scheduler.js";
import {
  DEFAULT_RUNTIME_INSTANCE_HEARTBEAT_INTERVAL_MS,
  beginRuntimeGeneration,
  createRuntimeGenerationId,
  createRuntimeInstanceSnapshot,
  markRuntimeInstanceStopped,
  publishRuntimeGeneration,
  recoverRuntimeGeneration,
  refreshRuntimeInstanceLease,
  registerRuntimeInstance,
  resolveRuntimeInstanceId,
} from "../runtime/instance/registry.js";
import {
  STARTUP_TRANSACTION_PHASES,
  StartupTransactionRecoveryRequiredError,
  activateStartupTransactionRecovery,
  advanceStartupTransaction,
  beginStartupTransaction,
  settleStartupTransaction,
  type StartupTransactionJournal,
  type StartupTransactionPhase,
} from "../runtime/startup/transaction.js";
import { inspectStartupRecovery, type StartupRecoveryInspection } from "../runtime/startup/recovery.js";
import { rebindCommittedServiceAdoption } from "../runtime/startup/committed-adoption.js";
import { executeEndpointCutover } from "../runtime/startup/endpoint-cutover.js";
import {
  completeCommittedStartupMaterializationCleanup,
  createStartupArtifactAcquisitionHooks,
  createStartupMaterializationHooks,
  createStartupSetupTransactionHooks,
  discardStartupMaterializationSidecar,
  reconcileStartupMaterializationLifecycleState,
  rollbackStartupArtifactAcquisitions,
  rollbackStartupMaterializations,
  type MaterializationWriteHooks,
  type StartupArtifactAcquisitionHooks,
  type StartupMaterializationKind,
} from "../runtime/startup/materialization.js";
import type { SetupTransactionHooks } from "../runtime/setup/steps.js";
import {
  exampleWorkflowPackageCatalog,
  listWorkflowPackagesSecretSafe,
  loadWorkflowCatalogFromDirectories,
  validateWorkflowCatalogEntries,
  type WorkflowCatalogEntry,
  type WorkflowPackageSourceKind,
} from "../platform/workflowCatalog.js";
import {
  activateWorkflowRepoSources,
  readWorkflowRepoSyncState,
  rollbackWorkflowRepoActivation,
  type WorkflowRepoActivationResult,
  type WorkflowRepoSyncState,
  type WorkflowRepoSource,
} from "../platform/workflowSyncController.js";
import {
  buildUpdateCandidateRevision,
  buildUpdateInstallCandidateBinding,
  checkServiceUpdatesForCli,
  downloadServiceUpdateCandidate,
  installServiceUpdateCandidate,
  listServiceUpdateStates,
} from "../runtime/updates/actions.js";
import { checkServiceUpdate } from "../runtime/updates/check.js";
import { checkPinnedOperatorRelease, installPinnedOperatorRelease, PinnedOperatorReleaseError } from "../runtime/updates/pinned-operator-release.js";
import { readServiceUpdateState } from "../runtime/updates/state.js";
import {
  getServiceCatalogPackage,
  listServiceCatalogPackageReleases,
  listServiceCatalogPackages,
} from "../runtime/catalog/service-catalog.js";
import { installServiceCatalogSelections } from "../runtime/catalog/service-install.js";
import {
  assertWorkflowRunFacadeSecretSafe,
  cancelWorkflowFacadeRun,
  exampleWorkflowRunFacadeState,
  getWorkflowFacadeDefinition,
  getWorkflowFacadeRun,
  listWorkflowFacadeDefinitions,
  retryWorkflowFacadeRun,
  startWorkflowFacadeRun,
  type WorkflowFacadeAuditEvent,
  type WorkflowFacadeErrorCode,
  type WorkflowFacadeRun,
  type WorkflowRunFacadeState,
} from "../platform/workflowRunFacade.js";
import type { PlatformEntitlement, PlatformRequestContext } from "../platform/facade.js";
import { ApiError, LifecycleStateError, toApiErrorBody } from "./errors.js";
import {
  proxySecretsBrokerRequest,
  requestLegacySecretsBrokerManagement,
  resolveSecretsBrokerAdminAliasPath,
} from "../runtime/broker/proxy.js";
import { createSecretsBrokerBackup, restoreSecretsBrokerBackup } from "../runtime/broker/backup.js";
import { SECRETSBROKER_SERVICE_ID } from "../runtime/broker/operator-config.js";
import type {
  DashboardServiceResponse,
  LifecycleActionResponse,
  OperatorCommandConfirmationAuditEvent,
  OperatorCommandConfirmationExecuteRequest,
  OperatorCommandConfirmationConfirmRequest,
  OperatorCommandConfirmationIssueRequest,
  RuntimeOrchestrationResponse,
  OperatorCommandRequest,
  AuditQuery,
  RuntimeAuthStatusResponse,
  ServiceCatalogInstallRequest,
  ServiceActionRunResponse,
  ServiceActionRunsResponse,
  ServiceDetailResponse,
  ServiceStartTraceResponse,
  ServicesMetaResponse,
  ServiceSummary,
} from "../contracts/api.js";

export interface ApiServerOptions {
  fixtureStartupPathForTests?: FixtureStartupPathHook;
  port?: number;
  portPolicy?: RuntimeEndpointAllocationPolicy;
  host?: string;
  version?: string;
  servicesRoot?: string;
  workspaceRoot?: string;
  autostart?: boolean;
  /** Suppress automatic startup for this launch without changing the saved preference. */
  noAutostart?: boolean;
  baselineBootstrap?: {
    serviceIds?: readonly string[];
  };
  monitor?: boolean;
  monitorIntervalMs?: number;
  updateScheduler?: boolean;
  updateSchedulerIntervalMs?: number;
  serviceCatalogUrl?: string;
  serviceCatalogGithubApiBaseUrl?: string;
  /**
   * Test-only: serve released-service registration metadata from an owned loopback fixture.
   * Programmatic option only (never env, CLI or config); must be http://127.0.0.1:<port>.
   */
  operatorReleaseRegistrationLoopbackOriginForTests?: string;
  workflowRunFacadeState?: WorkflowRunFacadeState;
  telemetryExportScheduler?: RuntimeTelemetryExportScheduler | null;
  apiRequestTelemetryState?: ApiRequestTelemetryState;
  endpointAllocationPlan?: RuntimeEndpointAllocationPlan;
  endpointAllocationTestHooks?: {
    beforeApiBind?: (context: {
      attempt: number;
      allocationPlan: RuntimeEndpointAllocationPlan;
      endpoint: ReturnType<typeof runtimeApiEndpointFromAllocation>;
    }) => Promise<void>;
  };
  startupTransactionTestHooks?: {
    beforeRecoveryGeneration?: (context: { journal: StartupTransactionJournal }) => Promise<void>;
    afterPhase?: (context: {
      phase: StartupTransactionPhase;
      journal: StartupTransactionJournal;
    }) => Promise<void>;
    afterBaselineAction?: (context: {
      serviceId: string;
      action: LifecycleAction;
      journal: StartupTransactionJournal;
    }) => Promise<void>;
  };
  runtimeGenerationId?: string | null;
  mcpHttpIdentity?: McpHttpIdentityOptions;
  mcpStdio?: ServiceLassoMcpStdioOptions & McpHttpIdentityOptions;
  mcpPolicyTestHooks?: {
    appendAuditEvent?: (event: McpAuthorizationAuditProjection) => Promise<void>;
    now?: () => number;
    afterDurableClaim?: (operation: McpOperationPublicRecord) => Promise<void>;
    afterCancellationAccepted?: (operation: McpOperationPublicRecord) => Promise<void>;
    beforeTerminalStage?: (operation: McpOperationPublicRecord, outcome: McpOperationOutcome) => Promise<void>;
  };
  secretRotationTestHooks?: {
    brokerRuntime: SecretsBrokerRuntimeContext;
  };
  runtimeShutdownSlot?: RuntimeShutdownSlot;
  /** Injected only by Core's release-provenance and direct-child adapters. */
  stagedServiceTransfer?: {
    resolver: StageResolver;
    importer: DirectChildImporter;
    /**
     * In-process fixture clock. HTTP callers cannot influence transfer time;
     * the production adapter always uses Date.now.
     */
    now?: () => number;
  };
  /** Owner-approved, persisted producer pins. Without it #1463 remains closed. */
  stagedServiceTransferCatalogPath?: string;
}

type McpAuthorizationAuditProjection = Omit<AppendAuditEventInput, "workspaceRoot" | "serviceRoot">;

interface RuntimeShutdownSlot {
  stopping?: boolean;
  invoke: (() => Promise<void>) | null;
}

const RUNTIME_API_OWNERSHIP_PROBE_PATH = "/.well-known/service-lasso/runtime-ownership";
const RUNTIME_API_OWNERSHIP_CHALLENGE_HEADER = "x-service-lasso-runtime-challenge";
const RUNTIME_API_OWNERSHIP_PROOF_HEADER = "x-service-lasso-runtime-proof";
const RUNTIME_API_OWNERSHIP_PROBE_TIMEOUT_MS = 2_000;
const runtimeApiOwnershipChallengeSymbol = Symbol("service-lasso.runtime-api-ownership-challenge");

interface RuntimeApiOwnershipChallenge {
  active: boolean;
  key: Buffer;
}

type RuntimeApiServer = Server & {
  [runtimeApiOwnershipChallengeSymbol]?: RuntimeApiOwnershipChallenge;
};

interface ApiRequestTelemetryState {
  requests: ApiRequestTelemetryPreview[];
  droppedCount: number;
}

interface ApiRouteConfig extends RuntimeConfig {
  healthCheckSamples: HttpCheckSampleRecorder;
  operatorHealthObserver: OperatorV2HealthObserver;
  runtimeStartedMonotonic: number;
  operatorProjectionInstanceId: string;
  operatorTerminalRuntime: Promise<{ leases: OperatorTerminalLeases; canonicalServicesRoot: string } | null>;
  bindHost: string;
  baselineServiceIds: ReadonlySet<string> | null;
  features: {
    autostart: boolean;
    monitor: boolean;
    updateScheduler: boolean;
  };
  serviceCatalogUrl?: string;
  serviceCatalogGithubApiBaseUrl?: string;
  operatorReleaseRegistrationSource?: ReleaseRegistrationSource;
  endpointAllocationPlan?: RuntimeEndpointAllocationPlan;
  runtimeGenerationId?: string | null;
  mcpHttpIdentity?: McpHttpIdentityOptions;
  mcpRateLimiter: McpRateLimiter;
  mcpPolicyTestHooks?: ApiServerOptions["mcpPolicyTestHooks"];
  secretRotationTestHooks?: ApiServerOptions["secretRotationTestHooks"];
  runtimeShutdownSlot?: RuntimeShutdownSlot;
  stagedServiceTransfer?: ApiServerOptions["stagedServiceTransfer"];
  stagedServiceTransferCatalogPath?: ApiServerOptions["stagedServiceTransferCatalogPath"];
  reconciliationContextIdentity: Promise<ReconciliationContextInitialization>;
}

export interface RunningApiServer {
  server: Server;
  port: number;
  url: string;
  instanceId: string;
  generationId: string;
  ownerPid: number;
  endpointAllocationPlan: RuntimeEndpointAllocationPlan;
  baselineBootstrap: BootstrapBaselineResult | null;
  monitor: RuntimeServiceMonitor | null;
  updateScheduler: RuntimeUpdateScheduler | null;
  telemetryExportScheduler: RuntimeTelemetryExportScheduler | null;
  mcpStdio: RunningServiceLassoMcpStdioAdapter | null;
  stop: () => Promise<void>;
}

function writeJson(response: ServerResponse, statusCode: number, body: unknown): void {
  response.statusCode = statusCode;
  response.setHeader("content-type", "application/json; charset=utf-8");
  response.end(JSON.stringify(body, null, 2));
}

function notFound(response: ServerResponse): void {
  writeJson(response, 404, {
    error: "not_found",
    message: "Route not found.",
    statusCode: 404,
  });
}

function parseOptionalInteger(value: string | null): number | undefined {
  if (value === null || value.trim().length === 0) {
    return undefined;
  }

  const parsed = Number(value);
  return Number.isFinite(parsed) ? Math.trunc(parsed) : undefined;
}

function parseBooleanQuery(value: string | null): boolean {
  return value === "1" || value?.toLocaleLowerCase() === "true";
}

/**
 * Builtin log-info / log-read / log-search `type` values.
 * `combined` is an alias for `default` (service.log), matching the builtin
 * combined stream that log-info advertises to Service Admin.
 */
function parseBuiltinServiceLogReadType(value: string | null): ServiceLogReadType | null {
  if (value === null || value === "default" || value === "combined") {
    return "default";
  }

  if (value === "stdout" || value === "stderr") {
    return value;
  }

  return null;
}

function parseServiceLogReadType(value: string | null): ServiceLogReadType {
  const type = parseBuiltinServiceLogReadType(value);
  if (type !== null) {
    return type;
  }

  throw new ApiError(
    "invalid_request",
    400,
    "Log type must be one of: default, stdout, stderr, combined.",
  );
}

/**
 * Resolves log-info / log-read queries.
 * Advertised declared/discovered source ids may arrive as `source=` or, for
 * current Service Admin tabs, as `type=<sourceId>`.
 */
function parseServiceLogReadRequest(searchParams: URLSearchParams): {
  type: ServiceLogReadType;
  sourceId: string | null;
} {
  const sourceParam = searchParams.get("source")?.trim() ?? "";
  if (sourceParam !== "") {
    const builtinFromSource = parseBuiltinServiceLogReadType(sourceParam);
    if (builtinFromSource !== null) {
      return { type: builtinFromSource, sourceId: null };
    }

    return { type: "default", sourceId: sourceParam };
  }

  const typeParam = searchParams.get("type");
  const builtinType = parseBuiltinServiceLogReadType(typeParam);
  if (builtinType !== null) {
    return { type: builtinType, sourceId: null };
  }

  if (typeParam === null || typeParam.trim() === "") {
    return { type: "default", sourceId: null };
  }

  return { type: "default", sourceId: typeParam.trim() };
}

function cloneWorkflowRunFacadeState(state: WorkflowRunFacadeState): WorkflowRunFacadeState {
  return JSON.parse(JSON.stringify(state)) as WorkflowRunFacadeState;
}

const OPERATOR_INBOX_TYPES = ["system", "workflow", "service", "update", "security", "help", "error"] as const;
const OPERATOR_INBOX_SEVERITIES = ["info", "success", "warning", "error", "critical"] as const;
const OPERATOR_INBOX_SOURCES = ["runtime", "service", "workflow", "updater", "broker", "admin-ui", "system"] as const;
const OPERATOR_INBOX_FILTERS = ["all", "unread", "updates", "system", "workflow", "service", "errors", "hidden"] as const;
const OPERATOR_INBOX_STATES = ["unread", "read"] as const;
const OPERATOR_INBOX_VISIBILITIES = ["visible", "hidden"] as const;
const OPERATOR_INBOX_ACTION_KINDS = ["link", "api", "command"] as const;
const OPERATOR_INBOX_ACTION_AVAILABILITIES = ["available", "disabled", "expired"] as const;

function parseEnum<T extends string>(
  name: string,
  value: unknown,
  values: readonly T[],
  options: { required?: boolean } = {},
): T | undefined {
  if (value === undefined || value === null || value === "") {
    if (options.required) {
      throw new ApiError("invalid_body", 400, `"${name}" must be one of: ${values.join(", ")}.`);
    }
    return undefined;
  }
  if (typeof value === "string" && values.includes(value as T)) {
    return value as T;
  }
  throw new ApiError("invalid_body", 400, `"${name}" must be one of: ${values.join(", ")}.`);
}

function parseOperatorInboxQuery(searchParams: URLSearchParams): OperatorInboxQuery {
  const limit = parseOptionalInteger(searchParams.get("limit"));
  if (limit !== undefined && limit <= 0) {
    throw new ApiError("invalid_request", 400, '"limit" must be a positive integer.');
  }

  return {
    filter: parseEnum<OperatorInboxFilter>("filter", searchParams.get("filter") ?? undefined, OPERATOR_INBOX_FILTERS),
    type: parseEnum<OperatorInboxType>("type", searchParams.get("type") ?? undefined, OPERATOR_INBOX_TYPES),
    state: parseEnum<OperatorInboxState>("state", searchParams.get("state") ?? undefined, OPERATOR_INBOX_STATES),
    visibility: parseEnum<OperatorInboxVisibility>(
      "visibility",
      searchParams.get("visibility") ?? undefined,
      OPERATOR_INBOX_VISIBILITIES,
    ),
    severity: parseEnum<OperatorInboxSeverity>(
      "severity",
      searchParams.get("severity") ?? undefined,
      OPERATOR_INBOX_SEVERITIES,
    ),
    source: parseEnum<OperatorInboxSource>("source", searchParams.get("source") ?? undefined, OPERATOR_INBOX_SOURCES),
    limit,
    cursor: searchParams.get("cursor") ?? undefined,
  };
}

function parseOperatorInboxRecordBody(input: unknown): OperatorInboxInput {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Operator inbox record body must be a JSON object.");
  }
  const candidate = input as Record<string, unknown>;
  if (typeof candidate.dedupeKey !== "string" || !candidate.dedupeKey.trim()) {
    throw new ApiError("invalid_body", 400, '"dedupeKey" must be a non-empty string.');
  }
  if (typeof candidate.title !== "string" || !candidate.title.trim()) {
    throw new ApiError("invalid_body", 400, '"title" must be a non-empty string.');
  }
  if (typeof candidate.summary !== "string") {
    throw new ApiError("invalid_body", 400, '"summary" must be a string.');
  }
  if (candidate.details !== undefined && candidate.details !== null && typeof candidate.details !== "string") {
    throw new ApiError("invalid_body", 400, '"details" must be a string or null when present.');
  }

  const action = candidate.action;
  if (action !== undefined && action !== null && (!action || typeof action !== "object" || Array.isArray(action))) {
    throw new ApiError("invalid_body", 400, '"action" must be an object or null when present.');
  }
  if (action && typeof action === "object" && !Array.isArray(action)) {
    const actionRecord = action as Record<string, unknown>;
    parseEnum<OperatorInboxActionKind>("action.kind", actionRecord.kind, OPERATOR_INBOX_ACTION_KINDS, { required: true });
    parseEnum<OperatorInboxActionAvailability>(
      "action.availability",
      actionRecord.availability,
      OPERATOR_INBOX_ACTION_AVAILABILITIES,
      { required: true },
    );
  }

  return {
    dedupeKey: candidate.dedupeKey,
    title: candidate.title,
    summary: candidate.summary,
    details: typeof candidate.details === "string" ? candidate.details : null,
    type: parseEnum<OperatorInboxType>("type", candidate.type, OPERATOR_INBOX_TYPES, { required: true }) ?? "system",
    severity: parseEnum<OperatorInboxSeverity>("severity", candidate.severity, OPERATOR_INBOX_SEVERITIES, { required: true }) ?? "info",
    source: parseEnum<OperatorInboxSource>("source", candidate.source, OPERATOR_INBOX_SOURCES, { required: true }) ?? "runtime",
    relatedTarget: candidate.relatedTarget as OperatorInboxInput["relatedTarget"],
    action: candidate.action as OperatorInboxInput["action"],
    observedAt: typeof candidate.observedAt === "string" ? candidate.observedAt : undefined,
  };
}

function parseOperatorInboxMutationBody(input: unknown): { now?: string } {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return {};
  }
  const candidate = input as Record<string, unknown>;
  if (candidate.now !== undefined && typeof candidate.now !== "string") {
    throw new ApiError("invalid_body", 400, '"now" must be an ISO timestamp string when present.');
  }
  return {
    now: typeof candidate.now === "string" ? candidate.now : undefined,
  };
}

function parseOperatorInboxBulkBody(input: unknown): {
  action: "read" | "hide";
  ids: string[];
  now?: string;
} {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Operator inbox bulk body must be a JSON object.");
  }
  const candidate = input as Record<string, unknown>;
  if (candidate.action !== "read" && candidate.action !== "hide") {
    throw new ApiError("invalid_body", 400, '"action" must be one of: read, hide.');
  }
  if (!Array.isArray(candidate.ids) || candidate.ids.some((entry) => typeof entry !== "string" || !entry.trim())) {
    throw new ApiError("invalid_body", 400, '"ids" must be an array of non-empty strings.');
  }
  if (candidate.now !== undefined && typeof candidate.now !== "string") {
    throw new ApiError("invalid_body", 400, '"now" must be an ISO timestamp string when present.');
  }
  return {
    action: candidate.action,
    ids: candidate.ids,
    now: typeof candidate.now === "string" ? candidate.now : undefined,
  };
}

function parseOperatorActionRecordBody(input: unknown): OperatorActionInput {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Operator action record body must be a JSON object.");
  }
  const candidate = input as Record<string, unknown>;
  if (typeof candidate.dedupeKey !== "string" || !candidate.dedupeKey.trim()) {
    throw new ApiError("invalid_body", 400, '"dedupeKey" must be a non-empty string.');
  }
  if (candidate.severity !== "info" && candidate.severity !== "warning" && candidate.severity !== "critical") {
    throw new ApiError("invalid_body", 400, '"severity" must be one of: info, warning, critical.');
  }
  if (typeof candidate.title !== "string" || !candidate.title.trim()) {
    throw new ApiError("invalid_body", 400, '"title" must be a non-empty string.');
  }
  if (typeof candidate.summary !== "string") {
    throw new ApiError("invalid_body", 400, '"summary" must be a string.');
  }

  return {
    dedupeKey: candidate.dedupeKey,
    severity: candidate.severity,
    source: candidate.source as OperatorActionInput["source"],
    title: candidate.title,
    summary: candidate.summary,
    evidence: Array.isArray(candidate.evidence) ? candidate.evidence as OperatorActionInput["evidence"] : [],
    observedAt: typeof candidate.observedAt === "string" ? candidate.observedAt : undefined,
  };
}

function parseOperatorActionMutationBody(input: unknown): OperatorActionMutationInput {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return {};
  }
  const candidate = input as Record<string, unknown>;
  if (candidate.deferredUntil !== undefined && candidate.deferredUntil !== null && typeof candidate.deferredUntil !== "string") {
    throw new ApiError("invalid_body", 400, '"deferredUntil" must be a string or null when present.');
  }
  if (candidate.actor !== undefined && candidate.actor !== null && typeof candidate.actor !== "string") {
    throw new ApiError("invalid_body", 400, '"actor" must be a string or null when present.');
  }
  if (candidate.reason !== undefined && candidate.reason !== null && typeof candidate.reason !== "string") {
    throw new ApiError("invalid_body", 400, '"reason" must be a string or null when present.');
  }
  return {
    deferredUntil: typeof candidate.deferredUntil === "string" ? candidate.deferredUntil : null,
    actor: typeof candidate.actor === "string" ? candidate.actor : null,
    reason: typeof candidate.reason === "string" ? candidate.reason : null,
  };
}

function parseOperatorCommandBody(input: unknown): OperatorCommandRequest {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Operator command body must be a JSON object.");
  }

  const candidate = input as Record<string, unknown>;
  if (candidate.command !== undefined && typeof candidate.command !== "string") {
    throw new ApiError("invalid_body", 400, '"command" must be a string when present.');
  }
  if (candidate.args !== undefined && (!Array.isArray(candidate.args) || candidate.args.some((entry) => typeof entry !== "string"))) {
    throw new ApiError("invalid_body", 400, '"args" must be an array of strings when present.');
  }
  if (candidate.serviceId !== undefined && typeof candidate.serviceId !== "string") {
    throw new ApiError("invalid_body", 400, '"serviceId" must be a string when present.');
  }
  if (candidate.tail !== undefined && typeof candidate.tail !== "number") {
    throw new ApiError("invalid_body", 400, '"tail" must be a number when present.');
  }

  return {
    command: typeof candidate.command === "string" ? candidate.command : undefined,
    args: Array.isArray(candidate.args) ? candidate.args : undefined,
    serviceId: typeof candidate.serviceId === "string" ? candidate.serviceId : undefined,
    tail: typeof candidate.tail === "number" ? candidate.tail : undefined,
    actor: candidate.actor as OperatorCommandRequest["actor"],
  };
}

async function readJsonBody(
  request: IncomingMessage,
  options: { maxBytes?: number; rejectDuplicateKeys?: boolean } = {},
): Promise<unknown> {
  const chunks: Buffer[] = [];
  let totalBytes = 0;
  const contentLength = Number(request.headers["content-length"]);
  if (options.maxBytes !== undefined && Number.isFinite(contentLength) && contentLength > options.maxBytes) {
    throw new ApiError("payload_too_large", 413, "Request body exceeds the allowed size.");
  }

  for await (const chunk of request) {
    const buffer = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
    totalBytes += buffer.length;
    if (options.maxBytes !== undefined && totalBytes > options.maxBytes) {
      throw new ApiError("payload_too_large", 413, "Request body exceeds the allowed size.");
    }
    chunks.push(buffer);
  }

  if (chunks.length === 0) {
    return {};
  }

  const body = Buffer.concat(chunks).toString("utf8").trim();
  if (body.length === 0) {
    return {};
  }

  try {
    if (options.rejectDuplicateKeys) assertNoDuplicateJsonKeys(body);
    return JSON.parse(body) as unknown;
  } catch {
    throw new ApiError("invalid_json", 400, "Request body must be valid JSON.");
  }
}

async function readBinaryBody(request: IncomingMessage, maxBytes: number): Promise<Buffer> {
  const chunks: Buffer[] = []; let total = 0;
  for await (const chunk of request) {
    const value = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
    total += value.length;
    if (total > maxBytes) throw new ApiError("payload_too_large", 413, "Request body exceeds the allowed size.");
    chunks.push(value);
  }
  return Buffer.concat(chunks);
}

function exactTransferHeader(request: IncomingMessage, name: string, pattern: RegExp): string {
  const values: string[] = [];
  for (let index = 0; index < request.rawHeaders.length; index += 2) {
    if (request.rawHeaders[index]?.toLowerCase() === name) values.push(request.rawHeaders[index + 1] ?? "");
  }
  if (values.length !== 1 || values[0]!.includes(",") || !pattern.test(values[0]!)) {
    throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  }
  return values[0]!;
}

/**
 * Transfer credentials are a transport prerequisite, distinct from the
 * runtime policy actor.  Check it after closed-header shape validation so a
 * duplicated credential cannot reveal whether any actor or stage exists.
 */
function transferBearerCredential(request: IncomingMessage): string {
  const values: string[] = [];
  for (let index = 0; index < request.rawHeaders.length; index += 2) {
    if (request.rawHeaders[index]?.toLowerCase() === "authorization") values.push(request.rawHeaders[index + 1] ?? "");
  }
  if (values.length === 0) throw new ApiError("actor_credential_missing", 401, "Transfer actor credential is required.");
  if (values.length !== 1 || values[0]!.includes(",")) throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  if (!/^Bearer [^\s,]+$/u.test(values[0]!)) throw new ApiError("actor_credential_invalid", 401, "Transfer actor credential is invalid.");
  return values[0]!;
}

/** Parse the complete closed transfer-header grammar before authentication. */
function parseClosedTransferHeaders(request: IncomingMessage, method: string | undefined, tail: string): void {
  const routeHeaders = new Set(["authorization", "content-type", "content-length", "content-range", "x-service-transfer-token", "x-service-transfer-confirmation", "x-chunk-sha256"]);
  const seen = new Map<string, string[]>();
  for (let index = 0; index < request.rawHeaders.length; index += 2) {
    const name = request.rawHeaders[index]?.toLowerCase() ?? "";
    const value = request.rawHeaders[index + 1] ?? "";
    if (name.startsWith("x-service-transfer-") && !routeHeaders.has(name)) throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
    if (routeHeaders.has(name)) seen.set(name, [...(seen.get(name) ?? []), value]);
  }
  const expected = new Set<string>(["authorization"]);
  if (method === "PUT" && /^chunks\/(0|[1-9][0-9]{0,1})$/u.test(tail)) {
    expected.add("x-service-transfer-token"); expected.add("x-chunk-sha256"); expected.add("content-range"); expected.add("content-length");
  }
  if (method === "POST" && tail === "registration") expected.add("x-service-transfer-confirmation");
  const allowed = new Set([...expected, "content-type", "content-length"]);
  for (const [name, values] of seen) if (values.length !== 1 || values[0]!.includes(",") || !allowed.has(name)) throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  // Credential absence has a stable authentication result. All other route
  // prerequisites remain closed-header validation failures.
  for (const name of expected) if (name !== "authorization" && !seen.has(name)) throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  if (expected.has("x-service-transfer-token")) exactTransferHeader(request, "x-service-transfer-token", /^sut_[A-Za-z0-9_-]{43}$/u);
  if (expected.has("x-service-transfer-confirmation")) exactTransferHeader(request, "x-service-transfer-confirmation", /^scf_[A-Za-z0-9_-]{32}$/u);
  if (expected.has("x-chunk-sha256")) exactTransferHeader(request, "x-chunk-sha256", /^[a-f0-9]{64}$/u);
  if (expected.has("content-range")) parseTransferRange(exactTransferHeader(request, "content-range", /^bytes [0-9]+-[0-9]+\/[0-9]+$/u));
  if (expected.has("content-length")) exactTransferHeader(request, "content-length", /^[1-9][0-9]{0,6}$/u);
  const jsonBody = method === "POST" && (tail === "" || tail === "registration");
  if (jsonBody && exactTransferHeader(request, "content-type", /^application\/json$/u) !== "application/json") {
    throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  }
  if (expected.has("x-service-transfer-token") && exactTransferHeader(request, "content-type", /^application\/octet-stream$/u) !== "application/octet-stream") {
    throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  }
}

/** Reject duplicate object members before JSON.parse discards their spelling. */
function assertNoDuplicateJsonObjectMembers(source: string): void {
  const stack: Array<Set<string> | null> = [];
  for (let index = 0; index < source.length; index += 1) {
    const character = source[index]!;
    if (character === '"') {
      let encoded = "";
      index += 1;
      for (; index < source.length; index += 1) {
        const current = source[index]!;
        if (current === "\\") { encoded += current + (source[index + 1] ?? ""); index += 1; continue; }
        if (current === '"') break;
        encoded += current;
      }
      let value: string;
      try { value = JSON.parse(`"${encoded}"`) as string; }
      catch { throw new ApiError("invalid_json", 400, "Request body must be valid JSON."); }
      let next = index + 1;
      while (/\s/u.test(source[next] ?? "")) next += 1;
      const object = stack.at(-1);
      if (source[next] === ":" && object) {
        if (object.has(value)) throw new ApiError("invalid_request", 400, "Transfer request body is invalid.");
        object.add(value);
      }
      continue;
    }
    if (character === "{") stack.push(new Set<string>());
    else if (character === "[") stack.push(null);
    else if (character === "}" || character === "]") stack.pop();
  }
}

async function readTransferJsonBody(request: IncomingMessage, options: { maxBytes: number }): Promise<unknown> {
  const chunks: Buffer[] = [];
  let totalBytes = 0;
  const contentLength = Number(request.headers["content-length"]);
  if (Number.isFinite(contentLength) && contentLength > options.maxBytes) throw new ApiError("payload_too_large", 413, "Request body exceeds the allowed size.");
  for await (const chunk of request) {
    const buffer = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
    totalBytes += buffer.length;
    if (totalBytes > options.maxBytes) throw new ApiError("payload_too_large", 413, "Request body exceeds the allowed size.");
    chunks.push(buffer);
  }
  const body = Buffer.concat(chunks).toString("utf8").trim();
  if (!body) return {};
  assertNoDuplicateJsonObjectMembers(body);
  try { return JSON.parse(body) as unknown; }
  catch { throw new ApiError("invalid_json", 400, "Request body must be valid JSON."); }
}

function parseTransferRange(value: string): { start: number; end: number; total: number } {
  const match = /^bytes (0|[1-9][0-9]*)-(0|[1-9][0-9]*)\/(0|[1-9][0-9]*)$/u.exec(value);
  if (!match) throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  const start = Number(match[1]), end = Number(match[2]), total = Number(match[3]);
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || !Number.isSafeInteger(total) || start > end || end >= total) throw new ApiError("invalid_request", 400, "Transfer request headers are invalid.");
  return { start, end, total };
}

function assertNoDuplicateJsonKeys(body: string): void {
  assertNoDuplicateJsonObjectMembers(body);
}

function getAuditActor(input: unknown): string {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return "unknown";
  }

  const actor = (input as Record<string, unknown>).actor;
  return typeof actor === "string" && actor.trim().length > 0 ? actor.trim() : "unknown";
}

function parseStdinWriteBody(body: unknown): { input: string; actor: string } {
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    throw new ApiError("invalid_body", 400, "Stdin write body must be a JSON object.");
  }

  const record = body as Record<string, unknown>;
  if (record.stream !== undefined && record.stream !== "stdin") {
    throw new ApiError("invalid_body", 400, '"stream" must be "stdin" when present.');
  }

  if (typeof record.input !== "string") {
    throw new ApiError("invalid_body", 400, '"input" must be a string.');
  }

  const input = record.input;
  if (input.trim().length === 0) {
    throw new ApiError("invalid_body", 400, '"input" must be a non-empty string.');
  }

  if (input.length > MAX_STDIN_INPUT_LENGTH) {
    throw new ApiError(
      "invalid_body",
      400,
      `"input" must be at most ${String(MAX_STDIN_INPUT_LENGTH)} characters.`,
    );
  }

  if (input.includes("\0")) {
    throw new ApiError("invalid_body", 400, '"input" must not contain null bytes.');
  }

  return {
    input,
    actor: getAuditActor(body),
  };
}

const sensitiveAuditKeyTerms = ["password", "passwd", "secret", "token", "key", "credential"];

function isAuditKeyCharacter(character: string): boolean {
  const code = character.charCodeAt(0);
  return (
    (code >= 48 && code <= 57) ||
    (code >= 65 && code <= 90) ||
    (code >= 97 && code <= 122) ||
    character === "_" ||
    character === "." ||
    character === "-"
  );
}

function isAuditWhitespace(character: string): boolean {
  return character.trim().length === 0;
}

function redactAuditCredentialAssignments(value: string): string {
  let cursor = 0;
  let index = 0;
  let redacted = "";

  while (index < value.length) {
    if (!isAuditKeyCharacter(value[index] ?? "")) {
      index += 1;
      continue;
    }

    const keyStart = index;
    while (index < value.length && isAuditKeyCharacter(value[index] ?? "")) index += 1;
    const key = value.slice(keyStart, index).toLowerCase();
    const sensitive = sensitiveAuditKeyTerms.some((term) => key.includes(term));

    while (index < value.length && isAuditWhitespace(value[index] ?? "")) index += 1;
    if (value[index] !== ":" && value[index] !== "=") continue;
    index += 1;
    while (index < value.length && isAuditWhitespace(value[index] ?? "")) index += 1;
    if (!sensitive) continue;

    const secretStart = index;
    while (
      index < value.length &&
      !isAuditWhitespace(value[index] ?? "") &&
      value[index] !== "," &&
      value[index] !== ";"
    ) {
      index += 1;
    }
    if (secretStart === index) continue;

    redacted += `${value.slice(cursor, secretStart)}[redacted]`;
    cursor = index;
  }

  return `${redacted}${value.slice(cursor)}`;
}

function redactAuditText(value: string): string {
  return redactAuditCredentialAssignments(value)
    .replace(/(bearer\s+)[A-Za-z0-9._~+/=-]+/gi, "$1[redacted]")
    .replace(/(gh[pousr]_[A-Za-z0-9_]+)/g, "[redacted]")
    .replace(/\s+/g, " ")
    .trim();
}

function safeAuditText(value: unknown, fallback: string | null = null): string | null {
  if (typeof value !== "string") {
    return fallback;
  }
  const redacted = redactAuditText(value).slice(0, 240);
  return redacted || fallback;
}

function getApiErrorStatusCode(error: unknown): number {
  return toApiErrorBody(error).statusCode;
}

function getAuditFailureReason(error: unknown): string {
  return redactAuditText(toApiErrorBody(error).message);
}

function createRuntimeAuthResponse(auth: RuntimeAuthPolicyStatus): RuntimeAuthStatusResponse {
  return {
    auth,
  };
}

export interface BrokerManagementProxyRoute {
  brokerPath: string;
  auditAction: string;
  revealBoundary: boolean;
  permission: "workspace:read" | "security:manage" | "backup:read" | "backup:create" | "backup:restore";
  sensitive: boolean;
}

interface BrokerManagementRouteDefinition {
  method: "GET" | "POST";
  brokerPath: string;
  permission: "workspace:read" | "security:manage" | "backup:read" | "backup:create" | "backup:restore";
  sensitive: boolean;
}

const BROKER_SECRET_PROXY_PATHS = new Map<string, BrokerManagementRouteDefinition>([
  ["management", { method: "GET", brokerPath: "/v1/management/secrets", permission: "workspace:read", sensitive: false }],
  ["value-search", { method: "GET", brokerPath: "/v1/management/secrets/value-search", permission: "security:manage", sensitive: false }],
  ["reveal", { method: "POST", brokerPath: "/v1/management/secrets/reveal", permission: "security:manage", sensitive: true }],
  ["create/dry-run", { method: "POST", brokerPath: "/v1/management/secrets/create/dry-run", permission: "security:manage", sensitive: false }],
  ["create/apply", { method: "POST", brokerPath: "/v1/management/secrets/create/apply", permission: "security:manage", sensitive: true }],
  ["edit/dry-run", { method: "POST", brokerPath: "/v1/management/secrets/edit/dry-run", permission: "security:manage", sensitive: false }],
  ["edit/apply", { method: "POST", brokerPath: "/v1/management/secrets/edit/apply", permission: "security:manage", sensitive: true }],
  ["reset/dry-run", { method: "POST", brokerPath: "/v1/management/secrets/reset/dry-run", permission: "security:manage", sensitive: false }],
  ["reset/apply", { method: "POST", brokerPath: "/v1/management/secrets/reset/apply", permission: "security:manage", sensitive: true }],
  ["decommission/dry-run", { method: "POST", brokerPath: "/v1/management/secrets/decommission/dry-run", permission: "security:manage", sensitive: false }],
  ["decommission/apply", { method: "POST", brokerPath: "/v1/management/secrets/decommission/apply", permission: "security:manage", sensitive: true }],
  ["decommission/restore", { method: "POST", brokerPath: "/v1/management/secrets/decommission/restore", permission: "security:manage", sensitive: true }],
  ["rotation/dry-run", { method: "POST", brokerPath: "/v1/management/secrets/rotation/dry-run", permission: "security:manage", sensitive: false }],
  ["rotation/status", { method: "POST", brokerPath: "/v1/management/secrets/rotation/status", permission: "workspace:read", sensitive: false }],
  ["rotation/stage", { method: "POST", brokerPath: "/v1/management/secrets/rotation/stage", permission: "security:manage", sensitive: true }],
  ["rotation/activate", { method: "POST", brokerPath: "/v1/management/secrets/rotation/activate", permission: "security:manage", sensitive: true }],
  ["rotation/rollback", { method: "POST", brokerPath: "/v1/management/secrets/rotation/rollback", permission: "security:manage", sensitive: true }],
  ["rotation/retire", { method: "POST", brokerPath: "/v1/management/secrets/rotation/retire", permission: "security:manage", sensitive: true }],
  ["campaigns/create", { method: "POST", brokerPath: "/v1/management/secrets/campaigns/create", permission: "security:manage", sensitive: false }],
  ["campaigns/revalidate", { method: "POST", brokerPath: "/v1/management/secrets/campaigns/revalidate", permission: "security:manage", sensitive: false }],
  ["campaigns/apply", { method: "POST", brokerPath: "/v1/management/secrets/campaigns/apply", permission: "security:manage", sensitive: true }],
  ["campaigns/status", { method: "POST", brokerPath: "/v1/management/secrets/campaigns/status", permission: "workspace:read", sensitive: false }],
  ["sync/dry-run", { method: "POST", brokerPath: "/v1/management/secrets/sync/dry-run", permission: "security:manage", sensitive: false }],
  ["policy/preview", { method: "POST", brokerPath: "/v1/management/secrets/policy/preview", permission: "security:manage", sensitive: false }],
  ["policy/apply", { method: "POST", brokerPath: "/v1/management/secrets/policy/apply", permission: "security:manage", sensitive: true }],
  ["lockouts/clear", { method: "POST", brokerPath: "/v1/management/lockouts/clear", permission: "security:manage", sensitive: true }],
]);

const BROKER_PROVIDER_PROXY_PATHS = new Map<string, BrokerManagementRouteDefinition>([
  ["capabilities", { method: "GET", brokerPath: "/v1/providers/capabilities", permission: "workspace:read", sensitive: false }],
  ["config/status", { method: "GET", brokerPath: "/v1/providers/config/status", permission: "workspace:read", sensitive: false }],
  ["config/validate", { method: "POST", brokerPath: "/v1/providers/config/validate", permission: "security:manage", sensitive: false }],
  ["config/apply", { method: "POST", brokerPath: "/v1/providers/config/apply", permission: "security:manage", sensitive: true }],
  ["migration/dry-run", { method: "POST", brokerPath: "/v1/providers/migration/dry-run", permission: "security:manage", sensitive: false }],
  ["migration/apply", { method: "POST", brokerPath: "/v1/providers/migration/apply", permission: "security:manage", sensitive: true }],
]);

const BROKER_LIFECYCLE_PROXY_PATHS = new Map<string, BrokerManagementRouteDefinition>([
  ["status", { method: "GET", brokerPath: "/v1/management/lifecycle/status", permission: "security:manage", sensitive: false }],
  ["backups", { method: "GET", brokerPath: "/v1/management/lifecycle/backups", permission: "backup:read", sensitive: false }],
  ["backups/create", { method: "POST", brokerPath: "/v1/management/lifecycle/backups", permission: "backup:create", sensitive: false }],
  ["backups/verify", { method: "POST", brokerPath: "/v1/management/lifecycle/backups/verify", permission: "backup:read", sensitive: false }],
  ["restore/dry-run", { method: "POST", brokerPath: "/v1/management/lifecycle/restore/dry-run", permission: "backup:restore", sensitive: false }],
  ["restore/apply", { method: "POST", brokerPath: "/v1/management/lifecycle/restore/apply", permission: "backup:restore", sensitive: true }],
  ["key/rotate", { method: "POST", brokerPath: "/v1/management/lifecycle/key/rotate", permission: "security:manage", sensitive: true }],
]);

const BROKER_OPERATIONS_PROXY_PATHS = new Map<string, BrokerManagementRouteDefinition>([
  ["webdav", { method: "GET", brokerPath: "/v1/file-grants/status", permission: "workspace:read", sensitive: false }],
  ["telemetry", { method: "GET", brokerPath: "/v1/telemetry", permission: "workspace:read", sensitive: false }],
  ["events", { method: "GET", brokerPath: "/v1/events", permission: "workspace:read", sensitive: false }],
]);

const BROKER_EVENT_QUERY_FIELDS = new Set([
  "since",
  "until",
  "serviceId",
  "providerId",
  "sourceId",
  "operation",
  "outcome",
  "severity",
  "family",
  "refPrefix",
  "refHash",
  "limit",
  "cursor",
]);

function containsUnsafeBrokerQueryCharacter(value: string): boolean {
  return Array.from(value).some((character) => {
    const code = character.charCodeAt(0);
    return code <= 0x1f || code === 0x7f;
  });
}

const DIRECT_BROKER_ROTATION_MUTATION_PATHS = new Set([
  "/v1/management/secrets/rotation/stage",
  "/v1/management/secrets/rotation/activate",
  "/v1/management/secrets/rotation/rollback",
  "/v1/management/secrets/rotation/retire",
]);

export function brokerRotationMutationRequiresOrchestration(
  brokerPath: string,
  plan: ReturnType<typeof buildSecretRotationImpactPlan>,
): boolean {
  return DIRECT_BROKER_ROTATION_MUTATION_PATHS.has(brokerPath) && plan.services.length > 0;
}

export function matchBrokerManagementProxyRoute(method: string, url: URL): BrokerManagementProxyRoute | null {
  const parts = url.pathname.split("/").filter(Boolean).map((part) => {
    try {
      return decodeURIComponent(part);
    } catch {
      return "";
    }
  });
  if (parts[0] !== "api" || parts[1] !== "services" || parts[2] !== "@secretsbroker") return null;
  const family = parts[3];
  const suffix = parts.slice(4).join("/");
  const mapping = family === "secrets"
    ? BROKER_SECRET_PROXY_PATHS.get(suffix)
    : family === "providers"
      ? BROKER_PROVIDER_PROXY_PATHS.get(suffix)
      : family === "lifecycle"
        ? BROKER_LIFECYCLE_PROXY_PATHS.get(suffix)
        : family === "operations"
          ? BROKER_OPERATIONS_PROXY_PATHS.get(suffix)
      : undefined;
  if (!mapping || mapping.method !== method) return null;

  const params = new URLSearchParams();
  if (mapping.brokerPath === "/v1/file-grants/status") {
    for (const name of ["limit", "cursor"]) {
      const values = url.searchParams.getAll(name);
      if (values.length === 0) continue;
      const value = values[0] ?? "";
      const number = Number(value);
      if (values.length !== 1 || !/^\d{1,6}$/u.test(value) ||
          (name === "limit" ? number < 1 || number > 200 : number > 131072)) {
        throw new ApiError("invalid_request", 400, "Invalid WebDAV inventory pagination.");
      }
      params.set(name, value);
    }
  }
  if (mapping.brokerPath === "/v1/management/secrets" && url.searchParams.has("search")) {
    params.set("search", (url.searchParams.get("search") ?? "").slice(0, 256));
  }
  if (mapping.brokerPath === "/v1/management/secrets/value-search" && url.searchParams.has("query")) {
    params.set("query", (url.searchParams.get("query") ?? "").slice(0, 256));
  }
  if (mapping.brokerPath === "/v1/events") {
    for (const name of BROKER_EVENT_QUERY_FIELDS) {
      const value = url.searchParams.get(name);
      if (value === null) continue;
      const bounded = value.slice(0, 256);
      if ((name === "limit" || name === "cursor") && !/^\d{1,10}$/u.test(bounded)) {
        continue;
      }
      if (!containsUnsafeBrokerQueryCharacter(bounded)) params.set(name, bounded);
    }
  }

  return {
    brokerPath: `${mapping.brokerPath}${params.size > 0 ? `?${params}` : ""}`,
    auditAction: `secretsbroker.proxy.${family}.${suffix.replaceAll("/", ".")}`,
    revealBoundary: mapping.brokerPath === "/v1/management/secrets/reveal",
    permission: mapping.permission,
    sensitive: mapping.sensitive,
  };
}

export function responseContainsForbiddenBrokerMaterial(
  value: unknown,
  revealBoundary: boolean,
  depth = 0,
  telemetryBoundary = false,
): boolean {
  if (depth > 16 || value === null || typeof value !== "object") return false;
  if (Array.isArray(value)) {
    return value.some((item) => responseContainsForbiddenBrokerMaterial(
      item,
      revealBoundary,
      depth + 1,
      telemetryBoundary,
    ));
  }
  for (const [key, nested] of Object.entries(value as Record<string, unknown>)) {
    const normalized = key.toLowerCase().replaceAll("_", "").replaceAll("-", "");
    if ([
      "token",
      "apitoken",
      "password",
      "passphrase",
      "masterkey",
      "privatekey",
      "credential",
      "credentialvalue",
      "secret",
      "secretvalue",
      "recoveryshare",
      "recoveryshares",
      "ciphertext",
      "payload",
      "nonce",
    ].includes(normalized)) {
      return true;
    }
    if (
      normalized === "value" &&
      !revealBoundary &&
      !(telemetryBoundary && typeof nested === "number" && Number.isFinite(nested))
    ) return true;
    if (responseContainsForbiddenBrokerMaterial(nested, revealBoundary, depth + 1, telemetryBoundary)) return true;
  }
  return false;
}

function validateBrokerRevealResponse(value: unknown, requestId: string, ref: string): void {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new ApiError("broker_contract_invalid", 502, "Secrets Broker reveal response was invalid.");
  }
  const record = value as Record<string, unknown>;
  if (
    record.serviceId !== "@secretsbroker" ||
    record.requestId !== requestId ||
    record.ref !== ref ||
    record.operation !== "reveal" ||
    record.outcome !== "ready" ||
    typeof record.value !== "string" ||
    record.value.length === 0 ||
    Buffer.byteLength(record.value) > 64 * 1024 ||
    typeof record.ttlSeconds !== "number" ||
    !Number.isInteger(record.ttlSeconds) ||
    record.ttlSeconds < 1 ||
    record.ttlSeconds > 300 ||
    record.auditStatus !== "audit_recorded"
  ) {
    throw new ApiError("broker_contract_invalid", 502, "Secrets Broker reveal response failed correlation validation.");
  }
}

function validateLegacyBrokerRevealResponse(value: unknown, ref: string): void {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new ApiError("broker_contract_invalid", 502, "Secrets Broker legacy reveal response was invalid.");
  }
  const record = value as Record<string, unknown>;
  if (
    record.serviceId !== "@secretsbroker" ||
    record.ref !== ref ||
    record.outcome !== "ready" ||
    record.revealed !== false ||
    record.valuePresent !== true
  ) {
    throw new ApiError(
      "broker_contract_invalid",
      502,
      "Secrets Broker legacy reveal response failed metadata-only validation.",
    );
  }
}

function isUnauthenticatedRuntimeRoute(method: string, pathname: string): boolean {
  if (method === "GET" && pathname === "/api/health") return true;
  if (method === "GET" && pathname === "/api/runtime/capabilities") return true;
  if (method === "GET" && pathname === "/api/runtime/security") return true;
  if (method === "GET" && pathname === "/api/security") return true;
  if (method === "GET" && pathname === "/api/setup/status") return true;
  if (method === "POST" && pathname === "/api/setup/bootstrap") return true;
  if (method === "POST" && pathname === "/api/runtime/auth/local") return true;
  if (method === "GET" && pathname === "/api/runtime/auth/first-run") return true;
  if (method === "POST" && pathname === "/api/runtime/auth/first-run/acknowledge") return true;
  return false;
}

function isMcpOwnedAuthenticationRoute(pathname: string): boolean {
  return pathname === "/api/mcp" || pathname === MCP_PROTECTED_RESOURCE_METADATA_PATH || pathname === "/api/operator/v2/reconciliation-context";
}

function writeMcpPolicyError(response: ServerResponse, error: McpHttpPolicyError): void {
  if (error.wwwAuthenticate) response.setHeader("www-authenticate", error.wwwAuthenticate);
  if (error.retryAfterSeconds) response.setHeader("retry-after", String(error.retryAfterSeconds));
  writeJson(response, error.statusCode, mcpPolicyErrorBody(error));
}

const mcpGuardedToolActions: Readonly<Record<string, McpGuardedActionName>> = {
  service_lasso_start_service: "service_start",
  service_lasso_stop_service: "service_stop",
  service_lasso_restart_service: "service_restart",
  service_lasso_install_service: "service_install",
  service_lasso_configure_service: "service_configure",
  service_lasso_run_setup_step: "setup_step_run",
  service_lasso_check_updates: "update_check",
  service_lasso_download_update: "update_download",
  service_lasso_install_update: "update_install",
  service_lasso_start_all: "runtime_start_all",
  service_lasso_stop_all: "runtime_stop_all",
  service_lasso_reload_runtime: "runtime_reload",
  service_lasso_set_autostart: "runtime_set_autostart",
};

function safeDeniedMcpGuardedAttempts(parsedBody: unknown): Array<{
  action: McpGuardedActionName;
  targetIds: string[];
}> {
  const messages = Array.isArray(parsedBody) ? parsedBody : [parsedBody];
  return messages.slice(0, 50).flatMap((message) => {
    if (!message || typeof message !== "object" || Array.isArray(message)) return [];
    const record = message as Record<string, unknown>;
    if (record.method !== "tools/call" || !record.params || typeof record.params !== "object" || Array.isArray(record.params)) return [];
    const params = record.params as Record<string, unknown>;
    const action = typeof params.name === "string" ? mcpGuardedToolActions[params.name] : undefined;
    if (!action) return [];
    const args = params.arguments && typeof params.arguments === "object" && !Array.isArray(params.arguments)
      ? params.arguments as Record<string, unknown>
      : {};
    const serviceId = typeof args.serviceId === "string" && /^@?[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/u.test(args.serviceId)
      ? args.serviceId
      : null;
    return [{ action, targetIds: serviceId ? [serviceId] : [] }];
  });
}

async function recordMcpAuthorizationAudit(
  config: ApiRouteConfig,
  request: IncomingMessage,
  outcome: "success" | "failure",
  statusCode: number,
  authorization?: McpHttpAuthorization,
  reason?: string,
  parsedBody?: unknown,
  routeTemplate: string = "/api/mcp",
  authorizationDecision?: "allowed" | "denied",
): Promise<void> {
  try {
    const appendAuthorizationAudit = async (event: AppendAuditEventInput): Promise<void> => {
      await appendAuditEvent(event);
      const { workspaceRoot: _workspaceRoot, serviceRoot: _serviceRoot, ...projection } = event;
      await config.mcpPolicyTestHooks?.appendAuditEvent?.(projection);
    };
    await appendAuthorizationAudit({
      workspaceRoot: config.workspaceRoot,
      source: "runtime-api",
      action: `mcp.auth.${authorizationDecision ?? (outcome === "success" ? "allowed" : "denied")}`,
      actor: authorization?.actor.actorId ?? "mcp-unauthenticated",
      method: request.method ?? "POST",
      routeTemplate,
      outcome,
      statusCode,
      summary: outcome === "success"
        ? "Operator MCP request passed the transport identity and scope boundary."
        : "Operator MCP request was denied by the transport identity or scope boundary.",
      reason: reason ?? (outcome === "success" ? "authorized" : "denied"),
      correlationId: `mcp-auth-${randomUUID()}`,
      metadata: authorization
        ? {
            actorKind: authorization.actor.kind,
            clientId: authorization.actor.clientId,
            permissionProfile: authorization.actor.permissionProfile,
            scopes: [...authorization.actor.scopes],
          }
        : {},
    });
    if (outcome === "failure" && authorization) {
      for (const attempt of safeDeniedMcpGuardedAttempts(parsedBody)) {
        await appendAuthorizationAudit({
          workspaceRoot: config.workspaceRoot,
          source: "runtime-mcp",
          action: "mcp.action.denied",
          actor: authorization.actor.actorId,
          subject: attempt.action,
          method: "MCP",
          routeTemplate: `tool:${attempt.action}`,
          outcome: "failure",
          statusCode,
          summary: "Guarded MCP action denied by the transport policy boundary.",
          reason: reason ?? "denied",
          correlationId: `mcp-action-${randomUUID()}`,
          metadata: {
            clientId: authorization.actor.clientId,
            action: attempt.action,
            targetIds: attempt.targetIds,
            targetCount: attempt.targetIds.length,
          },
        });
      }
    }
  } catch {
    throw new McpHttpPolicyError("mcp_audit_unavailable", 503);
  }
}

async function rejectUnauthorizedRemoteRequest(
  request: IncomingMessage,
  config: ApiRouteConfig,
  auth: RuntimeAuthPolicyStatus,
): Promise<never> {
  await appendAuditEvent({
    workspaceRoot: config.workspaceRoot,
    source: "runtime-api",
    action: "auth.remote.denied",
    actor: "remote-unauthenticated",
    method: request.method ?? "GET",
    routeTemplate: new URL(request.url ?? "/", "http://127.0.0.1").pathname,
    outcome: "failure",
    statusCode: 401,
    summary: "Remote runtime API request denied because no accepted authentication context was present.",
    reason: auth.blockers.join(",") || "remote_auth_required",
    metadata: {
      clientAddress: auth.request.clientAddress,
      bindHost: auth.policy.bindHost,
      zitadelEnabled: auth.policy.zitadelEnabled,
      localTokenConfigured: auth.policy.localTokenConfigured,
      forceSso: auth.policy.forceSso,
    },
  });
  const identityDenied =
    auth.blockers.includes("trusted_ingress_identity_missing") ||
    auth.blockers.includes("trusted_ingress_identity_mismatch");
  const message = identityDenied
    ? "Trusted ingress identity is missing, spoofed, or mismatched."
    : auth.blockers.includes("force_sso_required")
      ? "Remote Service Lasso API access requires SSO because FORCE_SSO is enabled."
      : "Remote Service Lasso API access requires Zitadel authentication or an explicit local operator proof.";
  throw new ApiError(
    auth.blockers[0] ?? "remote_auth_required",
    401,
    message,
  );
}

function getOperatorActionAuditItem(queue: OperatorActionQueueState, itemId?: string | null): OperatorActionItem | null {
  if (itemId) {
    return queue.items.find((item) => item.id === itemId) ?? null;
  }
  return queue.items[0] ?? null;
}

async function appendOperatorActionQueueAuditEvent(input: {
  workspaceRoot: string;
  action: "operator.action.record" | "operator.action.acknowledge" | "operator.action.defer" | "operator.action.reopen";
  routeTemplate: string;
  outcome: "success" | "failure";
  statusCode: number;
  item?: OperatorActionItem | null;
  itemId?: string | null;
  actor?: string | null;
  reason?: string | null;
  mutation?: string | null;
}): Promise<void> {
  const item = input.item ?? null;
  const subject = item?.id ?? safeAuditText(input.itemId);
  const metadata: Record<string, string | null> = {
    itemId: subject,
    queueStatus: item?.status ?? null,
    severity: item?.severity ?? null,
    sourceKind: item?.source.kind ?? null,
    serviceId: item?.source.serviceId ?? null,
    reference: item?.source.reference ?? null,
    mutation: input.mutation ?? null,
  };

  await appendAuditEvent({
    workspaceRoot: input.workspaceRoot,
    source: "runtime-api",
    action: input.action,
    actor: safeAuditText(input.actor, "unknown") ?? "unknown",
    subject: subject ?? undefined,
    method: "POST",
    routeTemplate: input.routeTemplate,
    outcome: input.outcome,
    statusCode: input.statusCode,
    summary:
      input.outcome === "success"
        ? `Operator action queue ${input.action.replace("operator.action.", "")} completed.`
        : `Operator action queue ${input.action.replace("operator.action.", "")} failed.`,
    reason: safeAuditText(input.reason),
    metadata,
  });
}

function getConfirmationRequestActor(input: unknown): string {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return "unknown";
  }

  const actor = (input as Record<string, unknown>).actor;
  if (!actor || typeof actor !== "object" || Array.isArray(actor)) {
    return "unknown";
  }

  const actorRecord = actor as Record<string, unknown>;
  if (typeof actorRecord.actorId === "string" && actorRecord.actorId.trim()) {
    return actorRecord.actorId.trim();
  }
  if (typeof actorRecord.source === "string" && typeof actorRecord.senderId === "string") {
    return `${actorRecord.source}:${actorRecord.senderId}`;
  }
  if (typeof actorRecord.senderDisplay === "string" && actorRecord.senderDisplay.trim()) {
    return actorRecord.senderDisplay.trim();
  }
  return "unknown";
}

async function appendOperatorCommandConfirmationRuntimeAuditEvent(input: {
  workspaceRoot: string;
  action: "operator.confirmation.issue" | "operator.confirmation.confirm" | "operator.confirmation.execute";
  routeTemplate: string;
  outcome: "success" | "failure";
  statusCode: number;
  audit?: OperatorCommandConfirmationAuditEvent | null;
  confirmationId?: string | null;
  actor?: string | null;
  reason?: string | null;
}): Promise<void> {
  const audit = input.audit ?? null;
  const confirmationId = safeAuditText(audit?.confirmationId ?? input.confirmationId);
  const serviceId = safeAuditText(audit?.targetServiceId);
  const confirmationEvent = safeAuditText(audit?.event);
  const command = safeAuditText(audit?.command);
  const resultStatus = safeAuditText(audit?.resultStatus);
  const reason = safeAuditText(audit?.errorCode ?? input.reason);

  await appendAuditEvent({
    workspaceRoot: input.workspaceRoot,
    source: "runtime-api",
    action: input.action,
    actor: safeAuditText(audit?.actorId ?? input.actor, "unknown") ?? "unknown",
    subject: confirmationId ?? undefined,
    serviceId: serviceId ?? undefined,
    method: "POST",
    routeTemplate: input.routeTemplate,
    outcome: input.outcome,
    statusCode: input.statusCode,
    summary:
      input.outcome === "success"
        ? `${input.action.replace("operator.confirmation.", "Operator confirmation ")} completed.`
        : `${input.action.replace("operator.confirmation.", "Operator confirmation ")} failed.`,
    reason,
    metadata: {
      confirmationId,
      confirmationEvent,
      resultStatus,
      command,
      planId: safeAuditText(audit?.planId),
      channel: safeAuditText(audit?.channel),
      chatId: safeAuditText(audit?.chatId),
      senderId: safeAuditText(audit?.senderId),
      sourceMessageId: safeAuditText(audit?.sourceMessageId),
    },
  });
}

async function appendWorkflowFacadeRuntimeAuditEvent(input: {
  config: ApiRouteConfig;
  action: WorkflowFacadeAuditEvent["action"];
  routeTemplate: string;
  statusCode: number;
  context: PlatformRequestContext;
  outcome: "success" | "failure";
  auditEvent?: WorkflowFacadeAuditEvent | null;
  workspaceId: string;
  workflowId?: string | null;
  facadeRunId?: string | null;
  reason?: string | null;
}): Promise<void> {
  const auditEvent = input.auditEvent ?? null;
  const facadeRunId = safeAuditText(auditEvent?.facadeRunId ?? input.facadeRunId);
  const workflowId = safeAuditText(auditEvent?.workflowId ?? input.workflowId);
  const workspaceId = safeAuditText(auditEvent?.workspaceId ?? input.workspaceId);
  const reason = safeAuditText(auditEvent?.reason ?? input.reason);

  await appendAuditEvent({
    workspaceRoot: input.config.workspaceRoot,
    source: "runtime-api",
    action: input.action,
    actor: safeAuditText(auditEvent?.actorUserId ?? input.context.userId, "unknown") ?? "unknown",
    subject: facadeRunId ?? workflowId ?? undefined,
    method: "POST",
    routeTemplate: input.routeTemplate,
    outcome: input.outcome,
    statusCode: input.statusCode,
    summary:
      input.outcome === "success"
        ? `Workflow ${input.action.replace("workflow.run.", "run ")} accepted.`
        : `Workflow ${input.action.replace("workflow.run.", "run ")} failed.`,
    reason,
    correlationId: safeAuditText(auditEvent?.id),
    relatedRevisionId: safeAuditText(auditEvent?.engineRunId),
    metadata: {
      workspaceId,
      workflowId,
      facadeRunId,
      engineRunId: safeAuditText(auditEvent?.engineRunId),
      facadeOutcome: safeAuditText(auditEvent?.outcome),
    },
  });
}

async function appendWorkflowRepoRuntimeAuditEvent(input: {
  config: ApiRouteConfig;
  action: "workflow.repo.sync" | "workflow.repo.activate" | "workflow.repo.rollback";
  routeTemplate: string;
  outcome: "success" | "failure";
  statusCode: number;
  actor?: string | null;
  result?: WorkflowRepoActivationResult | WorkflowRepoSyncState | null;
  sources?: WorkflowRepoSource[] | null;
  reason?: string | null;
}): Promise<void> {
  const result = input.result ?? null;
  const state = result && "state" in result ? result.state : result;
  const active = result && "active" in result ? result.active : state?.active;
  const diagnostics = result && "diagnostics" in result ? result.diagnostics : state?.failed?.diagnostics ?? [];
  const sourceIds = (input.sources ?? [])
    .map((source) => safeAuditText(source.id))
    .filter((value): value is string => value !== null);
  const sourceRefs = (input.sources ?? [])
    .map((source) => safeAuditText(source.ref))
    .filter((value): value is string => value !== null);
  const sourceKinds = (input.sources ?? [])
    .map((source) => safeAuditText(source.source))
    .filter((value): value is string => value !== null);
  const activationId = safeAuditText(active?.activationId ?? state?.failed?.activationId);
  const activeRevision = safeAuditText(active?.revision);
  const reason = safeAuditText(input.reason ?? state?.failed?.reason);

  await appendAuditEvent({
    workspaceRoot: input.config.workspaceRoot,
    source: "runtime-api",
    action: input.action,
    actor: safeAuditText(input.actor, "unknown") ?? "unknown",
    subject: activationId ?? activeRevision ?? input.action,
    method: "POST",
    routeTemplate: input.routeTemplate,
    outcome: input.outcome,
    statusCode: input.statusCode,
    summary:
      input.outcome === "success"
        ? `Workflow repo ${input.action.replace("workflow.repo.", "")} completed.`
        : `Workflow repo ${input.action.replace("workflow.repo.", "")} failed.`,
    reason,
    relatedRevisionId: activeRevision,
    metadata: {
      activationId,
      activeRevision,
      previousGoodRevision: safeAuditText(state?.previousGood?.revision),
      sourceCount: input.sources?.length ?? (result && "synced" in result ? result.synced.length : 0),
      sourceIds,
      sourceRefs,
      sourceKinds,
      packageCount: active?.packages.length ?? 0,
      diagnostics: diagnostics.map((diagnostic) => ({
        code: safeAuditText(diagnostic.code),
        field: safeAuditText(diagnostic.field),
        packageId: safeAuditText(diagnostic.packageId),
        severity: safeAuditText(diagnostic.severity),
      })),
      historyCount: state?.history.length ?? 0,
    },
  });
}

function parseAuditQuery(searchParams: URLSearchParams): AuditQuery {
  const query: AuditQuery = {};

  for (const key of ["serviceId", "actor", "action", "source", "subjectType", "since", "until", "query", "limit", "cursor"] as const) {
    const value = searchParams.get(key);
    if (value !== null && value.trim()) {
      query[key] = value.trim();
    }
  }

  const outcome = searchParams.get("outcome");
  if (outcome === "success" || outcome === "failure") {
    query.outcome = outcome;
  }

  return query;
}

function parseServiceMetaPatch(input: unknown): {
  patch: { favorite?: boolean; dependencyGraphPosition?: { x: number; y: number } | null };
  actor?: string;
  reason?: string | null;
} {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Service meta patch must be a JSON object.");
  }

  const candidate = input as Record<string, unknown>;
  const patch: { favorite?: boolean; dependencyGraphPosition?: { x: number; y: number } | null } = {};
  if (candidate.actor !== undefined && candidate.actor !== null && typeof candidate.actor !== "string") {
    throw new ApiError("invalid_body", 400, '"actor" must be a string when present.');
  }
  if (candidate.reason !== undefined && candidate.reason !== null && typeof candidate.reason !== "string") {
    throw new ApiError("invalid_body", 400, '"reason" must be a string or null when present.');
  }

  if ("favorite" in candidate) {
    if (typeof candidate.favorite !== "boolean") {
      throw new ApiError("invalid_body", 400, "\"favorite\" must be a boolean.");
    }
    patch.favorite = candidate.favorite;
  }

  if ("dependencyGraphPosition" in candidate) {
    if (candidate.dependencyGraphPosition === null) {
      patch.dependencyGraphPosition = null;
    } else if (
      candidate.dependencyGraphPosition &&
      typeof candidate.dependencyGraphPosition === "object" &&
      !Array.isArray(candidate.dependencyGraphPosition)
    ) {
      const position = candidate.dependencyGraphPosition as Record<string, unknown>;
      if (typeof position.x !== "number" || typeof position.y !== "number") {
        throw new ApiError("invalid_body", 400, "\"dependencyGraphPosition\" must contain numeric x/y values.");
      }
      patch.dependencyGraphPosition = { x: position.x, y: position.y };
    } else {
      throw new ApiError(
        "invalid_body",
        400,
        "\"dependencyGraphPosition\" must be null or an object with numeric x/y values.",
      );
    }
  }

  if (!("favorite" in patch) && !("dependencyGraphPosition" in patch)) {
    throw new ApiError("invalid_body", 400, "Service meta patch must include \"favorite\" and/or \"dependencyGraphPosition\".");
  }

  return {
    patch,
    actor: typeof candidate.actor === "string" ? candidate.actor : undefined,
    reason: typeof candidate.reason === "string" ? candidate.reason : candidate.reason === null ? null : undefined,
  };
}

function parseUpdateCheckBody(input: unknown): { serviceId?: string } {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Update check body must be a JSON object.");
  }

  const candidate = input as Record<string, unknown>;
  if (candidate.serviceId !== undefined && typeof candidate.serviceId !== "string") {
    throw new ApiError("invalid_body", 400, "\"serviceId\" must be a string when present.");
  }

  return {
    serviceId: typeof candidate.serviceId === "string" ? candidate.serviceId : undefined,
  };
}

function parseUpdateInstallBody(input: unknown): { force?: boolean; confirm: boolean } {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Update install body must be a JSON object.");
  }

  const candidate = input as Record<string, unknown>;
  const unknownFields = Object.keys(candidate).filter((key) => key !== "force" && key !== "confirm");
  if (unknownFields.length > 0) {
    throw new ApiError("invalid_body", 400, "Update install body accepts only force and confirm.");
  }
  if (candidate.force !== undefined && typeof candidate.force !== "boolean") {
    throw new ApiError("invalid_body", 400, "\"force\" must be a boolean when present.");
  }
  if (candidate.confirm !== undefined && typeof candidate.confirm !== "boolean") {
    throw new ApiError("invalid_body", 400, '"confirm" must be a boolean when present.');
  }

  return {
    force: typeof candidate.force === "boolean" ? candidate.force : undefined,
    confirm: candidate.confirm === true,
  };
}

function parseLifecycleActionBody(input: unknown): { confirm: boolean } {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Lifecycle action body must be a JSON object.");
  }
  const candidate = input as Record<string, unknown>;
  const unknownFields = Object.keys(candidate).filter((key) => key !== "confirm");
  if (unknownFields.length > 0) {
    throw new ApiError("invalid_body", 400, "Lifecycle action body accepts only the explicit confirmation field.");
  }
  if (candidate.confirm !== undefined && typeof candidate.confirm !== "boolean") {
    throw new ApiError("invalid_body", 400, '"confirm" must be a boolean when present.');
  }
  return { confirm: candidate.confirm === true };
}

const durableLifecycleOperationActions = {
  install: "service_install",
  config: "service_configure",
  start: "service_start",
  stop: "service_stop",
  restart: "service_restart",
  reload: "service_reload",
  update_check: "update_check",
  update_download: "update_download",
} as const satisfies Record<string, McpGuardedActionName>;

const DURABLE_RECONCILIATION_CONTEXT_CONTRACT_VERSION = "service-lasso-durable-reconciliation-context.v1";

/**
 * The reconciler needs a durable comparison value, not a transport credential
 * or a description of the runtime's local topology. Core creates the opaque
 * authority once at its initialization boundary and keeps it under the
 * workspace lifecycle lock, so a restart retains it while a replacement
 * workspace at the same URL receives a distinct authority.
 */
function durableReconciliationBinding(
  authorityId: string,
  kind: "instance" | "workspace" | "actor" | "client",
  authorization: McpHttpAuthorization,
): string {
  const identity = authorization.actor;
  const input = kind === "actor"
    ? `v1\u0000actor\u0000${identity.kind}\u0000${identity.actorId}`
    : kind === "client"
      ? `v1\u0000client\u0000${identity.kind}\u0000${identity.clientId}`
      : `v1\u0000${kind}`;
  return `slrc_${createHmac("sha256", authorityId).update(input, "utf8").digest("hex")}`;
}

async function createDurableReconciliationContextResponse(
  config: Pick<ApiRouteConfig, "reconciliationContextIdentity">,
  authorization: McpHttpAuthorization,
): Promise<{
  contractVersion: typeof DURABLE_RECONCILIATION_CONTEXT_CONTRACT_VERSION;
  context: {
    instanceBinding: string;
    workspaceBinding: string;
    actorBinding: string;
    clientBinding: string;
  };
}> {
  const initialized = await config.reconciliationContextIdentity;
  if (!initialized.ok) {
    if (initialized.error instanceof ReconciliationContextIdentityError) {
      throw new ApiError("reconciliation_context_unavailable", 503, "Durable reconciliation context is unavailable.");
    }
    throw initialized.error;
  }
  const authorityId = initialized.authorityId;
  return {
    contractVersion: DURABLE_RECONCILIATION_CONTEXT_CONTRACT_VERSION,
    context: {
      instanceBinding: durableReconciliationBinding(authorityId, "instance", authorization),
      workspaceBinding: durableReconciliationBinding(authorityId, "workspace", authorization),
      actorBinding: durableReconciliationBinding(authorityId, "actor", authorization),
      clientBinding: durableReconciliationBinding(authorityId, "client", authorization),
    },
  };
}

type DurableLifecycleOperationAction = typeof durableLifecycleOperationActions[keyof typeof durableLifecycleOperationActions];

function parseDurableLifecycleOperationBody(input: unknown): {
  action: DurableLifecycleOperationAction;
  parameters: McpGuardedActionInput;
} {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Durable lifecycle operation body must be a JSON object.");
  }
  const candidate = input as Record<string, unknown>;
  const action = typeof candidate.action === "string" ? durableLifecycleOperationActions[candidate.action as keyof typeof durableLifecycleOperationActions] : undefined;
  if (!action) {
    throw new ApiError("invalid_action", 400, "Durable lifecycle operations support install, config, start, stop, restart, reload, update_check, and update_download.");
  }
  const unknownFields = Object.keys(candidate).filter((key) =>
    key !== "action" && key !== "serviceId" && key !== "execute" && key !== "idempotencyKey" &&
    key !== "confirmationId" && key !== "confirmationPhrase" && key !== "confirmationTtlSeconds"
  );
  if (unknownFields.length > 0) {
    throw new ApiError("invalid_body", 400, "Durable lifecycle operation body contains an unsupported field.");
  }
  return {
    action,
    parameters: {
      serviceId: candidate.serviceId as string | undefined,
      execute: candidate.execute as boolean | undefined,
      idempotencyKey: candidate.idempotencyKey as string | undefined,
      confirmationId: candidate.confirmationId as string | undefined,
      confirmationPhrase: candidate.confirmationPhrase as string | undefined,
      confirmationTtlSeconds: candidate.confirmationTtlSeconds as number | undefined,
    },
  };
}

function durableLifecycleOperationError(error: unknown): ApiError | null {
  const candidate = error && typeof error === "object" ? error as { code?: unknown; message?: unknown } : null;
  if (!candidate || typeof candidate.code !== "string") return null;
  const code = candidate.code;
  const statusCode = code === "authorization_required" ? 401
    : code === "forbidden" || code === "insufficient_profile" || code === "insufficient_scope" || code === "mcp_read_only_mode" ? 403
      : code === "operation_not_found" ? 404
        : code === "idempotency_conflict" || code === "idempotency_in_progress" || code.startsWith("confirmation_") ? 409
          : code === "operation_capacity" ? 429
            : code.endsWith("_unavailable") || code.endsWith("_state_invalid") || code === "mcp_operation_audit_unavailable" || code === "mcp_audit_unavailable" ? 503
              : 400;
  return new ApiError(code, statusCode, typeof candidate.message === "string" ? candidate.message : code);
}

async function authorizeDurableLifecycleOperationRequest(
  request: IncomingMessage,
  response: ServerResponse,
  auth: RuntimeAuthPolicyStatus,
  config: ApiRouteConfig,
  throwPolicyErrors = false,
): Promise<McpHttpAuthorization | null> {
  try {
    const mode = assertMcpTransportEnabled(config.mcpHttpIdentity);
    assertMcpHostAllowed(request, config.mcpHttpIdentity);
    if (mode !== "guarded") throw new McpHttpPolicyError("mcp_read_only_mode", 403);
    const authorization = await authorizeMcpHttpRequest(request, auth, config.mcpHttpIdentity);
    assertMcpRateLimit(config.mcpRateLimiter, authorization, config.mcpHttpIdentity);
    return authorization;
  } catch (error) {
    if (error instanceof McpHttpPolicyError) {
      if (throwPolicyErrors) throw error;
      writeMcpPolicyError(response, error);
      return null;
    }
    throw error;
  }
}

async function authorizeOperatorV2LifecycleRequest(
  request: IncomingMessage,
  response: ServerResponse,
  auth: RuntimeAuthPolicyStatus,
  config: ApiRouteConfig,
  throwPolicyErrors = false,
): Promise<McpHttpAuthorization | null> {
  if (!resolveMcpOAuthConfiguration(config.mcpHttpIdentity).enabled && auth.request.local && auth.actor.authenticated && (auth.actor.kind === "local-root" || auth.actor.kind === "local-token")
      && (!request.headers.authorization || hasPrivateOperatorBearer(request, auth, config))) {
    return {
      actor: {
        kind: auth.actor.kind,
        actorId: auth.actor.actorId ?? "local-operator",
        clientId: "service-lasso-tui",
        scopes: ["service-lasso:read", "service-lasso:lifecycle:write", "service-lasso:config:write", "service-lasso:update:write"],
        permissionProfile: "administrator",
      },
    } as unknown as McpHttpAuthorization;
  }
  return authorizeDurableLifecycleOperationRequest(request, response, auth, config, throwPolicyErrors);
}

async function authorizeOperatorV2RuntimeRequest(
  request: IncomingMessage, response: ServerResponse, auth: RuntimeAuthPolicyStatus, config: ApiRouteConfig,
): Promise<McpHttpAuthorization | null> {
  assertMcpHostAllowed(request, config.mcpHttpIdentity);
  assertMcpOriginAllowed(request, config.mcpHttpIdentity);
  const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
  if (!authorization) return null;
  if (auth.request.local && auth.actor.authenticated &&
      (auth.actor.kind === "local-root" || auth.actor.kind === "local-token") &&
      authorization.actor.kind === auth.actor.kind && authorization.actor.permissionProfile === "administrator" &&
      actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:start") &&
      actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:stop")) {
    return { ...authorization, actor: { ...authorization.actor, scopes: [...new Set([...authorization.actor.scopes, "service-lasso:runtime:admin"])] } };
  }
  return authorization;
}

async function authorizeOperatorV2RecoveryReadRequest(
  request: IncomingMessage, response: ServerResponse, auth: RuntimeAuthPolicyStatus, config: ApiRouteConfig,
): Promise<McpHttpAuthorization | null> {
  assertMcpHostAllowed(request, config.mcpHttpIdentity);
  assertMcpOriginAllowed(request, config.mcpHttpIdentity);
  if (!resolveMcpOAuthConfiguration(config.mcpHttpIdentity).enabled && auth.request.local && auth.actor.authenticated &&
      (auth.actor.kind === "local-root" || auth.actor.kind === "local-token")) {
    return authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
  }
  assertMcpTransportEnabled(config.mcpHttpIdentity);
  const authorization = await authorizeMcpHttpRequest(request, auth, config.mcpHttpIdentity);
  assertMcpRateLimit(config.mcpRateLimiter, authorization, config.mcpHttpIdentity);
  return authorization;
}

function assertOperatorV2DoctorPermission(auth: RuntimeAuthPolicyStatus, authorization: McpHttpAuthorization): void {
  if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:diagnose")) throw new ApiError("permission_denied", 403, "Diagnostic permission is required.");
  if (authorization.actor.kind === "oauth") assertMcpScopes(authorization, ["service-lasso:read", "service-lasso:logs:read"]);
}

function operatorSessionBinding(config: ApiRouteConfig) {
  return {
    workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot),
    generationId: config.runtimeGenerationId ?? "",
  };
}

function hasPrivateOperatorBearer(request: IncomingMessage, auth: RuntimeAuthPolicyStatus, config: ApiRouteConfig): boolean {
  const token = request.headers.authorization?.match(/^Bearer ([A-Za-z0-9_-]{43})$/i)?.[1];
  return Boolean(token && auth.actor.kind === "local-token" && !request.headers[LOCAL_ADMIN_TOKEN_HEADER]
    && verifyLocalTuiSession(operatorSessionBinding(config), token, request));
}

async function authorizeDurableReconciliationContextRequest(
  request: IncomingMessage,
  response: ServerResponse,
  auth: RuntimeAuthPolicyStatus,
  config: ApiRouteConfig,
): Promise<McpHttpAuthorization | null> {
  let authorization: McpHttpAuthorization | undefined;
  try {
    assertMcpTransportEnabled(config.mcpHttpIdentity);
    assertMcpHostAllowed(request, config.mcpHttpIdentity);
    authorization = await authenticateMcpHttpRequest(request, auth, config.mcpHttpIdentity);
    assertMcpScopes(authorization, ["service-lasso:read"]);
    assertMcpRateLimit(config.mcpRateLimiter, authorization, config.mcpHttpIdentity);
    return authorization;
  } catch (error) {
    if (error instanceof McpHttpPolicyError) {
      try {
        await recordMcpAuthorizationAudit(
          config,
          request,
          "failure",
          error.statusCode,
          authorization,
          error.code,
          undefined,
          "/api/operator/v2/reconciliation-context",
        );
      } catch (auditError) {
        writeMcpPolicyError(
          response,
          auditError instanceof McpHttpPolicyError
            ? auditError
            : new McpHttpPolicyError("mcp_audit_unavailable", 503),
        );
        return null;
      }
      writeMcpPolicyError(response, error);
      return null;
    }
    throw error;
  }
}

function parseRuntimeStartupSettingsBody(input: unknown): { autostart: boolean } {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Runtime startup settings body must be a JSON object.");
  }
  const candidate = input as Record<string, unknown>;
  const unknownFields = Object.keys(candidate).filter((key) => key !== "autostart");
  if (unknownFields.length > 0 || typeof candidate.autostart !== "boolean") {
    throw new ApiError("invalid_body", 400, "Runtime startup settings accepts only an autostart boolean.");
  }
  return { autostart: candidate.autostart };
}

function parseServiceConfigSaveBody(input: unknown): { content: string; actor?: string; reason?: string | null } {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Service config save body must be a JSON object.");
  }

  const candidate = input as Record<string, unknown>;
  if (typeof candidate.content !== "string") {
    throw new ApiError("invalid_body", 400, '"content" must be a JSON string.');
  }
  if (candidate.actor !== undefined && candidate.actor !== null && typeof candidate.actor !== "string") {
    throw new ApiError("invalid_body", 400, '"actor" must be a string when present.');
  }
  if (candidate.reason !== undefined && candidate.reason !== null && typeof candidate.reason !== "string") {
    throw new ApiError("invalid_body", 400, '"reason" must be a string or null when present.');
  }

  try {
    const parsed = JSON.parse(candidate.content) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      throw new Error("not_object");
    }
  } catch {
    throw new ApiError("invalid_json", 400, '"content" must be a valid JSON object string.');
  }

  return {
    content: candidate.content,
    actor: typeof candidate.actor === "string" ? candidate.actor : undefined,
    reason: typeof candidate.reason === "string" ? candidate.reason : null,
  };
}

function sha256(content: string): string {
  return createHash("sha256").update(content).digest("hex");
}

async function hashFileContent(filePath: string): Promise<string | null> {
  try {
    return sha256(await readFile(filePath, "utf8"));
  } catch {
    return null;
  }
}

function parseWorkflowCatalogValidateBody(input: unknown): WorkflowCatalogEntry[] {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Workflow package validation body must be a JSON object.");
  }

  const candidate = input as Record<string, unknown>;
  const rawEntries = Array.isArray(candidate.entries)
    ? candidate.entries
    : Array.isArray(candidate.packages)
      ? candidate.packages.map((metadata, index) => ({ metadata, metadataPath: `request.packages[${index}]` }))
      : candidate.metadata
        ? [{ metadata: candidate.metadata, metadataPath: "request.metadata" }]
        : undefined;

  if (!rawEntries) {
    throw new ApiError("invalid_body", 400, "Workflow package validation requires entries, packages, or metadata.");
  }

  return rawEntries.map((entry, index) => {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      throw new ApiError("invalid_body", 400, `Workflow package entry ${index} must be a JSON object.`);
    }
    const record = entry as Record<string, unknown>;
    const metadata = "metadata" in record ? record.metadata : record;
    if (!metadata || typeof metadata !== "object" || Array.isArray(metadata)) {
      throw new ApiError("invalid_body", 400, `Workflow package entry ${index} must include metadata.`);
    }
    return {
      metadata: metadata as WorkflowCatalogEntry["metadata"],
      metadataPath: typeof record.metadataPath === "string" ? record.metadataPath : `request.entries[${index}]`,
    };
  });
}

function parseWorkflowRepoSourcesBody(input: unknown): WorkflowRepoSource[] {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_body", 400, "Workflow repo request body must be a JSON object.");
  }

  const sources = (input as Record<string, unknown>).sources;
  if (!Array.isArray(sources)) {
    throw new ApiError("invalid_body", 400, "Workflow repo request requires a sources array.");
  }

  return sources.map((source, index) => {
    if (!source || typeof source !== "object" || Array.isArray(source)) {
      throw new ApiError("invalid_body", 400, `Workflow repo source ${index} must be a JSON object.`);
    }
    return source as WorkflowRepoSource;
  });
}

function workflowRepoWorkspaceRoot(config: RuntimeConfig): string {
  return path.join(config.workspaceRoot, "workflow-repos");
}

function workflowRepoStatePath(config: RuntimeConfig): string {
  return path.join(workflowRepoWorkspaceRoot(config), "state.json");
}

function resolveLocalWorkflowRepo(repo: string): string {
  if (repo.startsWith("file:")) {
    return fileURLToPath(repo);
  }
  if (path.isAbsolute(repo)) {
    return repo;
  }
  throw new ApiError(
    "unsupported_workflow_repo_source",
    400,
    "Workflow repo HTTP sync currently accepts local absolute paths or file:// sources only.",
  );
}

function countWorkflowPackageSources(packages: Array<{ source: WorkflowPackageSourceKind }>): Record<WorkflowPackageSourceKind, number> {
  return packages.reduce<Record<WorkflowPackageSourceKind, number>>(
    (counts, workflowPackage) => {
      counts[workflowPackage.source] += 1;
      return counts;
    },
    { official: 0, custom: 0 },
  );
}

function firstHeader(value: string | string[] | undefined): string | undefined {
  if (Array.isArray(value)) return value[0];
  return value;
}

function isTrustedChatBridgeRequest(request: IncomingMessage): boolean {
  const expected = process.env.SERVICE_LASSO_CHAT_BRIDGE_TOKEN;
  const provided = firstHeader(request.headers["x-service-lasso-chat-bridge-token"]);
  if (!expected || !provided) {
    return false;
  }

  const expectedBuffer = Buffer.from(expected, "utf8");
  const providedBuffer = Buffer.from(provided, "utf8");
  return expectedBuffer.length === providedBuffer.length && timingSafeEqual(expectedBuffer, providedBuffer);
}

function isSetupTokenAccepted(provided: string | undefined): boolean {
  const expected = process.env.SERVICE_LASSO_SETUP_TOKEN;
  if (!expected || !provided) {
    return false;
  }

  const expectedBuffer = Buffer.from(expected, "utf8");
  const providedBuffer = Buffer.from(provided, "utf8");
  return expectedBuffer.length === providedBuffer.length && timingSafeEqual(expectedBuffer, providedBuffer);
}

function getSetupBootstrapToken(request: IncomingMessage, body: unknown): string | undefined {
  const headerToken = firstHeader(request.headers["x-service-lasso-setup-token"]);
  if (headerToken) {
    return headerToken;
  }

  if (!body || typeof body !== "object" || Array.isArray(body)) {
    return undefined;
  }

  const token = (body as Record<string, unknown>).setupToken;
  return typeof token === "string" ? token : undefined;
}

function parseEntitlements(request: IncomingMessage): PlatformEntitlement[] {
  const header = firstHeader(request.headers["x-service-lasso-entitlements"]);
  if (header === undefined) {
    return ["workspace:read", "secrets-broker-source:use", "secrets-broker:resolve", "workflow:run"];
  }

  return header
    .split(",")
    .map((entry) => entry.trim())
    .filter(Boolean) as PlatformEntitlement[];
}

function createWorkflowPlatformContext(request: IncomingMessage, workspaceId: string): PlatformRequestContext {
  const contextWorkspaceId = firstHeader(request.headers["x-service-lasso-workspace-id"]) ?? workspaceId;
  const instanceId = firstHeader(request.headers["x-service-lasso-instance-id"]) ?? "inst_local_demo";
  const userId = firstHeader(request.headers["x-service-lasso-user-id"]) ?? "usr_01hzy9operator";
  const linkedIdentityId = firstHeader(request.headers["x-service-lasso-linked-identity-id"]) ?? "lid_zitadel_operator";

  return {
    userId,
    workspaceId: contextWorkspaceId,
    instanceId,
    linkedIdentityId,
    entitlements: parseEntitlements(request),
    roleNames: ["operator"],
    actor: {
      kind: "user",
      id: userId,
      displayName: "Operator Example",
    },
    authMethod: "zitadel-session",
    audit: {
      actorKind: "user",
      actorId: userId,
      workspaceId: contextWorkspaceId,
      instanceId,
      linkedIdentityId,
      authMethod: "zitadel-session",
    },
  };
}

function workflowFacadeStatusCode(code: WorkflowFacadeErrorCode): number {
  if (code === "workflow-not-found" || code === "run-not-found") return 404;
  if (code === "invalid-transition") return 409;
  return 403;
}

function throwWorkflowFacadeError(result: { ok: false; error: { code: WorkflowFacadeErrorCode; message: string } }): never {
  throw new ApiError(result.error.code, workflowFacadeStatusCode(result.error.code), result.error.message);
}

function upsertWorkflowRun(state: WorkflowRunFacadeState, run: WorkflowFacadeRun): void {
  const index = state.runs.findIndex((candidate) => candidate.facadeRunId === run.facadeRunId);
  if (index === -1) {
    state.runs.push(run);
    return;
  }

  state.runs[index] = run;
}

async function parseStartWorkflowRunInput(request: IncomingMessage): Promise<Record<string, unknown> | undefined> {
  const body = await readJsonBody(request);
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    throw new ApiError("invalid_request", 400, "Workflow run start body must be a JSON object.");
  }

  const input = (body as { input?: unknown }).input;
  if (input === undefined) return undefined;
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    throw new ApiError("invalid_request", 400, "Workflow run input must be an object when provided.");
  }

  return input as Record<string, unknown>;
}

async function loadRuntimeModel(servicesRoot: string) {
  const discovered = await discoverServices(servicesRoot);
  const registry = createServiceRegistry(discovered);
  const graph = new DependencyGraph(registry);

  return {
    servicesRoot,
    discovered,
    registry,
    graph,
  };
}

type RuntimeModel = Awaited<ReturnType<typeof loadRuntimeModel>>;

function isUsablePort(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value > 0 && value <= 65535;
}

async function materializeRuntimeEndpointAllocation(
  runtimeModel: RuntimeModel,
  workspaceRoot: string,
  allocationPlan: RuntimeEndpointAllocationPlan,
  transaction?: StartupTransactionContext,
): Promise<void> {
  await executeEndpointCutover({
    graph: runtimeModel.graph,
    registry: runtimeModel.registry,
    services: runtimeModel.discovered,
    workspaceRoot,
    allocationPlan,
    transaction,
  });
}

function resolveReadyProviderForResponse(
  service: DiscoveredService,
  registry: ReturnType<typeof createServiceRegistry>,
) {
  try {
    return resolveProviderExecution(service, registry);
  } catch (error) {
    if (error instanceof ProviderNotReadyError) {
      return undefined;
    }
    throw error;
  }
}

async function createServiceSummary(
  service: Awaited<ReturnType<typeof loadRuntimeModel>>["discovered"][number],
  graph: DependencyGraph,
  registry: Awaited<ReturnType<typeof loadRuntimeModel>>["registry"],
  sharedGlobalEnv: Record<string, string>,
): Promise<ServiceSummary> {
  const dependencySummary = graph.getServiceDependencies(service.manifest.id);
  const lifecycle = getLifecycleState(service.manifest.id);
  const resolvedPorts = Object.keys(lifecycle.runtime.ports).length > 0 ? lifecycle.runtime.ports : service.manifest.ports ?? {};
  const health = await evaluateServiceHealth(service.manifest, lifecycle, service.serviceRoot, service, sharedGlobalEnv);
  const healthHistory = await readServiceHealthHistory(service);
  const runtimeLogs = getServiceRuntimeLogPaths(service.serviceRoot);
  const variables = buildServiceVariables(service, sharedGlobalEnv, resolvedPorts);
  const network = buildServiceNetwork(service, sharedGlobalEnv, resolvedPorts);
  const provider = resolveReadyProviderForResponse(service, registry);
  const updates = await readServiceUpdateState(service);
  const recovery = await readServiceRecoveryHistory(service);

  return {
    id: service.manifest.id,
    name: service.manifest.name,
    description: service.manifest.description,
    status: "discovered",
    source: "manifest",
    manifestPath: service.manifestPath,
    serviceRoot: service.serviceRoot,
    enabled: service.manifest.enabled !== false,
    version: service.manifest.version,
    dependencies: dependencySummary.dependencies,
    dependents: dependencySummary.dependents,
    providerCapabilities: service.manifest.provides,
    providerRequirements: dependencySummary.providerRequirements,
    lifecycle,
    health,
    healthHistory,
    updates,
    recovery,
    catalogProvenance: service.catalogProvenance,
    statePaths: getServiceStatePaths(service.serviceRoot),
    provider,
    routeMetadata: buildEffectiveRouteMetadata(service, resolvedPorts),
    compatibility: buildServiceCompatibilityReport(service, registry, { updateState: updates }),
    operator: {
      logPath: lifecycle.runtime.logs.logPath ?? runtimeLogs.logPath,
      variableCount: variables.variables.length,
      endpointCount: network.endpoints.length,
    },
  };
}

function createServiceDetailResponse(service: ServiceSummary): ServiceDetailResponse {
  return {
    service,
  };
}

type LifecycleExecutionContext =
  | { kind: "authenticated-request"; actor: PermissionActor; confirmed: boolean }
  // This marker is constructed only by the confirmation executor after its
  // actor, expiry, plan, and capability revalidation. It is deliberately not
  // a representation of any caller-supplied request body.
  | { kind: "confirmed-operator-stop" };

async function executeLifecycleAction(
  action: string,
  service: RuntimeModel["discovered"][number],
  registry: RuntimeModel["registry"],
  workspaceRoot?: string,
  allocationPlan?: RuntimeEndpointAllocationPlan,
  runtimeGenerationId?: string | null,
  runtimeInstanceId?: string | null,
  requestContext?: LifecycleExecutionContext,
  allowedMutationServiceIds?: ReadonlySet<string>,
  expectedArtifactRevision?: string,
  expectedArtifactRevisionsByService?: Readonly<Record<string, string>>,
  expectedDefinitionRevision?: string,
  expectedDefinitionRevisionsByService?: Readonly<Record<string, string>>,
  expectedTemplateDigests?: Readonly<Record<string, string>>,
  expectedTemplateDigestsByService?: Readonly<Record<string, Readonly<Record<string, string>>>>,
  expectedExecutableRevision?: string,
  expectedExecutableRevisionsByService?: Readonly<Record<string, string>>,
  expectedExecutableFiles?: readonly ExecutableInputFileDigest[],
  expectedExecutableFilesByService?: Readonly<Record<string, readonly ExecutableInputFileDigest[]>>,
  expectedStopExecutableBinding?: ServiceStopExecutableMutationBinding,
  expectedDoctorExecutableBindings?: Readonly<Record<string, ServiceExecutableMutationBinding>>,
): Promise<LifecycleActionResponse> {
  if (
    expectedDefinitionRevision &&
    await buildServiceMutationDefinitionRevision(service) !== expectedDefinitionRevision
  ) {
    throw new LifecycleStateError(
      `Cannot mutate service "${service.manifest.id}" because its manifest-owned execution definition changed after guarded preflight.`,
    );
  }
  const plannedPorts = allocationPlan ? servicePortsFromEndpointAllocation(allocationPlan)[service.manifest.id] : undefined;
  const allocationOptions = {
    workspaceRoot,
    runtimeGenerationId,
    runtimeInstanceId,
    plannedPorts,
    allocationRevision: allocationPlan?.allocationId,
    expectedArtifactRevision,
    expectedDefinitionRevision,
    expectedTemplateDigests,
    expectedExecutableRevision,
    expectedExecutableFiles,
    expectedStopExecutableBinding,
    expectedDoctorExecutableBindings,
    // Only an authenticated HTTP request or a confirmation executor's
    // revalidated stop capability may begin a new inspection episode. Internal
    // shutdown, monitor, and finalizer calls keep their current episode.
    newWindowsInspectionEpisode: action === "stop" && requestContext !== undefined,
  };
  const result = await (async () => {
    switch (action) {
      case "install":
        return await installService(service, registry, allocationOptions);
      case "config":
        return await configService(service, registry, allocationOptions);
      case "start":
        return await executePreparedServiceStart(
          service,
          registry,
          workspaceRoot,
          allocationPlan,
          runtimeGenerationId,
          runtimeInstanceId,
          allowedMutationServiceIds,
          expectedArtifactRevisionsByService,
          expectedDefinitionRevisionsByService,
          expectedTemplateDigestsByService,
          expectedExecutableRevisionsByService,
          expectedExecutableFilesByService,
        );
      case "stop":
        return await stopService(service, allocationOptions);
      case "restart":
        return await restartService(service, registry, allocationOptions);
      case "reload": {
        if (requestContext?.kind !== "authenticated-request") {
          throw new ApiError("actor_required", 401, "Reload requires an authenticated runtime actor.");
        }
        if (!service.manifest.actions?.reload) {
          throw new ApiError(
            "reload_action_not_declared",
            409,
            `Service "${service.manifest.id}" does not declare a reload action.`,
          );
        }
        const reload = await runServiceAction(
          service,
          registry,
          "reload",
          {
            source: "manual",
            actor: requestContext.actor,
            confirm: requestContext.confirmed,
          },
          allocationOptions,
        );
        const current = getLifecycleState(service.manifest.id);
        const state = setLifecycleState(service.manifest.id, {
          ...current,
          lastAction: "reload",
          actionHistory: [...current.actionHistory, "reload"],
        });
        return {
          action: "reload",
          serviceId: service.manifest.id,
          ok: reload.ok,
          state,
          message: reload.message,
        } satisfies LifecycleActionResult;
      }
      default:
        throw new ApiError("invalid_action", 400, `Unknown lifecycle action: ${action}`);
    }
  })();

  return await buildLifecycleActionResponse(service, registry, result, workspaceRoot);
}

async function executePreparedServiceStart(
  service: RuntimeModel["discovered"][number],
  registry: RuntimeModel["registry"],
  workspaceRoot?: string,
  allocationPlan?: RuntimeEndpointAllocationPlan,
  runtimeGenerationId?: string | null,
  runtimeInstanceId?: string | null,
  allowedMutationServiceIds?: ReadonlySet<string>,
  expectedArtifactRevisionsByService?: Readonly<Record<string, string>>,
  expectedDefinitionRevisionsByService?: Readonly<Record<string, string>>,
  expectedTemplateDigestsByService?: Readonly<Record<string, Readonly<Record<string, string>>>>,
  expectedExecutableRevisionsByService?: Readonly<Record<string, string>>,
  expectedExecutableFilesByService?: Readonly<Record<string, readonly ExecutableInputFileDigest[]>>,
): Promise<Awaited<ReturnType<typeof startService>>> {
  const prepared = await prepareAndStartService(service, registry, {
    workspaceRoot,
    runtimeGenerationId,
    runtimeInstanceId,
    allocationRevision: allocationPlan?.allocationId,
    plannedPortsByService: allocationPlan ? servicePortsFromEndpointAllocation(allocationPlan) : undefined,
    allowedMutationServiceIds,
    expectedArtifactRevisionsByService,
    expectedDefinitionRevisionsByService,
    expectedTemplateDigestsByService,
    expectedExecutableRevisionsByService,
    expectedExecutableFilesByService,
  });

  if (prepared.result) {
    return prepared.result;
  }

  if (prepared.skippedReason === "provider_role") {
    return {
      action: "start",
      serviceId: service.manifest.id,
      ok: true,
      state: prepared.state,
      message: `Prepared provider-role service "${service.manifest.id}"; no managed daemon process is required.`,
    };
  }

  throw new LifecycleStateError(formatPreparedStartSkipMessage(service.manifest.id, prepared.skippedReason));
}

function formatPreparedStartSkipMessage(serviceId: string, reason: PreparedStartSkipReason | null): string {
  if (reason === "already_running") {
    return `Cannot start service "${serviceId}" because it is already running.`;
  }

  if (reason === "not_startable") {
    return `Cannot start service "${serviceId}" because no executable is configured.`;
  }

  return `Cannot start service "${serviceId}".`;
}

async function buildLifecycleActionResponse(
  service: RuntimeModel["discovered"][number],
  registry: RuntimeModel["registry"],
  result: Awaited<ReturnType<typeof installService>>,
  workspaceRoot?: string,
): Promise<LifecycleActionResponse> {
  const latestState = getLifecycleState(service.manifest.id);
  const persisted = await writeServiceState(service, latestState);
  const sharedGlobalEnv = collectRuntimeGlobalEnv(registry.list());
  const health = await evaluateServiceHealth(
    service.manifest,
    latestState,
    service.serviceRoot,
    service,
    sharedGlobalEnv,
  );
  const healthTransition = await recordServiceHealthTransitionResult(service, health);
  const provider = resolveReadyProviderForResponse(service, registry);
  if (workspaceRoot) {
    await emitInboxForLifecycleAction(workspaceRoot, {
      serviceId: service.manifest.id,
      action: result.action,
      ok: result.ok,
      running: latestState.running,
      health,
      healthTransition,
      observedAt: latestState.runtime.finishedAt ?? latestState.runtime.startedAt ?? undefined,
    });
  }

  return {
    action: result.action,
    serviceId: result.serviceId,
    ok: result.ok,
    message: result.message,
    state: result.state,
    health,
    healthHistory: healthTransition.history,
    statePaths: persisted.paths,
    provider,
  };
}

interface BaselineContinuationResponse {
  action: "startAll";
  ok: boolean;
  results: { serviceId: string; ok: boolean }[];
  skipped: { serviceId: string; reason: "already_running" | "not_installed" | "not_configured" | "dependency_not_ready" }[];
}

/** Resume selected daemons without repeating baseline materialization or setup. */
export async function continuePreparedBaselineServices(
  runtimeModel: RuntimeModel,
  selectedServiceIds: ReadonlySet<string>,
  options: {
    workspaceRoot: string;
    runtimeGenerationId?: string | null;
    runtimeInstanceId?: string | null;
    endpointAllocationPlan?: RuntimeEndpointAllocationPlan;
  },
): Promise<BaselineContinuationResponse> {
  const results: BaselineContinuationResponse["results"] = [];
  let failed = false;
  const skipped: BaselineContinuationResponse["skipped"] = [];
  const { workspaceRoot, runtimeGenerationId, runtimeInstanceId } = options;
  const plannedPortsByService = options.endpointAllocationPlan
    ? servicePortsFromEndpointAllocation(options.endpointAllocationPlan) : undefined;
  for (const serviceId of runtimeModel.graph.getGlobalStartupOrder()) {
    if (!selectedServiceIds.has(serviceId)) continue;
    const service = runtimeModel.registry.getById(serviceId);
    if (!service || service.manifest.enabled === false || isProviderRole(service.manifest)
      || !serviceArtifactSupportsHostPlatform(service)) continue;
    const lifecycle = getLifecycleState(serviceId);
    if (!shouldStartService(service, lifecycle)) continue;
    if (!lifecycle.installed || !lifecycle.configured || lifecycle.running) {
      skipped.push({ serviceId, reason: lifecycle.running ? "already_running"
        : !lifecycle.installed ? "not_installed" : "not_configured" });
      continue;
    }
    const blockedDependency = runtimeModel.graph.getStartupOrder(serviceId).some((dependencyId) => {
      const dependency = runtimeModel.registry.getById(dependencyId);
      const state = getLifecycleState(dependencyId);
      return !dependency || !state.installed || !state.configured
        || (!isProviderRole(dependency.manifest) && !state.running);
    });
    if (blockedDependency) {
      skipped.push({ serviceId, reason: "dependency_not_ready" });
      continue;
    }
    try {
      const result = await startService(service, runtimeModel.registry, {
        workspaceRoot, runtimeGenerationId, runtimeInstanceId,
        allocationRevision: options.endpointAllocationPlan?.allocationId,
        plannedPorts: plannedPortsByService?.[serviceId],
      });
      await writeServiceState(service, result.state);
      results.push({ serviceId, ok: result.ok });
    } catch {
      // Failures already recorded by the lifecycle remain available to Admin.
      // Do not include arbitrary exception text or invalidate onboarding.
      failed = true;
      results.push({ serviceId, ok: false });
      await writeServiceState(service, getLifecycleState(serviceId)).catch(() => undefined);
    }
  }
  return { action: "startAll", ok: !failed && results.every((result) => result.ok)
    && !skipped.some((entry) => entry.reason !== "already_running"), results, skipped };
}

async function executeRuntimeOrchestrationAction(
  action: "startAll" | "stopAll" | "autostart" | "reload",
  runtimeModel: RuntimeModel,
  workspaceRoot?: string,
  allocationPlan?: RuntimeEndpointAllocationPlan,
  runtimeGenerationId?: string | null,
  runtimeInstanceId?: string | null,
  onServiceStarted?: (service: DiscoveredService) => Promise<void>,
  onServiceStarting?: (service: DiscoveredService) => Promise<void>,
  materializationHooksFor?: (
    service: DiscoveredService,
    kind: StartupMaterializationKind,
  ) => MaterializationWriteHooks,
  artifactAcquisitionHooksFor?: (service: DiscoveredService) => StartupArtifactAcquisitionHooks,
  setupTransactionHooks?: SetupTransactionHooks,
  allowedMutationServiceIds?: ReadonlySet<string>,
  expectedArtifactRevisionsByService?: Readonly<Record<string, string>>,
  expectedDefinitionRevisionsByService?: Readonly<Record<string, string>>,
  expectedTemplateDigestsByService?: Readonly<Record<string, Readonly<Record<string, string>>>>,
  expectedExecutableRevisionsByService?: Readonly<Record<string, string>>,
  expectedExecutableFilesByService?: Readonly<Record<string, readonly ExecutableInputFileDigest[]>>,
  expectedStopExecutableBindingsByService?: Readonly<Record<string, ServiceStopExecutableMutationBinding>>,
): Promise<RuntimeOrchestrationResponse> {
  const plannedPortsByService = allocationPlan ? servicePortsFromEndpointAllocation(allocationPlan) : undefined;
  const preparedStartOptions = {
    workspaceRoot,
    runtimeGenerationId,
    runtimeInstanceId,
    allocationRevision: allocationPlan?.allocationId,
    plannedPortsByService,
    allowedMutationServiceIds,
    expectedArtifactRevisionsByService,
    expectedDefinitionRevisionsByService,
    expectedTemplateDigestsByService,
    expectedExecutableRevisionsByService,
    expectedExecutableFilesByService,
    materializationHooksFor,
    artifactAcquisitionHooksFor,
    setupTransactionHooks,
    onServiceStarting: async (service: DiscoveredService) => {
      await onServiceStarting?.(service);
    },
    onServiceStarted: async (service: DiscoveredService) => {
      await onServiceStarted?.(service);
    },
  };
  if (action === "reload") {
    const stopped: LifecycleActionResponse[] = [];
    const skipped: RuntimeOrchestrationResponse["skipped"] = [];
    const runningServiceIds = runtimeModel.graph
      .getGlobalShutdownOrder()
      .filter((serviceId) => getLifecycleState(serviceId).running);

    for (const serviceId of runningServiceIds) {
      const service = runtimeModel.registry.getById(serviceId);

      if (!service) {
        continue;
      }

      const result = await stopService(service);
      stopped.push(await buildLifecycleActionResponse(service, runtimeModel.registry, result, workspaceRoot));
    }

    const reloadedModel = await loadRuntimeModel(runtimeModel.servicesRoot);
    const runningServiceIdSet = new Set(runningServiceIds);
    const results: LifecycleActionResponse[] = [];

    for (const serviceId of reloadedModel.graph.getGlobalStartupOrder()) {
      if (!runningServiceIdSet.has(serviceId)) {
        continue;
      }

      const service = reloadedModel.registry.getById(serviceId);
      if (!service) {
        skipped.push({ serviceId, reason: "missing_after_reload" });
        continue;
      }

      if (service.manifest.enabled === false) {
        skipped.push({ serviceId, reason: "disabled_after_reload" });
        continue;
      }

      const lifecycle = getLifecycleState(serviceId);
      if (!lifecycle.installed) {
        skipped.push({ serviceId, reason: "not_installed" });
        continue;
      }

      if (!lifecycle.configured) {
        skipped.push({ serviceId, reason: "not_configured" });
        continue;
      }

      if (lifecycle.running) {
        skipped.push({ serviceId, reason: "already_running" });
        continue;
      }

      const result = await startService(service, reloadedModel.registry, {
        workspaceRoot,
        runtimeGenerationId,
        runtimeInstanceId,
        allocationRevision: allocationPlan?.allocationId,
        plannedPorts: plannedPortsByService?.[serviceId],
      });
      results.push(await buildLifecycleActionResponse(service, reloadedModel.registry, result, workspaceRoot));
    }

    return {
      action,
      ok: true,
      results,
      stopped,
      skipped,
    };
  }

  const orderedServiceIds =
    action === "stopAll"
      ? runtimeModel.graph.getGlobalShutdownOrder()
      : runtimeModel.graph.getGlobalStartupOrder();
  const results: LifecycleActionResponse[] = [];
  const skipped: RuntimeOrchestrationResponse["skipped"] = [];

  for (const serviceId of orderedServiceIds) {
    const service = runtimeModel.registry.getById(serviceId);

    if (!service) {
      observeFixtureStartupPath("selection", "not_selected", serviceId);
      observeFixtureStartupPath("action", "skip", serviceId);
      observeFixtureStartupPath("outcome", "skipped", serviceId);
      continue;
    }

    if (service.manifest.enabled === false && !isProviderRole(service.manifest)) {
      observeFixtureStartupPath("selection", "disabled", serviceId);
      observeFixtureStartupPath("action", "skip", serviceId);
      observeFixtureStartupPath("outcome", "skipped", serviceId);
      continue;
    }

    const lifecycle = getLifecycleState(serviceId);

    if (action !== "stopAll") {
      if (action === "autostart" && service.manifest.autostart !== true) {
        observeFixtureStartupPath("selection", "not_selected", serviceId);
        observeFixtureStartupPath("action", "skip", serviceId);
        observeFixtureStartupPath("outcome", "skipped", serviceId);
        skipped.push({ serviceId, reason: "autostart_disabled" });
        continue;
      }

      if (lifecycle.running) {
        observeFixtureStartupPath("selection", "already_running", serviceId);
        observeFixtureStartupPath("action", "skip", serviceId);
        observeFixtureStartupPath("outcome", "skipped", serviceId);
        skipped.push({ serviceId, reason: "already_running" });
        continue;
      }

      observeFixtureStartupPath("selection", "selected", serviceId);
      const prepared = await prepareAndStartService(service, runtimeModel.registry, preparedStartOptions);
      if (prepared.result) {
        results.push(await buildLifecycleActionResponse(service, runtimeModel.registry, prepared.result, workspaceRoot));
        if (onServiceStarted && !prepared.result.ok) {
          throw new LifecycleStateError(
            `Transactional startup failed for service "${serviceId}": ${prepared.result.message}`,
          );
        }
      } else {
        skipped.push({ serviceId, reason: prepared.skippedReason ?? "not_started" });
      }
      continue;
    }

    if (!lifecycle.running) {
      skipped.push({ serviceId, reason: "not_running" });
      continue;
    }

    if (allowedMutationServiceIds && !allowedMutationServiceIds.has(serviceId)) {
      throw new LifecycleStateError(
        `Cannot mutate service "${serviceId}" because it was not part of the approved runtime plan.`,
      );
    }

    const result = await stopService(service, {
      expectedStopExecutableBinding: expectedStopExecutableBindingsByService?.[serviceId],
    });
    results.push(await buildLifecycleActionResponse(service, runtimeModel.registry, result, workspaceRoot));
  }

  return {
    action,
    ok: true,
    results,
    skipped,
  };
}

// Start resolves required broker refs from a running Secrets Broker and fails
// closed ("required broker refs are unresolved (...:degraded)") when it cannot
// reach one. Report that as a start blocker up front so lifecycle availability
// and preview do not advertise a start that is certain to be refused.
function requiredBrokerRefsWithoutRunningBroker(service: DiscoveredService): string | null {
  const broker = service.manifest.broker;
  if (!broker?.enabled || service.manifest.id === SECRETSBROKER_SERVICE_ID) return null;
  const required = [
    ...(broker.imports ?? []).filter((entry) => entry.required === true).map((entry) => entry.ref),
    ...(broker.exports ?? []).filter((entry) => entry.required === true).map((entry) => entry.ref),
  ];
  if (required.length === 0) return null;
  if (getLifecycleState(SECRETSBROKER_SERVICE_ID).running) return null;
  return `requires a running ${SECRETSBROKER_SERVICE_ID} to resolve required broker refs (${[...new Set(required)].sort().join(", ")}); complete setup bootstrap or start ${SECRETSBROKER_SERVICE_ID} first`;
}

function permissionActorFromMcpAuthorization(authorization: McpHttpAuthorization | undefined): PermissionActor {
  if (!authorization) throw new ApiError("actor_required", 401, "Reload requires an authenticated runtime actor.");
  return {
    type: authorization.actor.kind === "oauth" ? "zitadel-user" : authorization.actor.kind,
    id: authorization.actor.actorId,
    permissions: authorization.actor.kind === "oauth" ? [...authorization.actor.scopes] : ["*"],
  };
}

/** Binds an operator/v2 declared-action plan to the exact definition it previewed (#2128). */
function declaredActionPlanRevision(definitionRevision: string, declaredActionId: string, definition: unknown): string {
  return `declared-action-${createHash("sha256").update(JSON.stringify({ definitionRevision, declaredActionId, definition })).digest("hex")}`;
}

function createMcpGuardedActionFacade(
  runtimeModel: RuntimeModel,
  config: RuntimeConfig & {
    endpointAllocationPlan?: RuntimeEndpointAllocationPlan;
    runtimeGenerationId?: string | null;
    operatorProjectionInstanceId?: string;
  },
): McpGuardedActionFacade {
  const serviceFor = (parameters: McpGuardedActionParameters): DiscoveredService => {
    const service = parameters.serviceId ? runtimeModel.registry.getById(parameters.serviceId) : undefined;
    if (!service) throw new ApiError("service_not_found", 404, "The requested service is not available.");
    return service;
  };

  const dependencyClosureTargets = (serviceId: string): string[] => {
    const selected = new Set<string>();
    const visit = (candidateId: string): void => {
      if (selected.has(candidateId)) return;
      selected.add(candidateId);
      for (const dependencyId of runtimeModel.graph.getServiceDependencies(candidateId).dependencies) visit(dependencyId);
    };
    visit(serviceId);
    return runtimeModel.graph.getGlobalStartupOrder().filter((candidateId) => selected.has(candidateId));
  };

  const dependencyStartTargets = (serviceId: string): string[] => {
    return dependencyClosureTargets(serviceId).filter((candidateId) => !getLifecycleState(candidateId).running);
  };

  const plannedPortEffects = (serviceId: string): string[] => {
    if (!config.endpointAllocationPlan) return [];
    return config.endpointAllocationPlan.endpoints
      .filter((endpoint) => endpoint.ownerType === "service" && endpoint.ownerId === serviceId)
      .sort((left, right) => left.endpointId.localeCompare(right.endpointId))
      .map((endpoint) => `reserve endpoint ${endpoint.endpointId}=${endpoint.port} for ${serviceId}`);
  };

  const updateInstallSubprocessEffects = (
    service: DiscoveredService,
    binding: Awaited<ReturnType<typeof buildUpdateInstallCandidateBinding>>,
    force: boolean,
  ): string[] => {
    const serviceId = service.manifest.id;
    const effects: string[] = [];
    if (!force && getLifecycleState(serviceId).running && binding.stopBinding.override) {
      effects.push(`run manifest-owned stop override for ${serviceId}`);
    }
    for (const phase of ["preUpgrade", "postUpgrade", "rollback", "onFailure"] as const) {
      const steps = service.manifest.hooks?.[phase] ?? [];
      if (steps.length === 0) continue;
      const prefix = phase === "rollback" || phase === "onFailure" ? "may run" : "run";
      const suffix = phase === "rollback" || phase === "onFailure" ? " after an install failure" : "";
      effects.push(`${prefix} ${steps.length} manifest-owned ${phase} hook step${steps.length === 1 ? "" : "s"} for ${serviceId}${suffix}`);
    }
    return effects;
  };

  const dryRunEffects = (steps: ReturnType<typeof buildRuntimeOrchestrationDryRunPlan>["steps"]): string[] =>
    steps.flatMap((step) => [
      `${step.action} ${step.serviceId}`,
      ...step.prerequisites.map((prerequisite) => `${step.serviceId} prerequisite ${prerequisite}`),
      ...step.expectedStateChanges.map((change) => `${step.serviceId} ${change}`),
      ...(step.action === "start" ? plannedPortEffects(step.serviceId) : []),
    ]);

  const buildStartArtifactBindings = async (
    serviceIds: string[],
    executableScope: "runtime" | "targets" = "runtime",
  ): Promise<{
    revisions: Record<string, string>;
    definitionRevisions: Record<string, string>;
    templateDigestsByService: Record<string, Readonly<Record<string, string>>>;
    executableRevisionsByService: Record<string, string>;
    executableFilesByService: Record<string, readonly ExecutableInputFileDigest[]>;
    effects: string[];
    blockers: string[];
    revision: string;
  }> => {
    const revisions: Record<string, string> = {};
    const definitionRevisions: Record<string, string> = {};
    const templateDigestsByService: Record<string, Readonly<Record<string, string>>> = {};
    const executableRevisionsByService: Record<string, string> = {};
    const executableFilesByService: Record<string, readonly ExecutableInputFileDigest[]> = {};
    const effects: string[] = [];
    const blockers: string[] = [];
    for (const serviceId of [...new Set(serviceIds)].sort()) {
      const service = runtimeModel.registry.getById(serviceId);
      if (!service) {
        blockers.push(`${serviceId} install candidate service missing`);
        continue;
      }
      const definitionBinding = await buildServiceMutationDefinitionBinding(service);
      definitionRevisions[serviceId] = definitionBinding.revision;
      templateDigestsByService[serviceId] = definitionBinding.templateDigests;
      const brokerBlocker = requiredBrokerRefsWithoutRunningBroker(service);
      if (brokerBlocker) blockers.push(`${serviceId} ${brokerBlocker}`);
      const installedState = getLifecycleState(serviceId);
      if (installedState.installed) {
        const installedArtifact = installedState.installArtifacts.artifact;
        const architectureMismatch = await artifactCommandArchitectureMismatch(
          installedArtifact?.extractedPath,
          installedArtifact?.command,
        );
        if (architectureMismatch) blockers.push(`${serviceId} installed ${architectureMismatch}`);
        continue;
      }
      const binding = await buildInstallArtifactCandidateBinding(service);
      if (!binding.executable) {
        blockers.push(`${serviceId} ${binding.reason ?? "install artifact blocked"}`);
        continue;
      }
      revisions[serviceId] = binding.revision;
      effects.push(...binding.effects);
    }
    const allExecutableBindings = await runtimeExecutableBindings(
      executableScope === "targets" ? serviceIds : undefined,
    );
    const allExecutableRevisions = Object.fromEntries(
      Object.entries(allExecutableBindings).map(([serviceId, binding]) => [serviceId, binding.revision]),
    );
    for (const serviceId of [...new Set(serviceIds)].sort()) {
      if (allExecutableBindings[serviceId]) {
        executableFilesByService[serviceId] = allExecutableBindings[serviceId].files;
      }
      if (getLifecycleState(serviceId).installed && allExecutableRevisions[serviceId]) {
        executableRevisionsByService[serviceId] = allExecutableRevisions[serviceId];
      }
    }
    const revision = `service-start-${createHash("sha256").update(JSON.stringify({
      allocationId: config.endpointAllocationPlan?.allocationId ?? null,
      targets: [...new Set(serviceIds)].sort(),
      artifactRevisions: revisions,
      definitionRevisions,
      executableRevisions: allExecutableRevisions,
    })).digest("hex")}`;
    return {
      revisions,
      definitionRevisions,
      templateDigestsByService,
      executableRevisionsByService,
      executableFilesByService,
      effects,
      blockers,
      revision,
    };
  };

  const stableStartContextRevision = async (serviceIds: string[]): Promise<string> => {
    const targets = [...new Set(serviceIds)].sort();
    const executableBindings = await runtimeExecutableBindings();
    const bindings = await Promise.all(targets.map(async (serviceId) => {
      const service = runtimeModel.registry.getById(serviceId);
      if (!service) return [serviceId, "missing"] as const;
      const definition = await buildServiceMutationDefinitionRevision(service);
      return [serviceId, {
        definition,
      }] as const;
    }));
    return `service-start-context-${createHash("sha256").update(JSON.stringify({
      allocationId: config.endpointAllocationPlan?.allocationId ?? null,
      bindings,
      executableFiles: Object.fromEntries(targets.map((serviceId) => [
        serviceId,
        executableBindings[serviceId]?.files.map((file) => ({ sha256: file.sha256, size: file.size })) ?? [],
      ])),
    })).digest("hex")}`;
  };

  const resultingState = (serviceIds: string[]) => [...new Set(serviceIds)]
    .filter((serviceId) => runtimeModel.registry.getById(serviceId) !== undefined)
    .map((serviceId) => {
      const state = getLifecycleState(serviceId);
      return {
        serviceId,
        installed: state.installed,
        configured: state.configured,
        running: state.running,
      };
    });

  const definitionRevisionsFor = async (serviceIds: string[]): Promise<Record<string, string>> =>
    Object.fromEntries(await Promise.all([...new Set(serviceIds)].sort().map(async (serviceId) => {
      const service = runtimeModel.registry.getById(serviceId);
      if (!service) throw new ApiError("guarded_plan_changed", 409, "A guarded mutation target disappeared.");
      return [serviceId, await buildServiceMutationDefinitionRevision(service)];
    })));

  const runtimeExecutableBindings = async (
    serviceIds?: readonly string[],
  ): Promise<Record<string, ServiceExecutableMutationBinding>> => Object.fromEntries(await Promise.all(
    runtimeModel.discovered.filter((candidate) => !serviceIds || serviceIds.includes(candidate.manifest.id)).map(async (candidate) => [
      candidate.manifest.id,
      await buildServiceExecutableMutationBinding(
        candidate,
        runtimeModel.registry,
        config.endpointAllocationPlan
          ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)[candidate.manifest.id]
          : undefined,
        collectRuntimeGlobalEnv(runtimeModel.discovered),
      ),
    ]),
  ));

  const runtimeExecutableRevisions = async (): Promise<Record<string, string>> => Object.fromEntries(
    Object.entries(await runtimeExecutableBindings()).map(([serviceId, binding]) => [serviceId, binding.revision]),
  );

  const stopExecutableBindingsFor = async (
    serviceIds: readonly string[],
  ): Promise<Record<string, ServiceStopExecutableMutationBinding>> => Object.fromEntries(await Promise.all(
    [...new Set(serviceIds)].sort().map(async (serviceId) => {
      const candidate = runtimeModel.registry.getById(serviceId);
      if (!candidate) throw new ApiError("guarded_plan_changed", 409, "A guarded stop target disappeared.");
      return [serviceId, await buildServiceStopExecutableMutationBinding(candidate)];
    }),
  ));

  const setupStepPlan = async (service: DiscoveredService, selectedStepId: string, force: boolean): Promise<{
    targets: string[];
    stepKeys: string[];
    effects: string[];
    blockers: string[];
  }> => {
    const targets: string[] = [];
    const stepKeys: string[] = [];
    const effects: string[] = [];
    const blockers: string[] = [];
    const visiting = new Set<string>();
    const visited = new Set<string>();
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const visit = async (candidate: DiscoveredService, stepId: string): Promise<void> => {
      const visitKey = `${candidate.manifest.id}:${stepId}`;
      if (visited.has(visitKey)) return;
      if (visiting.has(visitKey)) {
        blockers.push(`${visitKey} setup dependency cycle`);
        return;
      }
      const step = candidate.manifest.setup?.steps?.[stepId];
      if (!step) {
        blockers.push(`${visitKey} setup step missing`);
        return;
      }
      const state = getLifecycleState(candidate.manifest.id);
      if (!state.installed || !state.configured) {
        blockers.push(`${candidate.manifest.id} must be installed and configured before setup`);
        return;
      }
      const resolvedPorts = Object.keys(state.runtime.ports).length > 0 ? state.runtime.ports : candidate.manifest.ports ?? {};
      try {
        const skip = await decideSetupStepSkip(candidate, stepId, step, force, sharedGlobalEnv, resolvedPorts);
        if (skip.skip) {
          visited.add(visitKey);
          return;
        }
      } catch (error) {
        blockers.push(error instanceof Error ? error.message : `${visitKey} output guards could not be evaluated`);
        return;
      }

      visiting.add(visitKey);
      for (const dependencyId of step.depend_on ?? []) {
        const setupDependency = dependencyId.match(/^(.+):([^:]+)$/u);
        if (setupDependency) {
          const dependencyService = runtimeModel.registry.getById(setupDependency[1]);
          if (!dependencyService) blockers.push(`${setupDependency[1]} setup service missing`);
          else await visit(dependencyService, setupDependency[2]);
          continue;
        }
        const dependency = runtimeModel.registry.getById(dependencyId);
        const dependencyState = dependency ? getLifecycleState(dependencyId) : null;
        if (
          !dependency ||
          !dependencyState?.installed ||
          !dependencyState.configured ||
          (!isProviderRole(dependency.manifest) && !dependencyState.running)
        ) {
          blockers.push(`${dependencyId} setup dependency not ready`);
        }
      }
      visiting.delete(visitKey);
      visited.add(visitKey);
      if (!targets.includes(candidate.manifest.id)) targets.push(candidate.manifest.id);
      stepKeys.push(visitKey);
      effects.push(`run manifest-owned setup step ${stepId} for ${candidate.manifest.id}`);
    };
    await visit(service, selectedStepId);
    return { targets, stepKeys, effects, blockers };
  };

  const setupExecutableBindingsFor = async (
    stepKeys: readonly string[],
  ): Promise<Record<string, SetupStepExecutableMutationBinding>> => Object.fromEntries(await Promise.all(
    stepKeys.map(async (stepKey) => {
      const separator = stepKey.lastIndexOf(":");
      const serviceId = stepKey.slice(0, separator);
      const stepId = stepKey.slice(separator + 1);
      const candidate = runtimeModel.registry.getById(serviceId);
      if (!candidate || !stepId) throw new ApiError("guarded_plan_changed", 409, "A guarded setup execution target disappeared.");
      return [
        stepKey,
        await buildSetupStepExecutableMutationBinding(
          candidate,
          runtimeModel.registry,
          stepId,
          config.endpointAllocationPlan
            ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)[serviceId]
            : undefined,
        ),
      ];
    }),
  ));

  const preflight = async (
    action: McpGuardedActionName,
    parameters: McpGuardedActionParameters,
  ): Promise<McpGuardedActionPlan> => {
    if (action === "runtime_start_all" || action === "runtime_stop_all") {
      const runtimeAction = action === "runtime_start_all" ? "startAll" : "stopAll";
      const plan = buildRuntimeOrchestrationDryRunPlan(runtimeAction, runtimeModel.graph, runtimeModel.registry);
      const steps = plan.steps.filter((step) => step.status === "would_run");
      const blockers = plan.steps.filter((step) => step.status === "blocked");
      const stopExecutableBindings = action === "runtime_stop_all"
        ? await stopExecutableBindingsFor(steps.map((step) => step.serviceId))
        : {};
      const artifactPlan = action === "runtime_start_all"
        ? await buildStartArtifactBindings(steps.map((step) => step.serviceId))
        : {
            revisions: {},
            definitionRevisions: Object.fromEntries(await Promise.all(steps.map(async (step) => {
              const service = runtimeModel.registry.getById(step.serviceId);
              return [step.serviceId, service ? await buildServiceMutationDefinitionRevision(service) : "missing"];
            }))),
            templateDigestsByService: {},
            executableRevisionsByService: {},
            executableFilesByService: {},
            effects: Object.entries(stopExecutableBindings).flatMap(([serviceId, binding]) => (
              binding.override ? [`run manifest-owned stop override for ${serviceId}`] : []
            )),
            blockers: [],
            revision: `runtime-stop-${createHash("sha256").update(JSON.stringify({
              targets: steps.map((step) => step.serviceId),
              definitions: await Promise.all(steps.map(async (step) => {
                const service = runtimeModel.registry.getById(step.serviceId);
                return [step.serviceId, service ? await buildServiceMutationDefinitionRevision(service) : "missing"];
              })),
              stopExecutableRevisions: Object.fromEntries(
                Object.entries(stopExecutableBindings).map(([serviceId, binding]) => [serviceId, binding.revision]),
              ),
            })).digest("hex")}`,
          };
      const allBlockers = [
        ...blockers.map((step) => `${step.serviceId} blocked: ${step.reason ?? "blocked"}`),
        ...artifactPlan.blockers,
      ];
      return {
        action,
        targets: allBlockers.length === 0 ? steps.map((step) => step.serviceId) : [],
        effects: allBlockers.length === 0 ? [...dryRunEffects(steps), ...artifactPlan.effects] : allBlockers,
        executable: allBlockers.length === 0 && steps.length > 0,
        skippedReason: allBlockers.length > 0 ? "runtime_preflight_blocked" : steps.length > 0 ? null : "no_runtime_targets_require_mutation",
        revision: artifactPlan.revision,
        contextRevision: artifactPlan.revision,
      };
    }
    if (action === "runtime_reload") {
      const targets = runtimeModel.graph.getGlobalShutdownOrder()
        .filter((serviceId) => getLifecycleState(serviceId).running);
      const revision = `runtime-reload-${createHash("sha256").update(JSON.stringify({
        targets,
        generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
        workspace: path.resolve(config.workspaceRoot),
        services: path.resolve(config.servicesRoot),
      })).digest("hex")}`;
      return {
        action,
        targets,
        effects: targets.length > 0 ? ["reload running runtime services"] : [],
        executable: true,
        skippedReason: null,
        revision,
        contextRevision: revision,
      };
    }
    if (action === "runtime_set_autostart") {
      const autostart = parameters.autostart === true;
      const revision = `runtime-autostart-${createHash("sha256").update(JSON.stringify({
        autostart,
        generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
        workspace: path.resolve(config.workspaceRoot),
        services: path.resolve(config.servicesRoot),
      })).digest("hex")}`;
      return {
        action,
        targets: [],
        effects: [autostart ? "enable runtime automatic startup" : "disable runtime automatic startup"],
        executable: true,
        skippedReason: null,
        revision,
        contextRevision: revision,
      };
    }

    const service = serviceFor(parameters);
    const serviceId = service.manifest.id;
    const lifecycle = getLifecycleState(serviceId);
    const definitionRevision = await buildServiceMutationDefinitionRevision(service);
    if (action === "service_recovery_doctor") {
      const enabled = service.manifest.doctor?.enabled === true && (service.manifest.doctor.steps?.length ?? 0) > 0;
      const doctorBindings = enabled ? await buildDoctorExecutableBindings(service) : {};
      const revision = `service-doctor-${createHash("sha256").update(JSON.stringify({
        definitionRevision, doctorBindings, generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
      })).digest("hex")}`;
      return { action, targets: enabled ? [serviceId] : [], effects: enabled ? ["run manifest-owned recovery doctor"] : [],
        executable: enabled, skippedReason: enabled ? null : "doctor_not_configured", revision, contextRevision: revision };
    }
    if (action === "service_start") {
      const selected = new Set(dependencyStartTargets(serviceId));
      if (!lifecycle.running) selected.add(serviceId);
      const runtimePlan = buildRuntimeOrchestrationDryRunPlan("startAll", runtimeModel.graph, runtimeModel.registry);
      const stableTargets = dependencyClosureTargets(serviceId);
      const selectedSteps = runtimePlan.steps.filter((step) => selected.has(step.serviceId));
      const blockers = selectedSteps.filter((step) => step.status === "blocked");
      const steps = selectedSteps.filter((step) => step.status === "would_run");
      const artifactPlan = await buildStartArtifactBindings(steps.map((step) => step.serviceId), "targets");
      const allBlockers = [
        ...blockers.map((step) => `${step.serviceId} blocked: ${step.reason ?? "blocked"}`),
        ...artifactPlan.blockers,
      ];
      return {
        action,
        targets: allBlockers.length === 0 ? steps.map((step) => step.serviceId) : [],
        effects: allBlockers.length === 0 ? [...dryRunEffects(steps), ...artifactPlan.effects] : allBlockers,
        executable: !lifecycle.running && allBlockers.length === 0 && steps.length > 0,
        skippedReason: lifecycle.running ? "service_already_running" : allBlockers.length > 0 ? "service_start_preflight_blocked" : steps.length > 0 ? null : "service_not_startable",
        revision: artifactPlan.revision,
        contextRevision: await stableStartContextRevision(stableTargets),
      };
    }
    if (action === "service_stop") {
      const stopBinding = await buildServiceStopExecutableMutationBinding(service);
      return {
        action,
        targets: lifecycle.running ? [serviceId] : [],
        effects: lifecycle.running
          ? [
              `stop owned process for ${serviceId}`,
              ...(stopBinding.override ? [`run manifest-owned stop override for ${serviceId}`] : []),
            ]
          : [],
        executable: lifecycle.running,
        skippedReason: lifecycle.running ? null : "service_not_running",
        revision: `service-stop-${createHash("sha256").update(JSON.stringify({
          definitionRevision,
          stopExecutableRevision: stopBinding.revision,
        })).digest("hex")}`,
        contextRevision: `service-stop-context-${createHash("sha256").update(JSON.stringify({
          definitionRevision,
          stopExecutableRevision: stopBinding.revision,
        })).digest("hex")}`,
      };
    }
    if (action === "service_restart") {
      const targets = [serviceId];
      const restart = buildRestartSafetyPreflightReport(service, runtimeModel.registry);
      const doctorExecutableBindings = await buildDoctorExecutableBindings(service);
      return {
        action,
        targets,
        effects: [
          `restart ${serviceId} through lifecycle recovery`,
          ...plannedPortEffects(serviceId),
          ...restart.expectedOperatorImpact.slice(0, 20),
        ],
        executable: restart.status !== "blocked",
        skippedReason: restart.status === "blocked" ? "restart_preflight_blocked" : null,
        revision: `service-restart-${createHash("sha256").update(JSON.stringify({
          allocationId: config.endpointAllocationPlan?.allocationId ?? null,
          definitionRevision,
          executableRevisions: await runtimeExecutableRevisions(),
          doctorExecutableRevisions: Object.fromEntries(
            Object.entries(doctorExecutableBindings).map(([index, binding]) => [index, binding.revision]),
          ),
        })).digest("hex")}`,
        contextRevision: `service-restart-context-${createHash("sha256").update(JSON.stringify({
          allocationId: config.endpointAllocationPlan?.allocationId ?? null,
          definitionRevision,
          executableRevisions: await runtimeExecutableRevisions(),
          doctorExecutableRevisions: Object.fromEntries(
            Object.entries(doctorExecutableBindings).map(([index, binding]) => [index, binding.revision]),
          ),
        })).digest("hex")}`,
      };
    }
    if (action === "service_reload") {
      const declared = service.manifest.actions?.reload !== undefined;
      const executable = declared && lifecycle.running;
      const reloadRevision = `service-reload-${createHash("sha256").update(JSON.stringify({
        allocationId: config.endpointAllocationPlan?.allocationId ?? null,
        definitionRevision,
        generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
      })).digest("hex")}`;
      return {
        action,
        targets: executable ? [serviceId] : [],
        effects: executable ? [`run declared reload action for ${serviceId}`] : [],
        executable,
        skippedReason: !declared ? "reload_action_not_declared" : !lifecycle.running ? "service_not_running" : null,
        revision: reloadRevision,
        contextRevision: `service-reload-context-${createHash("sha256").update(JSON.stringify({
          allocationId: config.endpointAllocationPlan?.allocationId ?? null,
          definitionRevision,
          generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
        })).digest("hex")}`,
      };
    }
    if (action === "service_install") {
      const artifactBinding = await buildInstallArtifactCandidateBinding(service);
      const executable = !lifecycle.installed && artifactBinding.executable;
      return {
        action,
        targets: executable ? [serviceId] : [],
        effects: lifecycle.installed ? [] : artifactBinding.effects,
        executable,
        skippedReason: lifecycle.installed ? "service_already_installed" : artifactBinding.reason,
        revision: artifactBinding.revision,
        contextRevision: `service-install-context-${artifactBinding.revision}`,
      };
    }
    if (action === "service_configure") {
      const report = await buildServiceConfigApplyPreflightReport(service, runtimeModel.discovered);
      return {
        action,
        targets: report.status === "blocked" ? [] : [serviceId],
        effects: [...plannedPortEffects(serviceId), ...report.expectedOperatorImpact.slice(0, 50)],
        executable: report.status !== "blocked",
        skippedReason: report.status === "blocked" ? "configuration_preflight_blocked" : null,
        revision: `service-config-${createHash("sha256").update(JSON.stringify({
          allocationId: config.endpointAllocationPlan?.allocationId ?? null,
          definitionRevision,
        })).digest("hex")}`,
        contextRevision: `service-config-context-${createHash("sha256").update(JSON.stringify({
          allocationId: config.endpointAllocationPlan?.allocationId ?? null,
          definitionRevision,
        })).digest("hex")}`,
      };
    }
    if (action === "declared_action_run") {
      const declaredActionId = parameters.stepId as string;
      const definition = Object.hasOwn(service.manifest.actions ?? {}, declaredActionId) ? service.manifest.actions![declaredActionId] : undefined;
      if (!definition) throw new ApiError("not_found", 404, "The requested declared action is not available.");
      const definitionRevision = await buildServiceMutationDefinitionRevision(service);
      const revision = declaredActionPlanRevision(definitionRevision, declaredActionId, definition);
      // operator/v2 runs declared actions without payloads (#2128); payload-bound actions stay on v1.
      const payloadRequired = definition.payload?.required === true;
      const blockers = [
        ...(definition.requiredState === "running" && !lifecycle.running ? [`${declaredActionId} requires ${serviceId} to be running`] : []),
        ...(definition.requiredState === "stopped" && lifecycle.running ? [`${declaredActionId} requires ${serviceId} to be stopped`] : []),
      ];
      return {
        action,
        targets: !payloadRequired && blockers.length === 0 ? [serviceId] : [],
        effects: payloadRequired ? [] : blockers.length > 0 ? blockers : [`run declared action ${declaredActionId} for ${serviceId}`],
        executable: !payloadRequired && blockers.length === 0,
        skippedReason: payloadRequired ? "declared_action_payload_unsupported" : blockers.length > 0 ? "declared_action_preflight_blocked" : null,
        revision,
        contextRevision: revision,
      };
    }
    if (action === "setup_step_run") {
      const stepId = parameters.stepId as string;
      const declared = listSetupStepIds(service).includes(stepId);
      if (!declared) throw new ApiError("setup_step_not_found", 404, "The requested setup step is not declared.");
      const setupPlan = await setupStepPlan(service, stepId, parameters.force === true);
      const executable = setupPlan.blockers.length === 0 && setupPlan.effects.length > 0;
      const setupDefinitionRevisions = await definitionRevisionsFor(executable ? setupPlan.targets : [serviceId]);
      const setupExecutableBindings = executable ? await setupExecutableBindingsFor(setupPlan.stepKeys) : {};
      return {
        action,
        targets: executable ? setupPlan.targets : [],
        effects: setupPlan.blockers.length > 0 ? setupPlan.blockers : setupPlan.effects,
        executable,
        skippedReason: setupPlan.blockers.length > 0 ? "setup_preflight_blocked" : executable ? null : "setup_step_already_succeeded",
        revision: `setup-step-${createHash("sha256").update(JSON.stringify({
          definitionRevisions: setupDefinitionRevisions,
          executableRevisions: Object.fromEntries(
            Object.entries(setupExecutableBindings).map(([stepKey, binding]) => [stepKey, binding.revision]),
          ),
        })).digest("hex")}`,
      };
    }
    if (action === "update_check") {
      return {
        action,
        targets: [serviceId],
        effects: [`check pinned update metadata for ${serviceId}`],
        executable: true,
        skippedReason: null,
      };
    }
    if (action === "update_download") {
      const candidate = await checkServiceUpdate(service);
      const revision = buildUpdateCandidateRevision(candidate);
      const candidateAvailable = candidate.status === "update_available" && candidate.available?.tag && candidate.available.matchedAssetName;
      const exactDigestAvailable = /^sha256:[0-9a-f]{64}$/iu.test(candidate.available?.assetDigest ?? "");
      const available = candidateAvailable && exactDigestAvailable;
      return {
        action,
        targets: available ? [serviceId] : [],
        effects: available
          ? [
              `verify candidate tag ${candidate.available?.tag ?? "unknown"} for ${serviceId}`,
              `download candidate asset ${candidate.available?.matchedAssetName ?? "unknown"} for ${serviceId}`,
            ]
          : [],
        executable: Boolean(available),
        skippedReason: available
          ? null
          : candidateAvailable
            ? "update_candidate_exact_digest_unavailable"
            : "no_downloadable_update_candidate",
        revision,
      };
    }
    const updatePlan = await buildUpdateInstallDryRunPlan(service, { force: parameters.force });
    const updateStep = updatePlan.steps[0];
    const executable = updateStep?.status === "would_run";
    const installBinding = executable
      ? await buildUpdateInstallCandidateBinding(service, parameters.force === true, runtimeModel.registry)
      : null;
    return {
      action,
      targets: executable ? [serviceId] : [],
      effects: executable && installBinding
        ? [
            ...(updateStep?.expectedStateChanges.slice(0, 40) ?? []),
            ...updateInstallSubprocessEffects(service, installBinding, parameters.force === true),
            `verify downloaded artifact sha256 ${installBinding.archiveSha256}`,
            `verify downloaded artifact size ${installBinding.archiveSize} bytes`,
          ]
        : updateStep?.expectedStateChanges.slice(0, 50) ?? [],
      executable,
      skippedReason: executable ? null : updateStep?.reason ?? "update_install_preflight_blocked",
      revision: installBinding?.revision ?? "update-install-no-executable-candidate",
    };
  };

  const successful = (
    action: McpGuardedActionName,
    targets: string[],
    summary: string,
    status: McpGuardedActionFacadeResult["status"] = "succeeded",
    stateTargets: string[] = targets,
  ): McpGuardedActionFacadeResult => ({
    ok: status !== "failed",
    status,
    targets,
    effects: [`${action} completed through the shared Service Lasso application facade`],
    summary,
    resultingState: resultingState(stateTargets),
  });

  const execute = async (
    action: McpGuardedActionName,
    parameters: McpGuardedActionParameters,
    approvedPlan: McpGuardedActionPlan,
    executionOptions: McpGuardedActionExecutionOptions = {},
  ): Promise<McpGuardedActionFacadeResult> => {
      executionOptions.signal?.throwIfAborted();
      // An operation queued against an older model must never recreate a
      // detached registration through an install, setup, or state write.
      for (const id of approvedPlan.targets) {
        const candidate = runtimeModel.registry.getById(id);
        if (!candidate || !(await lstat(candidate.manifestPath)).isFile()) {
          throw new ApiError("guarded_plan_changed", 409, "A guarded mutation target disappeared.");
        }
      }
      const currentPlan = await preflight(action, parameters);
      if (JSON.stringify(currentPlan) !== JSON.stringify(approvedPlan)) {
        throw new ApiError("guarded_plan_changed", 409, "The authoritative guarded action plan changed before execution.");
      }
      const startArtifactPlan = action === "service_start" || action === "runtime_start_all"
        ? await buildStartArtifactBindings(approvedPlan.targets, action === "service_start" ? "targets" : "runtime")
        : null;
      if (startArtifactPlan && (startArtifactPlan.blockers.length > 0 || startArtifactPlan.revision !== approvedPlan.revision)) {
        throw new ApiError("guarded_plan_changed", 409, "The authoritative guarded install candidates changed before execution.");
      }
      const runtimeDefinitionRevisions = action === "runtime_start_all" || action === "runtime_stop_all"
        ? Object.fromEntries(await Promise.all(approvedPlan.targets.map(async (serviceId) => {
            const service = runtimeModel.registry.getById(serviceId);
            if (!service) throw new ApiError("guarded_plan_changed", 409, "A guarded runtime target disappeared before execution.");
            return [serviceId, await buildServiceMutationDefinitionRevision(service)];
          })))
        : undefined;
      const runtimeStopExecutableBindings = action === "runtime_stop_all"
        ? await stopExecutableBindingsFor(approvedPlan.targets)
        : undefined;
      if (action === "runtime_stop_all") {
        const currentRuntimeStopRevision = `runtime-stop-${createHash("sha256").update(JSON.stringify({
          targets: approvedPlan.targets,
          definitions: approvedPlan.targets.map((serviceId) => [serviceId, runtimeDefinitionRevisions?.[serviceId] ?? "missing"]),
          stopExecutableRevisions: Object.fromEntries(
            Object.entries(runtimeStopExecutableBindings ?? {}).map(([serviceId, binding]) => [serviceId, binding.revision]),
          ),
        })).digest("hex")}`;
        if (currentRuntimeStopRevision !== approvedPlan.revision) {
          throw new ApiError("guarded_plan_changed", 409, "The declared runtime stop executable inputs changed before execution.");
        }
      }
      if (action === "runtime_start_all" || action === "runtime_stop_all") {
        executionOptions.signal?.throwIfAborted();
        const result = await executeRuntimeOrchestrationAction(
          action === "runtime_start_all" ? "startAll" : "stopAll",
          runtimeModel,
          config.workspaceRoot,
          config.endpointAllocationPlan,
          config.runtimeGenerationId,
          resolveRuntimeInstanceId(config),
          undefined,
          undefined,
          undefined,
          undefined,
          undefined,
          new Set(approvedPlan.targets),
          startArtifactPlan?.revisions,
          startArtifactPlan?.definitionRevisions ?? runtimeDefinitionRevisions,
          startArtifactPlan?.templateDigestsByService,
          startArtifactPlan?.executableRevisionsByService,
          startArtifactPlan?.executableFilesByService,
          runtimeStopExecutableBindings,
        );
        const outcomes = [...result.results, ...(result.stopped ?? [])];
        const targets = outcomes.map((entry) => entry.serviceId);
        const ok = outcomes.every((entry) => entry.ok);
        return successful(
          action,
          targets,
          !ok ? "Runtime orchestration failed safely." : targets.length > 0 ? "Runtime orchestration completed." : "No runtime service required mutation.",
          !ok ? "failed" : targets.length > 0 ? "succeeded" : "skipped",
          approvedPlan.targets,
        );
      }
      if (action === "runtime_reload") {
        const auditActor = executionOptions.authorization?.actor.actorId ?? "runtime-operator-v2";
        executionOptions.signal?.throwIfAborted();
        try {
          const result = await executeRuntimeOrchestrationAction(
            "reload",
            runtimeModel,
            config.workspaceRoot,
            config.endpointAllocationPlan,
            config.runtimeGenerationId,
            resolveRuntimeInstanceId(config),
          );
          const outcomes = [...result.results, ...(result.stopped ?? [])];
          const ok = outcomes.every((entry) => entry.ok);
          await appendAuditEvent({
            workspaceRoot: config.workspaceRoot,
            source: "runtime-api",
            action: "runtime.reload",
            actor: auditActor,
            subject: "runtime",
            method: "POST",
            routeTemplate: "/api/operator/v2/runtime/execute",
            outcome: ok ? "success" : "failure",
            statusCode: 200,
            summary: `Runtime action reload completed for ${outcomes.length} service result(s).`,
          });
          return successful(
            action,
            approvedPlan.targets,
            !ok ? "Runtime reload failed safely." : approvedPlan.targets.length > 0 ? "Runtime reload completed." : "No running runtime service required reload.",
            !ok ? "failed" : approvedPlan.targets.length > 0 ? "succeeded" : "skipped",
            approvedPlan.targets,
          );
        } catch (error) {
          await appendAuditEvent({
            workspaceRoot: config.workspaceRoot,
            source: "runtime-api",
            action: "runtime.reload",
            actor: auditActor,
            subject: "runtime",
            method: "POST",
            routeTemplate: "/api/operator/v2/runtime/execute",
            outcome: "failure",
            statusCode: getApiErrorStatusCode(error),
            summary: "Failed to execute runtime action reload.",
            reason: getAuditFailureReason(error),
          }).catch(() => undefined);
          throw error;
        }
      }
      if (action === "runtime_set_autostart") {
        const autostart = parameters.autostart;
        if (typeof autostart !== "boolean") throw new ApiError("binding_stale", 409, "The runtime autostart preview parameters are invalid.");
        const auditActor = executionOptions.authorization?.actor.actorId ?? "runtime-operator-v2";
        executionOptions.signal?.throwIfAborted();
        try {
          await writeRuntimeStartupSettings(config.workspaceRoot, { autostart });
          await appendAuditEvent({
            workspaceRoot: config.workspaceRoot,
            source: "runtime-api",
            action: "runtime.startup-settings.updated",
            actor: auditActor,
            subject: "runtime-startup",
            method: "POST",
            routeTemplate: "/api/operator/v2/runtime/execute",
            outcome: "success",
            statusCode: 200,
            summary: "Updated the runtime automatic startup preference.",
            metadata: { autostart },
          });
          return successful(
            action,
            [],
            autostart ? "Runtime automatic startup enabled." : "Runtime automatic startup disabled.",
            "succeeded",
            approvedPlan.targets,
          );
        } catch (error) {
          await appendAuditEvent({
            workspaceRoot: config.workspaceRoot,
            source: "runtime-api",
            action: "runtime.startup-settings.updated",
            actor: auditActor,
            subject: "runtime-startup",
            method: "POST",
            routeTemplate: "/api/operator/v2/runtime/execute",
            outcome: "failure",
            statusCode: getApiErrorStatusCode(error),
            summary: "Failed to update the runtime automatic startup preference.",
            reason: getAuditFailureReason(error),
          }).catch(() => undefined);
          throw error;
        }
      }

      const service = serviceFor(parameters);
      const serviceId = service.manifest.id;
      if (action === "service_recovery_doctor") {
        const doctorBindings = await buildDoctorExecutableBindings(service);
        const revision = `service-doctor-${createHash("sha256").update(JSON.stringify({
          definitionRevision: await buildServiceMutationDefinitionRevision(service), doctorBindings,
          generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
        })).digest("hex")}`;
        if (revision !== approvedPlan.revision) throw new ApiError("binding_stale", 409, "The doctor execution inputs changed.");
        await executionOptions.reportProgress?.({ phase: "executing", progress: 40, summary: "Running the confirmed recovery doctor." });
        const doctor = await runAndRecordDoctorPreflight(service, doctorBindings);
        return successful(action, [serviceId], doctor.ok ? "Recovery doctor completed." : "Recovery doctor failed safely.", doctor.ok ? "succeeded" : "failed");
      }
      if (
        action === "service_start" || action === "service_stop" || action === "service_restart" ||
        action === "service_reload" || action === "service_install" || action === "service_configure"
      ) {
        const lifecycleAction = action.replace("service_", "").replace("configure", "config");
        const currentDefinitionBinding = await buildServiceMutationDefinitionBinding(service);
        if (action === "service_configure") {
          const currentConfigureRevision = `service-config-${createHash("sha256").update(JSON.stringify({
            allocationId: config.endpointAllocationPlan?.allocationId ?? null,
            definitionRevision: currentDefinitionBinding.revision,
          })).digest("hex")}`;
          if (currentConfigureRevision !== approvedPlan.revision) {
            throw new ApiError("guarded_plan_changed", 409, "The manifest-owned configuration definition changed before execution.");
          }
        }
        const currentExecutableBindings = action === "service_restart"
          ? await runtimeExecutableBindings()
          : undefined;
        const currentStopExecutableBinding = action === "service_stop"
          ? await buildServiceStopExecutableMutationBinding(service)
          : undefined;
        if (action === "service_stop") {
          const currentStopRevision = `service-stop-${createHash("sha256").update(JSON.stringify({
            definitionRevision: currentDefinitionBinding.revision,
            stopExecutableRevision: currentStopExecutableBinding?.revision,
          })).digest("hex")}`;
          if (currentStopRevision !== approvedPlan.revision) {
            throw new ApiError("guarded_plan_changed", 409, "The declared stop executable inputs changed before execution.");
          }
        }
        const currentExecutableRevisions = currentExecutableBindings
          ? Object.fromEntries(Object.entries(currentExecutableBindings).map(([candidateId, binding]) => [candidateId, binding.revision]))
          : undefined;
        const currentDoctorExecutableBindings = action === "service_restart"
          ? await buildDoctorExecutableBindings(service)
          : undefined;
        if (action === "service_restart") {
          const currentRestartRevision = `service-restart-${createHash("sha256").update(JSON.stringify({
            allocationId: config.endpointAllocationPlan?.allocationId ?? null,
            definitionRevision: currentDefinitionBinding.revision,
            executableRevisions: currentExecutableRevisions,
            doctorExecutableRevisions: Object.fromEntries(
              Object.entries(currentDoctorExecutableBindings ?? {}).map(([index, binding]) => [index, binding.revision]),
            ),
          })).digest("hex")}`;
          if (currentRestartRevision !== approvedPlan.revision) {
            throw new ApiError("guarded_plan_changed", 409, "The resolved restart executable inputs changed before execution.");
          }
        }
        let lifecycleRequestContext: LifecycleExecutionContext | undefined;
        if (action === "service_reload") {
          const currentReloadRevision = `service-reload-${createHash("sha256").update(JSON.stringify({
            allocationId: config.endpointAllocationPlan?.allocationId ?? null,
            definitionRevision: currentDefinitionBinding.revision,
            generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId ?? null,
          })).digest("hex")}`;
          if (currentReloadRevision !== approvedPlan.revision) {
            throw new ApiError("guarded_plan_changed", 409, "The declared reload inputs changed before execution.");
          }
          lifecycleRequestContext = {
            kind: "authenticated-request" as const,
            actor: permissionActorFromMcpAuthorization(executionOptions.authorization),
            confirmed: true,
          };
        }
        executionOptions.signal?.throwIfAborted();
        const result = await executeLifecycleAction(
          lifecycleAction,
          service,
          runtimeModel.registry,
          config.workspaceRoot,
          config.endpointAllocationPlan,
          config.runtimeGenerationId,
          resolveRuntimeInstanceId(config),
          lifecycleRequestContext,
          new Set(approvedPlan.targets),
          action === "service_install" ? approvedPlan.revision : undefined,
          startArtifactPlan?.revisions,
          currentDefinitionBinding.revision,
          startArtifactPlan?.definitionRevisions,
          currentDefinitionBinding.templateDigests,
          startArtifactPlan?.templateDigestsByService,
          currentExecutableRevisions?.[serviceId],
          startArtifactPlan?.executableRevisionsByService,
          currentExecutableBindings?.[serviceId]?.files,
          startArtifactPlan?.executableFilesByService,
          currentStopExecutableBinding,
          currentDoctorExecutableBindings,
        );
        return successful(action, [serviceId], result.ok ? "Service lifecycle action completed." : "Service lifecycle action failed safely.", result.ok ? "succeeded" : "failed", approvedPlan.targets);
      }
      if (action === "declared_action_run") {
        const declaredActionId = parameters.stepId as string;
        const definition = Object.hasOwn(service.manifest.actions ?? {}, declaredActionId) ? service.manifest.actions![declaredActionId] : undefined;
        if (!definition) throw new ApiError("guarded_plan_changed", 409, "The declared action disappeared before execution.");
        const definitionRevision = await buildServiceMutationDefinitionRevision(service);
        if (declaredActionPlanRevision(definitionRevision, declaredActionId, definition) !== approvedPlan.revision) {
          throw new ApiError("guarded_plan_changed", 409, "The declared action definition changed before execution.");
        }
        executionOptions.signal?.throwIfAborted();
        const actorId = executionOptions.authorization?.actor.actorId ?? "operator-v2";
        const run = await runServiceAction(service, runtimeModel.registry, declaredActionId, {
          source: "manual",
          confirm: true,
          actor: { type: "local-token", id: actorId, permissions: ["service.action.run"] },
        }, {
          workspaceRoot: config.workspaceRoot,
          runtimeGenerationId: config.runtimeGenerationId,
          runtimeInstanceId: resolveRuntimeInstanceId(config),
          allocationRevision: config.endpointAllocationPlan?.allocationId,
        });
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.action.run",
          actor: actorId,
          subject: declaredActionId,
          serviceId,
          method: "POST",
          routeTemplate: "/api/operator/v2/services/:serviceId/execute",
          outcome: run.ok ? "success" : "failure",
          statusCode: 200,
          summary: `Service action ${declaredActionId} completed from operator/v2.`,
          metadata: { runId: run.run.runId, runStatus: run.run.status },
        });
        return successful(
          action,
          [serviceId],
          run.ok ? "Declared action completed." : "Declared action failed safely.",
          run.ok ? "succeeded" : "failed",
          approvedPlan.targets,
        );
      }
      if (action === "setup_step_run") {
        const selectedStepId = parameters.stepId as string;
        const currentSetupPlan = await setupStepPlan(service, selectedStepId, parameters.force === true);
        const setupDefinitionRevisions = await definitionRevisionsFor(approvedPlan.targets);
        const setupExecutableBindings = await setupExecutableBindingsFor(currentSetupPlan.stepKeys);
        const setupExecutableRevisions = Object.fromEntries(
          Object.entries(setupExecutableBindings).map(([stepKey, binding]) => [stepKey, binding.revision]),
        );
        if (`setup-step-${createHash("sha256").update(JSON.stringify({
          definitionRevisions: setupDefinitionRevisions,
          executableRevisions: setupExecutableRevisions,
        })).digest("hex")}` !== approvedPlan.revision) {
          throw new ApiError("guarded_plan_changed", 409, "The manifest-owned setup definition changed before execution.");
        }
        executionOptions.signal?.throwIfAborted();
        const result = await runServiceSetup(service, runtimeModel.registry, {
          stepId: parameters.stepId,
          force: parameters.force,
          expectedExecutableBindings: setupExecutableBindings,
          lifecycleOptions: {
            workspaceRoot: config.workspaceRoot,
            runtimeGenerationId: config.runtimeGenerationId,
            runtimeInstanceId: resolveRuntimeInstanceId(config),
            allocationRevision: config.endpointAllocationPlan?.allocationId,
            plannedPorts: config.endpointAllocationPlan
              ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)[serviceId]
              : undefined,
            plannedPortsByService: config.endpointAllocationPlan
              ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)
              : undefined,
            allowedMutationServiceIds: new Set(approvedPlan.targets),
          },
        });
        return successful(
          action,
          [serviceId],
          !result.ok ? "Manifest-owned setup step failed safely." : result.runs.length > 0 ? "Manifest-owned setup step completed." : "Manifest-owned setup step was skipped.",
          !result.ok ? "failed" : result.runs.length > 0 ? "succeeded" : "skipped",
          approvedPlan.targets,
        );
      }
      if (action === "update_check") {
        await executionOptions.reportProgress?.({ phase: "checking_update", progress: 45, summary: "Checking provider update metadata." });
        const result = await checkServiceUpdatesForCli([service], serviceId, { signal: executionOptions.signal });
        const failed = result.services.some((entry) => entry.result.status === "check_failed" || entry.result.status === "unavailable");
        return successful(action, [serviceId], failed ? "Service update check failed safely." : "Service update check completed.", failed ? "failed" : "succeeded");
      }
      if (action === "update_download") {
        await executionOptions.reportProgress?.({ phase: "downloading_update", progress: 45, summary: "Downloading the confirmed update candidate." });
        await downloadServiceUpdateCandidate(service, {
          expectedCandidateRevision: approvedPlan.revision,
          signal: executionOptions.signal,
        });
        await executionOptions.reportProgress?.({ phase: "verifying_update", progress: 80, summary: "Verifying the downloaded update candidate." });
        return successful(action, [serviceId], "Service update download completed.");
      }
      executionOptions.signal?.throwIfAborted();
      const install = await installServiceUpdateCandidate(service, {
        force: parameters.force,
        registry: runtimeModel.registry,
        workspaceRoot: config.workspaceRoot,
        runtimeGenerationId: config.runtimeGenerationId ?? undefined,
        runtimeInstanceId: resolveRuntimeInstanceId(config) ?? undefined,
        allocationRevision: config.endpointAllocationPlan?.allocationId,
        plannedPorts: config.endpointAllocationPlan
          ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)[serviceId]
          : undefined,
        expectedCandidateRevision: approvedPlan.revision,
      });
      const restartFailed = install.restartRequired && !install.restartedAfterInstall;
      return successful(
        action,
        [serviceId],
        restartFailed ? "Service update installed, but the previously running service could not be restored." : "Service update installation completed.",
        restartFailed ? "failed" : "succeeded",
      );
  };

  return {
    preflight,
    execute: async (action, parameters, approvedPlan, executionOptions) => await withRuntimeMutationCoordination(
      config.workspaceRoot,
      async () => {
        try {
          return await execute(action, parameters, approvedPlan, executionOptions);
        } catch {
          return {
            ok: false,
            status: "failed",
            targets: approvedPlan.targets,
            effects: approvedPlan.effects,
            summary: "The guarded action failed safely.",
            resultingState: resultingState(approvedPlan.targets),
          };
        }
      },
    ),
    snapshot: async (targets) => resultingState(targets),
  };
}

async function readOperatorV2RuntimeRevision(config: ApiRouteConfig, capturedModel?: RuntimeModel): Promise<string> {
  const model = capturedModel ?? await loadRuntimeModel(config.servicesRoot);
  const bindings = await Promise.all(model.discovered.map(async service => ({
    serviceId: service.manifest.id,
    definitionRevision: await buildServiceMutationDefinitionRevision(service),
    executableRevision: (await buildServiceExecutableMutationBinding(service, model.registry,
      config.endpointAllocationPlan ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)[service.manifest.id] : undefined,
      collectRuntimeGlobalEnv(model.discovered))).revision,
    stopRevision: (await buildServiceStopExecutableMutationBinding(service)).revision,
  })));
  return operatorV2FleetRevision({ generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId,
    workspace: path.resolve(config.workspaceRoot), services: path.resolve(config.servicesRoot),
    allocation: config.endpointAllocationPlan?.allocationId ?? null,
    startupOrder: model.graph.getGlobalStartupOrder(), shutdownOrder: model.graph.getGlobalShutdownOrder(), bindings });
}

async function createOperatorV2RuntimeContext(config: ApiRouteConfig) {
  const model = await loadRuntimeModel(config.servicesRoot);
  const revision = await readOperatorV2RuntimeRevision(config, model);
  const facade = bindOperatorV2FleetFacade(createMcpGuardedActionFacade(model, config), async () => {
    const currentRevision = await readOperatorV2RuntimeRevision(config);
    if (currentRevision !== revision) throw new ApiError("binding_stale", 409, "The runtime catalog changed during preflight.");
    return currentRevision;
  });
  return { revision, facade, generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId };
}

async function compensateTransactionStartedServices(
  runtimeModel: RuntimeModel,
  serviceIds: ReadonlySet<string>,
  generationId: string,
  workspaceRoot: string,
  transaction: StartupTransactionContext,
): Promise<string[]> {
  const failures: string[] = [];
  const shutdownOrder = runtimeModel.graph
    .getGlobalShutdownOrder()
    .filter((serviceId) => serviceIds.has(serviceId));

  for (const serviceId of shutdownOrder) {
    const compensation = `stop_service:${serviceId}`;
    const service = runtimeModel.registry.getById(serviceId);
    const state = getLifecycleState(serviceId);
    if (!service) {
      failures.push(`missing_service:${serviceId}`);
      continue;
    }
    const ownership = await findProcessOwnership(workspaceRoot, "service", serviceId).catch(() => null);
    if (state.running && state.runtime.generationId !== generationId) {
      failures.push(`generation_mismatch:${serviceId}`);
      continue;
    }
    try {
      if (state.running) {
        if (!ownership) {
          failures.push(`ownership_missing:${serviceId}`);
          continue;
        } else {
          if (ownership.generationId !== generationId) {
            failures.push(`ownership_generation_mismatch:${serviceId}`);
            continue;
          }
          const ownershipStatus = await classifyRegisteredProcess(ownership);
          if (ownershipStatus === "unknown_owner") {
            failures.push(`ownership_unverifiable:${serviceId}`);
            continue;
          }
          if (ownershipStatus === "owned") {
            const stopped = await stopService(service);
            await writeServiceState(service, stopped.state);
          } else {
            const stoppedState = setLifecycleState(serviceId, {
              ...state,
              running: false,
              runtime: {
                ...state.runtime,
                pid: null,
                finishedAt: new Date().toISOString(),
                lastTermination: "exited",
              },
            });
            await writeServiceState(service, stoppedState);
            await transitionProcessOwnership(
              workspaceRoot,
              "service",
              serviceId,
              "stopped",
              ownershipStatus,
              ownership.pid ?? undefined,
            );
          }
        }
      }
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        transaction.journal.phase,
        {
          completedActions: [`service_stopped:${serviceId}`],
          removeCompensations: [compensation],
        },
      );
    } catch {
      failures.push(`stop_failed:${serviceId}`);
    }
  }
  return failures;
}

async function compensateStartupMaterializations(
  transaction: StartupTransactionContext,
  discovered: DiscoveredService[],
): Promise<string[]> {
  const failures: string[] = [];
  const materializationRollback = await rollbackStartupMaterializations(transaction.journal);
  const stateReconciliationRequired = new Set(
    materializationRollback.stateReconciliationRequiredActionIds,
  );
  for (const actionId of materializationRollback.completedActionIds) {
    transaction.journal = await advanceStartupTransaction(
      transaction.journal,
      transaction.journal.phase,
      {
        completedActions: [`materialization_restored:${actionId}`],
        removeCompensations: [`restore_materialization:${actionId}`],
        addCompensations: stateReconciliationRequired.has(actionId)
          ? [`reconcile_materialization_state:${actionId}`]
          : [],
      },
    );
  }
  for (const actionId of materializationRollback.blockedActionIds) {
    failures.push(`materialization_restore_blocked:${actionId}`);
  }
  const reconciliation = await reconcileStartupMaterializationLifecycleState({
    journal: transaction.journal,
    discovered,
  });
  transaction.journal = reconciliation.journal;
  for (const actionId of reconciliation.blockedActionIds) {
    failures.push(`materialization_state_reconciliation_blocked:${actionId}`);
  }
  const artifactRollback = await rollbackStartupArtifactAcquisitions({
    journal: transaction.journal,
    discovered,
  });
  transaction.journal = artifactRollback.journal;
  for (const actionId of artifactRollback.blockedActionIds) {
    failures.push(`artifact_rollback_blocked:${actionId}`);
  }
  const materializationRestoresRemain = transaction.journal.pendingCompensations.some(
    (compensation) => compensation.startsWith("restore_materialization:"),
  );
  const materializationStateReconciliationRemains = transaction.journal.pendingCompensations.some(
    (compensation) => compensation.startsWith("reconcile_materialization_state:"),
  );
  const artifactRollbackRemains = transaction.journal.pendingCompensations.some(
    (compensation) => compensation.startsWith("rollback_artifact:"),
  );
  if (
    !materializationRestoresRemain &&
    !materializationStateReconciliationRemains &&
    !artifactRollbackRemains &&
    transaction.journal.pendingCompensations.includes("discard_materialization_sidecar")
  ) {
    try {
      await discardStartupMaterializationSidecar(transaction.journal);
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        transaction.journal.phase,
        {
          completedActions: ["materialization_sidecar_discarded"],
          removeCompensations: ["discard_materialization_sidecar"],
        },
      );
    } catch {
      failures.push("materialization_sidecar_discard_failed");
    }
  }
  for (const compensation of transaction.journal.pendingCompensations) {
    if (compensation.startsWith("verify_setup_output:")) {
      failures.push(`setup_output_unverifiable:${compensation.slice("verify_setup_output:".length)}`);
    }
    if (compensation.startsWith("reconcile_materialization_state:")) {
      failures.push(`materialization_state_reconciliation_required:${compensation.slice("reconcile_materialization_state:".length)}`);
    }
  }
  return failures;
}

async function compensateRuntimeStartupResources(input: {
  config: RuntimeConfig;
  runtimeModel: RuntimeModel;
  generationId: string;
  instanceId: string;
  transaction: StartupTransactionContext;
  startedServiceIds: ReadonlySet<string>;
  allocationPlan?: RuntimeEndpointAllocationPlan;
  server?: Server;
  monitor?: RuntimeServiceMonitor | null;
  updateScheduler?: RuntimeUpdateScheduler | null;
  telemetryExportScheduler?: RuntimeTelemetryExportScheduler | null;
}): Promise<string[]> {
  const failures: string[] = [];
  // Quiesce every transaction-started scheduler before stopping services or
  // restoring generated files. A failed quiescence attempt leaves all later
  // compensations pending rather than racing monitor-driven restarts/writes.
  if (input.transaction.journal.pendingCompensations.includes("stop_schedulers")) {
    try {
      await input.monitor?.stop();
      await input.updateScheduler?.stop();
      await input.telemetryExportScheduler?.stop();
      input.transaction.journal = await advanceStartupTransaction(
        input.transaction.journal,
        input.transaction.journal.phase,
        { completedActions: ["schedulers_stopped"], removeCompensations: ["stop_schedulers"] },
      );
    } catch {
      failures.push("scheduler_stop_failed");
      return failures;
    }
  }

  failures.push(...await compensateTransactionStartedServices(
    input.runtimeModel,
    input.startedServiceIds,
    input.generationId,
    input.config.workspaceRoot,
    input.transaction,
  ));

  failures.push(...await compensateStartupMaterializations(input.transaction, input.runtimeModel.discovered));

  if (input.transaction.journal.pendingCompensations.includes("stop_runtime_instance")) {
    try {
      await markRuntimeInstanceStopped(input.config, input.generationId);
      input.transaction.journal = await advanceStartupTransaction(
        input.transaction.journal,
        input.transaction.journal.phase,
        { completedActions: ["runtime_instance_stopped"], removeCompensations: ["stop_runtime_instance"] },
      );
    } catch {
      failures.push("runtime_instance_stop_failed");
    }
  }

  if (input.transaction.journal.pendingCompensations.includes("close_runtime_api")) {
    try {
      if (input.server?.listening) await closeApiServer(input.server);
      input.transaction.journal = await advanceStartupTransaction(
        input.transaction.journal,
        input.transaction.journal.phase,
        { completedActions: ["runtime_api_closed"], removeCompensations: ["close_runtime_api"] },
      );
    } catch {
      failures.push("runtime_api_close_failed");
    }
  }

  if (input.transaction.journal.pendingCompensations.includes("clear_runtime_ownership")) {
    try {
      const ownership = await findProcessOwnership(input.config.workspaceRoot, "runtime", input.instanceId);
      if (ownership && ownership.generationId !== input.generationId) {
        failures.push("runtime_ownership_generation_mismatch");
      } else {
        if (ownership) {
          await transitionProcessOwnership(
            input.config.workspaceRoot,
            "runtime",
            input.instanceId,
            "stopped",
            "not_running",
            ownership.pid ?? undefined,
          );
        }
        input.transaction.journal = await advanceStartupTransaction(
          input.transaction.journal,
          input.transaction.journal.phase,
          { completedActions: ["runtime_ownership_cleared"], removeCompensations: ["clear_runtime_ownership"] },
        );
      }
    } catch {
      failures.push("runtime_ownership_clear_failed");
    }
  }

  if (input.allocationPlan) {
    const compensation = `release_allocation:${input.allocationPlan.allocationId}`;
    if (input.transaction.journal.pendingCompensations.includes(compensation)) {
      try {
        await releaseRuntimeEndpointAllocation(input.allocationPlan);
        input.transaction.journal = await advanceStartupTransaction(
          input.transaction.journal,
          input.transaction.journal.phase,
          {
            completedActions: [`allocation_released:${input.allocationPlan.allocationId}`],
            removeCompensations: [compensation],
          },
        );
      } catch {
        failures.push("allocation_release_failed");
      }
    }
  }
  return failures;
}

async function rollbackInterruptedStartup(
  config: RuntimeConfig,
  runtimeModel: RuntimeModel,
  recovery: StartupRecoveryInspection,
  transaction: StartupTransactionContext,
): Promise<void> {
  await rehydrateDiscoveredServices(runtimeModel.discovered, {
    workspaceRoot: config.workspaceRoot,
    runtimeGenerationId: recovery.journal!.generationId,
    runtimeInstanceId: recovery.journal!.instanceId,
    allocationRevision: recovery.journal!.allocationRevision,
    adoptServiceIds: new Set(
      recovery.services.filter((service) => service.ownership === "owned").map((service) => service.serviceId),
    ),
  });
  const failures = await compensateRuntimeStartupResources({
    config,
    runtimeModel,
    generationId: recovery.journal!.generationId,
    instanceId: recovery.journal!.instanceId,
    transaction,
    startedServiceIds: new Set(recovery.journal!.startedServiceIds),
    allocationPlan: recovery.allocationPlan ?? undefined,
  });
  if (transaction.journal.pendingCompensations.includes("mark_generation_failed")) {
    try {
      await publishRuntimeGeneration(config, transaction.journal.generationId, { phase: "failed" });
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        transaction.journal.phase,
        {
          completedActions: ["generation_failed"],
          removeCompensations: ["mark_generation_failed"],
        },
      );
    } catch {
      failures.push("generation_failure_publication_failed");
    }
  }
  if (failures.length > 0 || transaction.journal.pendingCompensations.length > 0) {
    transaction.journal = await settleStartupTransaction(transaction.journal, "blocked", {
      failureCode: failures[0] ?? "startup_recovery_incomplete",
    });
    throw new StartupTransactionRecoveryRequiredError(transaction.journal);
  }
  transaction.journal = await settleStartupTransaction(transaction.journal, "rolled_back", {
    completedActions: ["recovery_rollback_completed"],
  });
}

async function routeWorkflowFacadeRequest(
  request: IncomingMessage,
  response: ServerResponse,
  url: URL,
  config: ApiRouteConfig,
  state: WorkflowRunFacadeState,
): Promise<boolean> {
  if (!url.pathname.startsWith("/api/platform/workspaces/")) return false;

  const pathParts = url.pathname.split("/").filter(Boolean).map((part) => decodeURIComponent(part));
  const workspaceId = pathParts[3] ?? "";
  const resource = pathParts[4];
  const context = createWorkflowPlatformContext(request, workspaceId);

  if (!workspaceId || !resource) {
    notFound(response);
    return true;
  }

  if (resource === "workflows") {
    const workflowId = pathParts[5];

    if (request.method === "GET" && pathParts.length === 5) {
      const result = listWorkflowFacadeDefinitions(context, workspaceId, state);
      if (!result.ok) throwWorkflowFacadeError(result);
      writeJson(response, 200, { workflows: result.value });
      return true;
    }

    if (request.method === "GET" && pathParts.length === 6 && workflowId) {
      const result = getWorkflowFacadeDefinition(context, workspaceId, workflowId, state);
      if (!result.ok) throwWorkflowFacadeError(result);
      writeJson(response, 200, { workflow: result.value });
      return true;
    }

    if (request.method === "POST" && pathParts.length === 7 && workflowId && pathParts[6] === "runs") {
      const input = await parseStartWorkflowRunInput(request);
      const result = startWorkflowFacadeRun(context, { workspaceId, workflowId, input }, state);
      if (!result.ok) {
        await appendWorkflowFacadeRuntimeAuditEvent({
          config,
          action: "workflow.run.start",
          routeTemplate: "/api/platform/workspaces/:workspaceId/workflows/:workflowId/runs",
          statusCode: workflowFacadeStatusCode(result.error.code),
          context,
          outcome: "failure",
          workspaceId,
          workflowId,
          reason: result.error.code,
        });
        throwWorkflowFacadeError(result);
      }
      upsertWorkflowRun(state, result.value);
      await appendWorkflowFacadeRuntimeAuditEvent({
        config,
        action: "workflow.run.start",
        routeTemplate: "/api/platform/workspaces/:workspaceId/workflows/:workflowId/runs",
        statusCode: 200,
        context,
        outcome: "success",
        auditEvent: result.auditEvent,
        workspaceId,
        workflowId,
      });
      writeJson(response, 200, { run: result.value, auditEvent: result.auditEvent });
      return true;
    }
  }

  if (resource === "workflow-runs") {
    const runId = pathParts[5];
    const action = pathParts[6];

    if (request.method === "GET" && pathParts.length === 6 && runId) {
      const result = getWorkflowFacadeRun(context, workspaceId, runId, state);
      if (!result.ok) throwWorkflowFacadeError(result);
      writeJson(response, 200, { run: result.value });
      return true;
    }

    if (request.method === "POST" && pathParts.length === 7 && runId && action === "cancel") {
      const result = cancelWorkflowFacadeRun(context, workspaceId, runId, state);
      if (!result.ok) {
        await appendWorkflowFacadeRuntimeAuditEvent({
          config,
          action: "workflow.run.cancel",
          routeTemplate: "/api/platform/workspaces/:workspaceId/workflow-runs/:runId/cancel",
          statusCode: workflowFacadeStatusCode(result.error.code),
          context,
          outcome: "failure",
          workspaceId,
          facadeRunId: runId,
          reason: result.error.code,
        });
        throwWorkflowFacadeError(result);
      }
      upsertWorkflowRun(state, result.value);
      await appendWorkflowFacadeRuntimeAuditEvent({
        config,
        action: "workflow.run.cancel",
        routeTemplate: "/api/platform/workspaces/:workspaceId/workflow-runs/:runId/cancel",
        statusCode: 200,
        context,
        outcome: "success",
        auditEvent: result.auditEvent,
        workspaceId,
        facadeRunId: runId,
      });
      writeJson(response, 200, { run: result.value, auditEvent: result.auditEvent });
      return true;
    }

    if (request.method === "POST" && pathParts.length === 7 && runId && action === "retry") {
      const result = retryWorkflowFacadeRun(context, workspaceId, runId, state);
      if (!result.ok) {
        await appendWorkflowFacadeRuntimeAuditEvent({
          config,
          action: "workflow.run.retry",
          routeTemplate: "/api/platform/workspaces/:workspaceId/workflow-runs/:runId/retry",
          statusCode: workflowFacadeStatusCode(result.error.code),
          context,
          outcome: "failure",
          workspaceId,
          facadeRunId: runId,
          reason: result.error.code,
        });
        throwWorkflowFacadeError(result);
      }
      upsertWorkflowRun(state, result.value);
      await appendWorkflowFacadeRuntimeAuditEvent({
        config,
        action: "workflow.run.retry",
        routeTemplate: "/api/platform/workspaces/:workspaceId/workflow-runs/:runId/retry",
        statusCode: 200,
        context,
        outcome: "success",
        auditEvent: result.auditEvent,
        workspaceId,
        facadeRunId: runId,
      });
      writeJson(response, 200, { run: result.value, auditEvent: result.auditEvent });
      return true;
    }

    if (request.method === "GET" && pathParts.length === 7 && runId && action === "logs") {
      const result = getWorkflowFacadeRun(context, workspaceId, runId, state);
      if (!result.ok) throwWorkflowFacadeError(result);
      assertWorkflowRunFacadeSecretSafe(result.value);
      writeJson(response, 200, { runId: result.value.facadeRunId, logs: result.value.logsSummary ?? { available: false } });
      return true;
    }

    if (request.method === "GET" && pathParts.length === 7 && runId && action === "artifacts") {
      const result = getWorkflowFacadeRun(context, workspaceId, runId, state);
      if (!result.ok) throwWorkflowFacadeError(result);
      assertWorkflowRunFacadeSecretSafe(result.value);
      writeJson(response, 200, { runId: result.value.facadeRunId, artifacts: result.value.artifactsSummary ?? [] });
      return true;
    }
  }

  notFound(response);
  return true;
}

const API_TELEMETRY_BUFFER_LIMIT = 50;
const BROKER_TELEMETRY_TIMEOUT_MS = 800;
const runtimeMutationQueues = new Map<string, Promise<void>>();
const runtimeMutationContext = new AsyncLocalStorage<{ key: string; users: number; release: () => void }>();

async function withRuntimeMutationCoordination<T>(workspaceRoot: string, work: () => Promise<T>): Promise<T> {
  const key = path.resolve(workspaceRoot);
  const inherited = runtimeMutationContext.getStore();
  if (inherited?.key === key && inherited.users > 0) {
    inherited.users += 1;
    try { return await work(); }
    finally {
      inherited.users -= 1;
      if (inherited.users === 0) inherited.release();
    }
  }

  const previous = runtimeMutationQueues.get(key) ?? Promise.resolve();
  let unlock!: () => void;
  const gate = new Promise<void>(resolve => { unlock = resolve; });
  const queued = previous.then(() => gate);
  runtimeMutationQueues.set(key, queued);
  await previous;
  const owner = { key, users: 1, release: () => {
    unlock();
    if (runtimeMutationQueues.get(key) === queued) runtimeMutationQueues.delete(key);
  } };
  try { return await runtimeMutationContext.run(owner, work); }
  finally {
    owner.users -= 1;
    if (owner.users === 0) owner.release();
  }
}

function isMutatingHttpMethod(method: string): boolean {
  return !["GET", "HEAD", "OPTIONS"].includes(method.toUpperCase());
}

/**
 * Operation cancellation is control-plane work: it only flips durable state and
 * aborts the in-flight runner. It must never queue behind the long-running
 * guarded execute it is cancelling, otherwise the execute holds the mutation
 * gate until the work it is waiting to be canceled finishes (#2109).
 */
function isRuntimeMutationCoordinationExempt(request: IncomingMessage): boolean {
  if (request.method !== "POST") return false;
  let pathname: string;
  try {
    pathname = new URL(request.url ?? "/", "http://localhost").pathname;
  } catch {
    return false;
  }
  return /^\/api\/operator\/v2\/operations\/[^/]+\/cancel$/u.test(pathname);
}

function servicePortValue(service: DiscoveredService, lifecycle: ReturnType<typeof getLifecycleState>): number | null {
  const manifestPort = service.manifest.ports?.service;
  if (
    service.manifest.id === SECRETSBROKER_SERVICE_ID &&
    !lifecycle.running &&
    typeof manifestPort === "number" &&
    Number.isInteger(manifestPort) &&
    manifestPort > 0
  ) {
    return manifestPort;
  }

  const runtimePort = lifecycle.runtime.ports.service;
  if (Number.isInteger(runtimePort) && runtimePort > 0) {
    return runtimePort;
  }
  if (typeof manifestPort === "number" && Number.isInteger(manifestPort) && manifestPort > 0) {
    return manifestPort;
  }
  return null;
}

async function readLocalSecretsBrokerTelemetrySignals(
  service: DiscoveredService,
  lifecycle: ReturnType<typeof getLifecycleState>,
): Promise<ServiceTelemetryPreview["signals"]> {
  if (service.manifest.id !== "@secretsbroker") {
    return [];
  }

  const port = servicePortValue(service, lifecycle);
  if (port === null) {
    return [];
  }

  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), BROKER_TELEMETRY_TIMEOUT_MS);
  try {
    const response = await fetch(`http://127.0.0.1:${port}/v1/telemetry`, {
      signal: controller.signal,
    });
    if (!response.ok) {
      return [];
    }
    const payload = (await response.json()) as { signals?: unknown[] };
    return normalizeExternalServiceTelemetrySignals(service.manifest.id, Array.isArray(payload.signals) ? payload.signals : []);
  } catch {
    return [];
  } finally {
    clearTimeout(timeout);
  }
}

async function buildServiceTelemetrySnapshot(
  service: DiscoveredService,
  sharedGlobalEnv: Record<string, string>,
  knownServiceIds: ReadonlySet<string>,
): Promise<ServiceTelemetryPreview> {
  const lifecycle = getLifecycleState(service.manifest.id);
  const healthHistory = await readServiceHealthHistory(service);
  const latestHealth = healthHistory.transitions.at(-1);
  const health: ServiceHealthResult = latestHealth
    ? {
        type: latestHealth.checkType,
        healthy: latestHealth.status === "healthy",
        detail: latestHealth.detail,
      }
    : service.manifest.role === "provider"
      ? {
          type: "provider",
          healthy: lifecycle.installed && lifecycle.configured,
          detail: lifecycle.installed && lifecycle.configured
            ? "Provider is installed and configured."
            : "Provider is not ready.",
        }
      : {
          type: service.manifest.healthcheck?.type ?? "unknown",
          healthy: service.manifest.healthcheck?.type === "process" && lifecycle.running,
          detail: lifecycle.running
            ? "No passive health observation has been recorded."
            : "Service is not running.",
        };
  const updateState = await readServiceUpdateState(service);
  const telemetry = buildServiceTelemetryPreview(service, lifecycle, health, healthHistory, knownServiceIds, updateState);
  const externalSignals = await readLocalSecretsBrokerTelemetrySignals(service, lifecycle);
  return externalSignals.length > 0 ? { ...telemetry, signals: [...telemetry.signals, ...externalSignals] } : telemetry;
}

async function buildRuntimeTelemetrySnapshot(
  config: Pick<ApiRouteConfig, "servicesRoot">,
  apiRequestTelemetry: ApiRequestTelemetryPreview[],
  getApiRequestTelemetryDroppedCount: () => number,
  continuousExportState?: TelemetryContinuousExportRuntimeState | null,
): Promise<RuntimeTelemetryPreview> {
  const runtimeModel = await loadRuntimeModel(config.servicesRoot);
  const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
  const knownServiceIds = new Set(runtimeModel.discovered.map((service) => service.manifest.id));
  const services = await Promise.all(
    runtimeModel.discovered.map(async (service) => {
      return buildServiceTelemetrySnapshot(service, sharedGlobalEnv, knownServiceIds);
    }),
  );

  return buildRuntimeTelemetryPreview(services, apiRequestTelemetry, {
    capacity: API_TELEMETRY_BUFFER_LIMIT,
    droppedCount: getApiRequestTelemetryDroppedCount(),
  }, process.env, continuousExportState);
}

async function runSecretsBrokerBootstrapStage<T>(
  errorCode: string,
  action: () => Promise<T>,
): Promise<T> {
  try {
    return await action();
  } catch (error) {
    if (error instanceof ApiError) throw error;
    if (error instanceof SecretsBrokerBootstrapError) {
      throw new ApiError(
        error.code,
        503,
        "Secrets Broker key bootstrap did not complete.",
      );
    }
    throw new ApiError(
      errorCode,
      503,
      "Secrets Broker first-run bootstrap stage did not complete.",
    );
  }
}

function createDurableOperationService(config: ApiRouteConfig): McpOperationService {
  return new McpOperationService({
    workspaceRoot: config.workspaceRoot,
    afterDurableClaim: config.mcpPolicyTestHooks?.afterDurableClaim,
    afterCancellationAccepted: config.mcpPolicyTestHooks?.afterCancellationAccepted,
    beforeTerminalStage: config.mcpPolicyTestHooks?.beforeTerminalStage,
    recoverDetached: async (operation) => {
      if (!operation.guardedExecutionId) {
        return {
          status: "unknown_after_crash",
          phase: "unknown_after_crash",
          progress: 100,
          summary: "The durable operation has no persisted guarded execution result after runtime recovery.",
        };
      }
      const completed = await readMcpGuardedActionExecution({
        workspaceRoot: config.workspaceRoot,
        executionId: operation.guardedExecutionId,
        expectedCorrelationId: operation.correlationId,
      });
      if (!completed) {
        return {
          status: "unknown_after_crash",
          phase: "unknown_after_crash",
          progress: 100,
          summary: "The durable operation has no authoritative guarded result after runtime recovery.",
        };
      }
      return {
        status: completed.status === "skipped" || completed.status === "replayed"
          ? "skipped"
          : completed.ok
            ? "succeeded"
            : "failed",
        phase: completed.status === "replayed" ? "replayed" : "guarded_result_reconciled",
        progress: 100,
        summary: completed.summary,
      };
    },
  });
}

async function operatorV2ServiceRemovalInspection(config: ApiRouteConfig, serviceId: string) {
  const model = await loadRuntimeModel(config.servicesRoot);
  const service = model.registry.getById(serviceId);
  if (!service) throw new ApiError("service_not_found", 404, "The requested service is not available.");
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  const generation = config.runtimeGenerationId ?? config.operatorProjectionInstanceId;
  if (config.runtimeShutdownSlot?.stopping) {
    return { reasonCode: "source_unavailable" as const, revision: null, definitionRevision, generation };
  }
  const inspection = await inspectServiceRemoval({
    servicesRoot: config.servicesRoot, workspaceRoot: config.workspaceRoot, service, definitionRevision, generation,
    allocationId: config.endpointAllocationPlan?.allocationId ?? null,
    dependents: model.graph.getServiceDependencies(serviceId).dependents,
  });
  return { ...inspection, definitionRevision, generation };
}

async function assertOperatorV2RemovalPermission(
  request: IncomingMessage, auth: RuntimeAuthPolicyStatus, config: ApiRouteConfig, authorization: McpHttpAuthorization,
): Promise<void> {
  assertMcpHostAllowed(request, config.mcpHttpIdentity);
  assertMcpOriginAllowed(request, config.mcpHttpIdentity);
  const actor = permissionActorFromRuntimeAuth(auth);
  const { permission } = getDurableHttpMutationPolicy("service-registration");
  if (!actorHasPermission(actor, "workspace:read") || !actorHasPermission(actor, permission)) {
    throw new ApiError("permission_denied", 403, "Service removal permission is required.");
  }
  await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot,
    operatingMode: "guarded", authorization, action: SERVICE_REMOVAL_ACTION });
}

async function submitOperatorV2Removal(input: {
  request: IncomingMessage;
  auth: RuntimeAuthPolicyStatus;
  authorization: McpHttpAuthorization;
  config: ApiRouteConfig;
  serviceId: string;
  requestBody: Record<string, unknown>;
  executing: boolean;
}) {
  const { request, auth, authorization, config, serviceId, requestBody, executing } = input;
  const action = SERVICE_REMOVAL_ACTION;
  await assertOperatorV2RemovalPermission(request, auth, config, authorization);
  try { validateServiceId(serviceId, "operator selection"); }
  catch { throw new ApiError("invalid_request", 400, "Invalid service selection."); }
  const { permission, sensitive } = getDurableHttpMutationPolicy("service-registration");
  if (executing) {
    await enforcePermission({
      workspaceRoot: config.workspaceRoot, actor: permissionActorFromRuntimeAuth(auth), permission, sensitive,
      confirmed: requestBody.confirm === true, method: "POST", serviceId,
      routeTemplate: "/api/operator/v2/services/:id/execute", subject: action,
    });
  }
  const fields = executing
    ? ["actionId", "confirm", "confirmationId", "confirmationResponse", "expectedRevision", "idempotencyKey", "planId"]
    : ["actionId", "definitionRevision", "expectedRevision", "input"];
  const previewInput = requestBody.input;
  if (!executing && (!previewInput || typeof previewInput !== "object" || Array.isArray(previewInput) ||
      Object.keys(previewInput).length !== 1 || (previewInput as Record<string, unknown>).retainData !== true)) {
    throw new ApiError("invalid_request", 400, "Service removal requires retainData to be true.");
  }
  if (request.method !== "POST" || requestBody.actionId !== action || Object.keys(requestBody).length !== fields.length ||
      fields.some(key => key !== "confirm" && key !== "input" && (typeof requestBody[key] !== "string" || requestBody[key] === ""))) {
    throw new ApiError("invalid_request", 400, "Service removal request fields are invalid.");
  }
  const body = requestBody as Record<"definitionRevision" | "expectedRevision" | "idempotencyKey" |
    "confirmationId" | "confirmationResponse" | "planId", string>;
  const parameters = { serviceId };
  const operationService = createDurableOperationService(config);
  const requestFingerprint = operatorV2MutationRequestFingerprint(requestBody, authorization, {
    workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot), serviceId,
  });
  if (executing) {
    const existing = await operationService.findGuardedExecutionClaim({ authorization, action, requestFingerprint,
      guardedExecutionId: guardedActionExecutionId(authorization.actor.actorId, authorization.actor.clientId, body.idempotencyKey) });
    if (existing) return { kind: "accepted", operation: buildOperatorV2Operation(existing.operation) };
  }

  const inspect = () => operatorV2ServiceRemovalInspection(config, serviceId);
  const initial = await inspect();
  if (initial.reasonCode === "source_unavailable") throw new ApiError("source_unavailable", 503, "The service removal source is unavailable.");
  if (initial.reasonCode === "platform_unsupported") throw new ApiError("unsupported_capability", 422, "Private service custody is unavailable on this platform.");
  if (!initial.revision) throw new ApiError("dependency_blocked", 422, "The service is not eligible for removal.");
  if (body.expectedRevision !== initial.revision || !executing && body.definitionRevision !== initial.definitionRevision) {
    throw new ApiError("revision_conflict", 409, "The service removal revision is stale.");
  }
  const facade: McpGuardedActionFacade = {
    preflight: async () => {
      const current = await inspect();
      return { action, targets: [serviceId], effects: [...serviceRemovalEffects],
        executable: current.revision !== null, skippedReason: current.reasonCode,
        revision: current.revision ?? undefined };
    },
    snapshot: async () => {
      const state = getLifecycleState(serviceId);
      return [{ serviceId, installed: state.installed, configured: state.configured, running: state.running }];
    },
    execute: async (_action, _parameters, approved) => {
      if (approved.revision !== body.expectedRevision) throw new ApiError("binding_stale", 409, "The removal revision changed.");
      await detachServiceForRemoval({ workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot,
        serviceId, expectedRevision: body.expectedRevision, inspect });
      return { ok: true, status: "succeeded", targets: [serviceId], effects: [...serviceRemovalEffects],
        summary: "Removed the service from active discovery and retained its original tree.",
        resultingState: [{ serviceId, installed: false, configured: false, running: false }] };
    },
  };
  const guarded = { workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, facade, action } as const;
  if (!executing) {
    const preview = await invokeMcpGuardedAction({ ...guarded, parameters: { ...parameters, execute: false } });
    if (!preview.preflight.executable || (await inspect()).revision !== body.expectedRevision) {
      throw new ApiError("revision_conflict", 409, "The service removal revision is stale.");
    }
    return buildOperatorV2Preview({ serviceId, actionId: action, definitionRevision: initial.definitionRevision,
      expectedRevision: initial.revision, generation: initial.generation, modelEpoch: initial.generation,
      planId: preview.preflight.planId, targets: preview.preflight.targets, effects: [...serviceRemovalEffects],
      confirmationId: preview.confirmation.id, confirmationPhrase: preview.confirmation.confirmationPhrase ?? null,
      confirmationExpiresAt: preview.confirmation.expiresAt, expiresAt: preview.confirmation.expiresAt! });
  }
  const binding = await readGuardedConfirmationPlan({ workspaceRoot: config.workspaceRoot, authorization, action,
    confirmationId: body.confirmationId, confirmationPhrase: body.confirmationResponse, planId: body.planId });
  if (binding.parameters.serviceId !== serviceId) throw new ApiError("binding_stale", 409, "The original service binding changed.");
  const execution = { ...parameters, execute: true, idempotencyKey: body.idempotencyKey,
    confirmationId: body.confirmationId, confirmationPhrase: body.confirmationResponse };
  const preflight = await preflightMcpGuardedActionExecution({ ...guarded, parameters: execution,
    hasDurableClaim: guardedExecutionId => operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }) });
  const submission = await operationService.submit({ authorization, action, targetIds: [serviceId],
    guardedExecutionId: preflight.guardedExecutionId, requestFingerprint, cancellationSupported: false,
    alwaysAccept: true, deduplicateByGuardedExecution: true,
    execute: (signal, reportProgress, correlationId) => runtimeMutationContext.exit(() =>
      withRuntimeMutationCoordination(config.workspaceRoot, () =>
        invokeMcpGuardedAction({ ...guarded, parameters: execution, signal, reportProgress, correlationId }))),
  });
  if (submission.kind !== "accepted") throw new ApiError("invalid_request", 400, "Durable removal submission was not accepted.");
  return { kind: "accepted", operation: buildOperatorV2Operation(submission.payload.operation) };
}

async function submitOperatorV2UpdateInstall(input: {
  request: IncomingMessage; auth: RuntimeAuthPolicyStatus; authorization: McpHttpAuthorization;
  config: ApiRouteConfig; runtimeModel: RuntimeModel; service: DiscoveredService;
  body: Record<string, unknown>; executing: boolean;
}) {
  const { request, auth, authorization, config, runtimeModel, service, body, executing } = input;
  const action = "update_install" as const;
  const serviceId = service.manifest.id;
  if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:update")) {
    throw new ApiError("permission_denied", 403, "Update permission is required.");
  }
  await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action });
  const fields = executing ? "confirmationId,confirmationResponse,expectedRevision,idempotencyKey,planId"
    : "actionId,definitionRevision,expectedRevision,input";
  if (request.method !== "POST" || Object.keys(body).sort().join(",") !== fields ||
      (executing ? ["confirmationId", "confirmationResponse", "expectedRevision", "idempotencyKey", "planId"]
        : ["definitionRevision", "expectedRevision"]).some(key => typeof body[key] !== "string" || !body[key])) {
    throw new ApiError("invalid_request", 400, "Update installation fields are invalid.");
  }
  const operationService = createDurableOperationService(config);
  const requestFingerprint = operatorV2MutationRequestFingerprint(body, authorization, {
    workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot), serviceId,
  });
  if (executing) {
    const existing = await operationService.findGuardedExecutionClaim({ authorization, action, requestFingerprint,
      guardedExecutionId: guardedActionExecutionId(authorization.actor.actorId, authorization.actor.clientId, body.idempotencyKey as string) });
    if (existing) return { kind: "accepted", operation: buildOperatorV2Operation(existing.operation) };
  }
  const definitionRevision = await buildServiceMutationDefinitionRevision(service);
  if (!executing && body.definitionRevision !== definitionRevision) throw new ApiError("revision_conflict", 409, "The service definition is stale.");
  let candidateId: string | null = null;
  if (!executing) {
    const selection = body.input as Record<string, unknown> | null;
    if (!selection || typeof selection !== "object" || Array.isArray(selection) ||
        Object.keys(selection).join(",") !== "candidateId" || typeof selection.candidateId !== "string") {
      throw new ApiError("invalid_request", 400, "Update installation requires exactly one candidateId.");
    }
    candidateId = operatorV2UpdateCandidateId(await readOperatorV2UpdateState(service));
    if (!candidateId || selection.candidateId !== candidateId) throw new ApiError("revision_conflict", 409, "The update candidate is stale or unavailable.");
  }
  const underlying = createMcpGuardedActionFacade(runtimeModel, config);
  const freshFacade = async () => createMcpGuardedActionFacade(await loadRuntimeModel(config.servicesRoot), config);
  const facade: McpGuardedActionFacade = { ...underlying, preflight: async (requested, parameters) => {
    const plan = await (await freshFacade()).preflight(requested, parameters);
    if (plan.revision !== body.expectedRevision) throw new ApiError("revision_conflict", 409, "The verified update candidate changed.");
    if (candidateId && operatorV2UpdateCandidateId(await readOperatorV2UpdateState(service)) !== candidateId) {
      throw new ApiError("revision_conflict", 409, "The update candidate changed.");
    }
    return plan;
  }, execute: async (requested, parameters, approved, options) =>
    (await freshFacade()).execute(requested, parameters, approved, options),
  };
  const parameters = { serviceId };
  const current = await facade.preflight(action, parameters);
  if (!current.executable) throw new ApiError("dependency_blocked", 409, "The update install policy is not satisfied.");
  const guarded = { workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, facade, action } as const;
  try {
    if (!executing) {
      const preview = await invokeMcpGuardedAction({ ...guarded, parameters: { ...parameters, execute: false } });
      return buildOperatorV2Preview({ serviceId, actionId: action, definitionRevision,
        expectedRevision: body.expectedRevision as string, generation: config.runtimeGenerationId ?? "generation-1",
        modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1", planId: preview.preflight.planId,
        targets: preview.preflight.targets, effects: operatorV2Effects(action, preview.preflight.effects),
        confirmationId: preview.confirmation.id, confirmationPhrase: preview.confirmation.confirmationPhrase ?? null,
        confirmationExpiresAt: preview.confirmation.expiresAt, expiresAt: preview.confirmation.expiresAt! });
    }
    const binding = await readGuardedConfirmationPlan({ workspaceRoot: config.workspaceRoot, authorization, action,
      confirmationId: body.confirmationId as string, confirmationPhrase: body.confirmationResponse as string, planId: body.planId as string });
    if (binding.parameters.serviceId !== serviceId || Object.keys(binding.parameters).join(",") !== "serviceId") {
      throw new ApiError("binding_stale", 409, "The original update service binding changed.");
    }
    const execution = { ...parameters, execute: true, idempotencyKey: body.idempotencyKey as string,
      confirmationId: body.confirmationId as string, confirmationPhrase: body.confirmationResponse as string };
    const preflight = await preflightMcpGuardedActionExecution({ ...guarded, parameters: execution,
      hasDurableClaim: guardedExecutionId => operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }) });
    const submission = await operationService.submit({ authorization, action, targetIds: [serviceId],
      guardedExecutionId: preflight.guardedExecutionId, requestFingerprint, cancellationSupported: false,
      alwaysAccept: true, deduplicateByGuardedExecution: true,
      execute: (signal, reportProgress, correlationId) => runtimeMutationContext.exit(() =>
        withRuntimeMutationCoordination(config.workspaceRoot, () =>
          invokeMcpGuardedAction({ ...guarded, parameters: execution, signal, reportProgress, correlationId }))),
    });
    if (submission.kind !== "accepted") throw new ApiError("invalid_request", 400, "Durable update submission was not accepted.");
    return { kind: "accepted", operation: buildOperatorV2Operation(submission.payload.operation) };
  } catch (error) {
    if (error instanceof ApiError) throw error;
    throw durableLifecycleOperationError(error) ?? error;
  }
}

async function routeRequestWithoutMutationCoordination(
  request: IncomingMessage,
  response: ServerResponse,
  config: ApiRouteConfig,
  workflowRunFacadeState: WorkflowRunFacadeState,
  apiRequestTelemetry: ApiRequestTelemetryPreview[],
  getApiRequestTelemetryDroppedCount: () => number,
  getTelemetryContinuousExportState: () => TelemetryContinuousExportRuntimeState | null,
): Promise<void> {
  const url = new URL(request.url ?? "/", "http://127.0.0.1");
  const method = request.method ?? "GET";
  const localAuth = await loadLocalAuthMaterial({ workspaceRoot: config.workspaceRoot });
  const auth = resolveRuntimeRequestAuth(request, {
    bindHost: config.bindHost,
    forceSso: localAuth.forceSso,
    localTokenConfigured: localAuth.localTokenConfigured,
    localOperatorConfigured: localAuth.localOperatorConfigured,
    firstRunPending: localAuth.firstRunPending,
    credentialsAcknowledged: localAuth.credentialsAcknowledged,
    verifyLocalSecret: provided => localAuth.verifyLocalSecret(provided)
      || verifyLocalTuiSession(operatorSessionBinding(config), provided, request),
  });
  if (
    !isUnauthenticatedRuntimeRoute(method, url.pathname) &&
    !isMcpOwnedAuthenticationRoute(url.pathname) &&
    auth.policy.remoteAuthRequired &&
    !auth.actor.authenticated
  ) {
    await rejectUnauthorizedRemoteRequest(request, config, auth);
  }

  if (await routeWorkflowFacadeRequest(request, response, url, config, workflowRunFacadeState)) {
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/health") {
    writeJson(response, 200, createHealthResponse(config.version));
    return;
  }

  if (request.method === "GET" && url.pathname === MCP_PROTECTED_RESOURCE_METADATA_PATH) {
    try {
      assertMcpHostAllowed(request, config.mcpHttpIdentity);
      writeJson(response, 200, createMcpProtectedResourceMetadata(config.mcpHttpIdentity));
    } catch (error) {
      if (error instanceof McpHttpPolicyError) {
        writeMcpPolicyError(response, error);
        return;
      }
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/mcp/info") {
    let operatingMode;
    try {
      operatingMode = assertMcpTransportEnabled(config.mcpHttpIdentity);
      assertMcpHostAllowed(request, config.mcpHttpIdentity);
    } catch (error) {
      if (error instanceof McpHttpPolicyError) {
        writeMcpPolicyError(response, error);
        return;
      }
      throw error;
    }
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(
      response,
      200,
      getServiceLassoMcpCapabilities({
        ...runtimeModel,
        version: config.version,
        workspaceRoot: config.workspaceRoot,
        sharedGlobalEnv: collectRuntimeGlobalEnv(runtimeModel.registry.list()),
        guardedActionFacade: createMcpGuardedActionFacade(runtimeModel, config),
        mcpOperatingMode: operatingMode,
      }, { operatingMode }),
    );
    return;
  }

  if ((request.method === "GET" || request.method === "DELETE") && url.pathname === "/api/mcp") {
    try {
      assertMcpTransportEnabled(config.mcpHttpIdentity);
      assertMcpHostAllowed(request, config.mcpHttpIdentity);
    } catch (error) {
      if (error instanceof McpHttpPolicyError) {
        writeMcpPolicyError(response, error);
        return;
      }
      throw error;
    }
    response.setHeader("allow", "POST");
    writeJson(response, 405, {
      error: "method_not_allowed",
      message: "Use POST /api/mcp for MCP Streamable HTTP requests. Use GET /api/mcp/info for discovery metadata.",
      statusCode: 405,
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/mcp") {
    let authorization: McpHttpAuthorization | undefined;
    let parsedBody: unknown;
    let operatingMode;
    try {
      operatingMode = assertMcpTransportEnabled(config.mcpHttpIdentity);
      assertMcpJsonContentType(request);
      authorization = await authorizeMcpHttpRequest(request, auth, config.mcpHttpIdentity);
      assertMcpRateLimit(config.mcpRateLimiter, authorization, config.mcpHttpIdentity);
      parsedBody = await readJsonBody(request, { maxBytes: MCP_MAX_REQUEST_BODY_BYTES });
      assertMcpOperatingModeAllowsRequest(parsedBody, config.mcpHttpIdentity);
      assertMcpScopes(authorization, requiredMcpScopesForRequest(parsedBody));
    } catch (error) {
      if (error instanceof McpHttpPolicyError) {
        try {
          await recordMcpAuthorizationAudit(config, request, "failure", error.statusCode, authorization, error.code, parsedBody);
        } catch (auditError) {
          writeMcpPolicyError(
            response,
            auditError instanceof McpHttpPolicyError
              ? auditError
              : new McpHttpPolicyError("mcp_audit_unavailable", 503),
          );
          return;
        }
        writeMcpPolicyError(response, error);
        return;
      }
      if (error instanceof ApiError && (error.code === "payload_too_large" || error.code === "invalid_json")) {
        const policyError = new McpHttpPolicyError(
          error.code === "payload_too_large" ? "mcp_payload_too_large" : "mcp_invalid_json",
          error.statusCode,
        );
        try {
          await recordMcpAuthorizationAudit(config, request, "failure", policyError.statusCode, authorization, policyError.code);
        } catch (auditError) {
          writeMcpPolicyError(
            response,
            auditError instanceof McpHttpPolicyError
              ? auditError
              : new McpHttpPolicyError("mcp_audit_unavailable", 503),
          );
          return;
        }
        writeMcpPolicyError(response, policyError);
        return;
      }
      throw error;
    }
    try {
      await recordMcpAuthorizationAudit(config, request, "success", 200, authorization);
    } catch (auditError) {
      writeMcpPolicyError(
        response,
        auditError instanceof McpHttpPolicyError
          ? auditError
          : new McpHttpPolicyError("mcp_audit_unavailable", 503),
      );
      return;
    }
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    await handleServiceLassoMcpStreamableHttpRequest(
      {
        ...runtimeModel,
        version: config.version,
        workspaceRoot: config.workspaceRoot,
        sharedGlobalEnv: collectRuntimeGlobalEnv(runtimeModel.registry.list()),
        guardedActionFacade: createMcpGuardedActionFacade(runtimeModel, config),
        mcpOperatingMode: operatingMode,
      },
      request,
      response,
      parsedBody,
      authorization,
      operatingMode,
    );
    return;
  }

  if (url.pathname === "/api/operator/v2" || url.pathname.startsWith("/api/operator/v2/")) {
    const requestId = randomUUID();
    if ((request.method === "GET" || request.method === "POST") && url.pathname.startsWith("/api/operator/v2/operations/")) {
      const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
      if (!authorization) return;
      const parts = url.pathname.split("/").filter(Boolean);
      const operationId = decodeURIComponent(parts[4] ?? "");
      if (request.method === "GET" && parts.length === 5 && /^sro_[a-f0-9]{32}$/.test(operationId)) {
        const operation = await readRemoteServiceRegistrationOperation({
          workspaceRoot: config.workspaceRoot,
          actor: permissionActorFromRuntimeAuth(auth),
          operationId,
        });
        writeJson(response, 200, operatorV2Envelope({ operation: projectOperatorV2RegistrationOperation(operation) }, requestId));
        return;
      }
      const operationService = createDurableOperationService(config);
      if (request.method === "POST" && parts.length === 6 && parts[5] === "cancel") {
        const current = await operationService.get(operationId, authorization);
        const cancelAuthorization = isOperatorV2RuntimeAction(current.operation.action)
          ? await authorizeOperatorV2RuntimeRequest(request, response, auth, config) : authorization;
        if (!cancelAuthorization) return;
        const payload = await operationService.cancel(operationId, cancelAuthorization);
        const operation = buildOperatorV2FleetOperation(payload.operation);
        writeJson(response, 200, operatorV2Envelope({ operationId: operation.operationId, actionId: operation.actionId, status: payload.cancellation.result }, requestId));
        return;
      }
      if (request.method === "GET" && parts.length === 5) {
        const payload = await operationService.get(operationId, authorization);
        const operation = buildOperatorV2FleetOperation(payload.operation);
        writeJson(response, 200, operatorV2Envelope({ operation }, requestId));
        return;
      }
    }
    if (request.method === "GET" && url.pathname === "/api/operator/v2/discovery") {
      if (url.searchParams.getAll("metadata").length > 1 ||
          url.searchParams.has("metadata") && url.searchParams.get("metadata") !== "cas" ||
          url.searchParams.getAll("mutations").length > 1 ||
          url.searchParams.has("mutations") && url.searchParams.get("mutations") !== "cas" ||
          url.searchParams.getAll("plans").length > 1 ||
          url.searchParams.has("plans") && (url.searchParams.get("plans") !== "queue" || url.searchParams.get("mutations") !== "cas")) throw new ApiError("invalid_request", 400, "Invalid discovery negotiation.");
      writeJson(response, 200, operatorV2Envelope(buildOperatorV2Discovery(auth.actor.permissions, {
        metadataCas: url.searchParams.get("metadata") === "cas",
        mutationsCas: url.searchParams.get("mutations") === "cas",
        queuePlans: url.searchParams.get("plans") === "queue",
      }), requestId));
      return;
    }
    if (request.method === "GET" && url.pathname === "/api/operator/v2/certificates") {
      if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
      if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "workspace:read")) {
        throw new ApiError("permission_denied", 403, "Read permission is required.");
      }
      if (url.search) throw new ApiError("invalid_request", 400, "No parameters accepted.");
      const model = await loadRuntimeModel(config.servicesRoot);
      const provider = model.registry.getById("@localcert");
      writeJson(response, 200, operatorV2Envelope(await certificateInventory(provider?.serviceRoot), requestId));
      return;
    }

    if (request.method === "GET" && (url.pathname === "/api/operator/v2/stack-runtime" || url.pathname === "/api/operator/v2/resource-samples")) {
      if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
      const actor = permissionActorFromRuntimeAuth(auth);
      if (!actorHasPermission(actor, "workspace:read")) {
        throw new ApiError("permission_denied", 403, "Read permission is required.");
      }
      const ids = url.searchParams.getAll("serviceId");
      let validIds = true;
      try { ids.forEach(id => validateServiceId(id, "operator selection")); } catch { validIds = false; }
      if ([...url.searchParams.keys()].some(key => key !== "serviceId") || ids.length > 25 ||
          new Set(ids).size !== ids.length || !validIds) {
        throw new ApiError("invalid_request", 400, "Invalid service selection.");
      }
      const model = await loadRuntimeModel(config.servicesRoot);
      if (ids.some(id => !model.registry.getById(id))) throw new ApiError("invalid_request", 400, "Invalid service selection.");
      if (url.pathname === "/api/operator/v2/resource-samples") {
        const services = ids.map(id => model.registry.getById(id)!);
        writeJson(response, 200, operatorV2Envelope(await resourceSamples(services), requestId));
        return;
      }
      const entitled = actorHasPermission(actor, "*");
      const [operations, history, setupBlocked] = await Promise.all([
        entitled ? readPassiveMcpOperations(config.workspaceRoot).catch(() => null) : Promise.resolve(null),
        readOperatorInbox(config.workspaceRoot, { strict: true }).catch(() => null),
        config.baselineServiceIds && ids.some(id => config.baselineServiceIds?.has(id) && !isSetupBootstrapService(id))
          ? readRuntimeSetupStatus({ workspaceRoot: config.workspaceRoot, bindHost: config.bindHost })
            .then(shouldBlockNormalAutostart, () => undefined)
          : undefined,
      ]);
      const observedAt = new Date();
      const incidents: Array<{ at: string; serviceId: string; kind: "health_failed" | "operation_failed" | "operation_active" | "service_stopped" }> = [];
      for (const item of history?.items ?? []) {
        const serviceId = item.relatedTarget?.serviceId;
        if (!serviceId || !ids.includes(serviceId) || item.visibility !== "visible") continue;
        if (item.source !== "service" || !Number.isFinite(Date.parse(item.createdAt)) || Date.parse(item.createdAt) > observedAt.getTime()) continue;
        if (item.dedupeKey.startsWith("service:health.unhealthy:") || item.dedupeKey.startsWith("service:health.degraded:")) {
          incidents.push({ at: new Date(item.createdAt).toISOString(), serviceId, kind: "health_failed" });
        } else if (item.dedupeKey.startsWith("service:lifecycle.failed:")) {
          incidents.push({ at: new Date(item.createdAt).toISOString(), serviceId, kind: "operation_failed" });
        }
      }
      for (const operation of operations ?? []) {
        if (!Number.isFinite(Date.parse(operation.updatedAt)) || Date.parse(operation.updatedAt) > observedAt.getTime()) continue;
        const active = ["queued", "running", "cancelling"].includes(operation.status);
        if (!active && operation.status !== "failed") continue;
        for (const serviceId of operation.targetIds.filter(id => ids.includes(id))) {
          incidents.push({ at: new Date(operation.updatedAt).toISOString(), serviceId, kind: active ? "operation_active" : "operation_failed" });
        }
      }
      for (const serviceId of ids) {
        const lifecycle = getLifecycleState(serviceId);
        const finished = Date.parse(lifecycle.runtime.finishedAt ?? "");
        if (!lifecycle.running && lifecycle.runtime.lastTermination === "crashed" && Number.isFinite(finished) && finished <= observedAt.getTime()) {
          incidents.push({ at: new Date(finished).toISOString(), serviceId, kind: "service_stopped" });
        }
      }
      incidents.sort((a, b) => b.at.localeCompare(a.at));
      writeJson(response, 200, operatorV2Envelope({
        observedAt: observedAt.toISOString(),
        coreUptimeMs: Math.max(0, Math.floor(performance.now() - config.runtimeStartedMonotonic)),
        activeOperations: operations === null ? null : { scope: "workspace", count: operations.filter(op => ["queued", "running", "cancelling"].includes(op.status)).length },
        rows: ids.map(serviceId => {
          const lifecycle = getLifecycleState(serviceId);
          const start = Date.parse(lifecycle.runtime.startedAt ?? "");
          const service = model.registry.getById(serviceId);
          return { serviceId,
            stackIntent: service ? stackServiceIntent(service, lifecycle, config, setupBlocked) : undefined,
            uptimeMs: lifecycle.running && Number.isFinite(start) ? Math.max(0, observedAt.getTime() - start) : null,
            restartCount: lifecycle.runtime.metrics.launchCount > 0 || lifecycle.lastAction !== null ? lifecycle.runtime.metrics.restartCount : null,
          };
        }),
        incidents: history === null || (entitled && operations === null) ? null : incidents.slice(0, 12),
      }, requestId));
      return;
    }
    if (request.method === "GET" && url.pathname === "/api/operator/v2/health-check-samples") {
      if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
      await enforcePermission({
        workspaceRoot: config.workspaceRoot,
        actor: permissionActorFromRuntimeAuth(auth), permission: "workspace:read",
        method: "GET", routeTemplate: "/api/operator/v2/health-check-samples", subject: "read_overview",
      });
      const ids = url.searchParams.getAll("serviceId");
      let validIds = true;
      try { ids.forEach(id => validateServiceId(id, "operator selection")); } catch { validIds = false; }
      if ([...url.searchParams.keys()].some(key => key !== "serviceId") || ids.length < 1 || ids.length > 25 ||
          new Set(ids).size !== ids.length || !validIds) {
        throw new ApiError("invalid_request", 400, "Invalid service selection.");
      }
      const model = await loadRuntimeModel(config.servicesRoot);
      const selected = ids.map(id => model.registry.getById(id));
      if (selected.some(service => !service)) throw new ApiError("invalid_request", 400, "Invalid service selection.");
      const env = collectRuntimeGlobalEnv(model.registry.list());
      const observedAt = new Date();
      writeJson(response, 200, operatorV2Envelope({
        observedAt: observedAt.toISOString(), windowSeconds: 900,
        rows: selected.map(service => config.healthCheckSamples.row(service!, getLifecycleState(service!.manifest.id), env, observedAt)),
      }, requestId));
      return;
    }
    // Read projections share the discovery's general-read boundary. Audit and telemetry require additional entitlements.
    if (["GET", "PATCH"].includes(request.method ?? "") && !url.pathname.endsWith("/discovery")) {
      if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
      if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "workspace:read")) throw new ApiError("permission_denied", 403, "Read permission is required.");
    }
    const projectionBinding = JSON.stringify({ workspace: path.resolve(config.workspaceRoot), services: path.resolve(config.servicesRoot), instance: config.operatorProjectionInstanceId, generation: config.runtimeGenerationId, actor: auth.actor, route: url.pathname, query: [...url.searchParams].filter(([key]) => key !== "cursor") });
    if (url.pathname === "/api/operator/v2/catalog" || url.pathname.startsWith("/api/operator/v2/catalog/")) {
      assertMcpHostAllowed(request, config.mcpHttpIdentity);
      assertMcpOriginAllowed(request, config.mcpHttpIdentity);
      const context = { workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot,
        generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId,
        catalogUrl: config.serviceCatalogUrl, githubApiBaseUrl: config.serviceCatalogGithubApiBaseUrl };
      response.setHeader("cache-control", "no-store");
      if (request.method === "GET" && url.pathname === "/api/operator/v2/catalog") {
        validateProjectionQuery(url.searchParams);
        const rows = await projectionSource(listOperatorV2Catalog(context));
        writeJson(response, 200, operatorV2Envelope(projectionPage(rows, url.searchParams, projectionBinding), requestId));
        return;
      }
      const route = /^\/api\/operator\/v2\/catalog\/((?:@|%40)?[A-Za-z0-9][A-Za-z0-9._-]{0,127})\/install\/(availability|preview|execute)$/.exec(url.pathname);
      if (!route || request.method !== (route[2] === "availability" ? "GET" : "POST") || url.searchParams.size) {
        throw new ApiError("invalid_request", 400, "Invalid catalog install route.");
      }
      const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
      if (!authorization) return;
      const actor = permissionActorFromRuntimeAuth(auth);
      const policy = getServiceLifecycleActionPolicy("install")!;
      const data = await handleOperatorV2CatalogInstall({ context, authorization, operationService: createDurableOperationService(config),
        packageId: decodeURIComponent(route[1]), mode: route[2] as "availability" | "preview" | "execute",
        coordinateInstall: work => runtimeMutationContext.exit(() => withRuntimeMutationCoordination(config.workspaceRoot, work)),
        body: request.method === "POST" ? await readJsonBody(request) : undefined,
        enforceInstall: async confirmed => {
          if (!actorHasPermission(actor, policy.permission)) throw new ApiError("permission_denied", 403, "Install permission is required.");
          if (confirmed) await enforcePermission({ workspaceRoot: config.workspaceRoot, actor, ...policy, confirmed,
            method: "POST", routeTemplate: "/api/operator/v2/catalog/:packageId/install/execute", subject: "catalog_install" });
        },
      });
      writeJson(response, 200, operatorV2Envelope(data, requestId));
      return;
    }
    if (url.pathname === "/api/operator/v2/register" || url.pathname.startsWith("/api/operator/v2/register/")) {
      assertMcpHostAllowed(request, config.mcpHttpIdentity);
      assertMcpOriginAllowed(request, config.mcpHttpIdentity);
      const context = { workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot,
        generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId,
        ...(config.operatorReleaseRegistrationSource ? { releaseSource: config.operatorReleaseRegistrationSource } : {}) };
      response.setHeader("cache-control", "no-store");
      const route = /^\/api\/operator\/v2\/register\/(availability|preview|execute)$/.exec(url.pathname);
      if (!route || request.method !== (route[1] === "availability" ? "GET" : "POST") || url.searchParams.size) {
        throw new ApiError("invalid_request", 400, "Invalid service registration route.");
      }
      const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
      if (!authorization) return;
      const actor = permissionActorFromRuntimeAuth(auth);
      const policy = getDurableHttpMutationPolicy("service-registration");
      const permitted = actorHasPermission(actor, policy.permission);
      const data = await handleOperatorV2Register({ context, authorization, actor, permitted,
        mode: route[1] as "availability" | "preview" | "execute",
        body: request.method === "POST" ? await readJsonBody(request) : undefined,
        enforceRegistration: async confirmed => {
          if (!permitted) throw new ApiError("permission_denied", 403, "Registration permission is required.");
          if (confirmed) await enforcePermission({ workspaceRoot: config.workspaceRoot, actor, ...policy, confirmed,
            method: "POST", routeTemplate: "/api/operator/v2/register/execute", subject: "service_registration" });
        },
      });
      writeJson(response, 200, operatorV2Envelope(data, requestId));
      return;
    }
    if (request.method === "GET" && url.pathname === "/api/operator/v2/instances") {
      assertMcpHostAllowed(request, config.mcpHttpIdentity);
      assertMcpOriginAllowed(request, config.mcpHttpIdentity);
      if (!auth.request.local || !isLoopbackAddress(request.socket.remoteAddress)) {
        throw new ApiError("permission_denied", 403, "Instance discovery requires a local operator.");
      }
      validateProjectionQuery(url.searchParams);
      const rows = await listOperatorV2Instances();
      response.setHeader("cache-control", "no-store");
      writeJson(response, 200, operatorV2Envelope(projectionPage(rows, url.searchParams, projectionBinding), requestId));
      return;
    }
    const isTelemetryProjection = url.pathname === "/api/operator/v2/telemetry";
    if (request.method === "GET" && (isTelemetryProjection || ["/api/operator/v2/security", "/api/operator/v2/mcp", "/api/operator/v2/network", "/api/operator/v2/installed", "/api/operator/v2/routes", "/api/operator/v2/secrets-broker"].includes(url.pathname))) {
      if (!isTelemetryProjection) validateProjectionQuery(url.searchParams);
      let rows: unknown[];
      let pageBinding = projectionBinding;
      if (isTelemetryProjection) {
        if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:diagnose")) {
          throw new ApiError("permission_denied", 403, "Diagnostic permission is required.");
        }
        const authorization = await authorizeOperatorV2RecoveryReadRequest(request, response, auth, config);
        if (!authorization) return;
        assertOperatorV2DoctorPermission(auth, authorization);
        validateProjectionQuery(url.searchParams);
        pageBinding = JSON.stringify({ projection: projectionBinding, actor: {
          kind: authorization.actor.kind, actorId: authorization.actor.actorId,
          clientId: authorization.actor.clientId, permissionProfile: authorization.actor.permissionProfile,
          scopes: [...new Set(authorization.actor.scopes)].sort(),
        } });
        const telemetry = await projectionSource(buildRuntimeTelemetrySnapshot(
          config, apiRequestTelemetry, getApiRequestTelemetryDroppedCount, getTelemetryContinuousExportState(),
        ));
        rows = projectOperatorTelemetry(telemetry, new Date().toISOString());
      } else if (url.pathname.endsWith("/secrets-broker")) {
        assertMcpHostAllowed(request, config.mcpHttpIdentity);
        assertMcpOriginAllowed(request, config.mcpHttpIdentity);
        const model = await projectionSource(loadRuntimeModel(config.servicesRoot));
        const broker = model.registry.getById("@secretsbroker");
        rows = await loadOperatorV2SecretsBrokerRows({ services: model.discovered, management: async input => {
          if (!broker) return null;
          const lifecycle = getLifecycleState(broker.manifest.id);
          const runtime = await loadSecretsBrokerRuntimeContext(config.workspaceRoot, model.registry);
          if (runtime && lifecycle.running && lifecycle.installed && lifecycle.configured) return runtime.management(input);
          return requestLegacySecretsBrokerManagement(broker, input);
        } });
      } else if (url.pathname.endsWith("/security")) {
        rows = projectAdminSecurity(auth);
      } else if (url.pathname.endsWith("/mcp")) {
        assertMcpHostAllowed(request, config.mcpHttpIdentity);
        assertMcpOriginAllowed(request, config.mcpHttpIdentity);
        const mode = resolveMcpOperatingMode(config.mcpHttpIdentity);
        pageBinding = JSON.stringify({ projection: projectionBinding, mode });
        if (mode === "disabled") {
          rows = projectAdminMcp(mode, null);
        } else {
          const authorization = await authorizeOperatorV2RecoveryReadRequest(request, response, auth, config);
          if (!authorization) return;
          assertMcpScopes(authorization, ["service-lasso:read"]);
          pageBinding = JSON.stringify({ projection: projectionBinding, mode, actor: {
            kind: authorization.actor.kind, actorId: authorization.actor.actorId,
            clientId: authorization.actor.clientId, permissionProfile: authorization.actor.permissionProfile,
            scopes: [...new Set(authorization.actor.scopes)].sort(),
          } });
          const model = await projectionSource(loadRuntimeModel(config.servicesRoot));
          rows = projectAdminMcp(mode, getServiceLassoMcpCapabilities({
            ...model, version: config.version, workspaceRoot: config.workspaceRoot,
            sharedGlobalEnv: collectRuntimeGlobalEnv(model.registry.list()),
            guardedActionFacade: createMcpGuardedActionFacade(model, config), mcpOperatingMode: mode,
          }, { operatingMode: mode }));
        }
      } else {
        const model = await projectionSource(loadRuntimeModel(config.servicesRoot));
        const globalEnv = collectRuntimeGlobalEnv(model.registry.list());
        rows = model.discovered.flatMap<unknown>((service, serviceOrdinal) => {
          const lifecycle = getLifecycleState(service.manifest.id);
          const ports = Object.keys(lifecycle.runtime.ports).length > 0 ? lifecycle.runtime.ports : service.manifest.ports ?? {};
          if (url.pathname.endsWith("/installed")) return [projectAdminInstalled(service, lifecycle)];
          if (url.pathname.endsWith("/network")) return projectAdminNetwork(buildServiceNetwork(service, globalEnv, ports), lifecycle, serviceOrdinal);
          return projectAdminRoutes(buildEffectiveRouteMetadata(service, ports), lifecycle.running, serviceOrdinal);
        });
      }
      response.setHeader("cache-control", "no-store");
      writeJson(response, 200, operatorV2Envelope(projectionPage(rows, url.searchParams, pageBinding), requestId));
      return;
    }
    if (request.method === "GET" && url.pathname === "/api/operator/v2/services") {
      const runtimeModel = await loadRuntimeModel(config.servicesRoot);
      const inbox = await readOperatorInbox(config.workspaceRoot, { strict: true }).catch(() => null);
      const queue = await readOperatorActionQueue(config.workspaceRoot, { strict: true }).catch(() => null);
      const globalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
      const services = await Promise.all(runtimeModel.discovered.map(async (service) => ({
        id: service.manifest.id,
        name: service.manifest.name,
        installed: getLifecycleState(service.manifest.id).installed,
        configured: getLifecycleState(service.manifest.id).configured,
        updateStatus: await observeOperatorUpdateStatus(service),
        inboxUnread: inbox?.items.filter(item => item.relatedTarget?.serviceId === service.manifest.id && item.state === "unread" && item.visibility === "visible").length ?? null,
        queuePending: queue?.items.filter(item => item.source.serviceId === service.manifest.id && item.status === "open").length ?? null,
        description: service.manifest.description,
        definitionRevision: await buildServiceMutationDefinitionRevision(service),
        generation: config.runtimeGenerationId ?? "generation-1",
        modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1",
        running: getLifecycleState(service.manifest.id).running,
        healthStatus: await config.operatorHealthObserver.observe(service, getLifecycleState(service.manifest.id), globalEnv),
      })));
      writeJson(response, 200, operatorV2Envelope(buildOperatorV2ServicesPage(services), requestId));
      return;
    }
    if (request.method === "GET" && url.pathname === "/api/operator/v2/graph") {
      validateProjectionQuery(url.searchParams);
      const model = await loadRuntimeModel(config.servicesRoot);
      writeJson(response, 200, operatorV2Envelope(projectionPage(projectGraph(model.discovered, model.graph), url.searchParams, projectionBinding, 10), requestId));
      return;
    }
    if (request.method === "GET" && ["/api/operator/v2/inbox", "/api/operator/v2/queue", "/api/operator/v2/audit"].includes(url.pathname)) {
      validateProjectionQuery(url.searchParams, ["filter", "status", "serviceId", "action"]);
      let rows;
      let sourceTruncated = false;
      if (url.pathname.endsWith("/inbox")) rows = projectInbox((await projectionSource(readOperatorInbox(config.workspaceRoot, { strict: true }))).items, url.searchParams,
        operatorV2ReviewMutationAllowed(auth.actor.permissions) ? INBOX_REVIEW_CAPABILITIES : []);
      else if (url.pathname.endsWith("/queue")) rows = projectQueue((await projectionSource(readOperatorActionQueue(config.workspaceRoot, { strict: true }))).items, url.searchParams);
      else {
        if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:audit")) throw new ApiError("permission_denied", 403, "Audit permission is required.");
        const model = await loadRuntimeModel(config.servicesRoot);
        const audit = await readAuditEvents({ workspaceRoot: config.workspaceRoot, serviceRoots: model.discovered.map(service => service.serviceRoot), query: { limit: "500" } });
        rows = projectAudit(audit.events, url.searchParams);
        sourceTruncated = audit.pagination.total > audit.events.length;
      }
      writeJson(response, 200, operatorV2Envelope({ ...projectionPage<unknown>(rows, url.searchParams, projectionBinding), truncated: sourceTruncated }, requestId));
      return;
    }
    const queuePlanPreview = request.method === "POST" ? /^\/api\/operator\/v2\/queue\/([^/]+)\/preview$/u.exec(url.pathname) : null;
    if (queuePlanPreview) {
      // #2133: guarded queue plan preview, CAS-bound to the queue page the client read.
      if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Queue plan queries are not supported.");
      if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
      if (!operatorV2QueuePlanAllowed(auth.actor.permissions)) throw new ApiError("permission_denied", 403, "Queue plan permission is required.");
      const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
      if (!authorization) return;
      const identity = { workspace: path.resolve(config.workspaceRoot), services: path.resolve(config.servicesRoot),
        instance: config.operatorProjectionInstanceId, generation: config.runtimeGenerationId, actor: auth.actor };
      const resolved = await resolveQueuePlanRow({ workspaceRoot: config.workspaceRoot, rawRowId: queuePlanPreview[1], body: await readJsonBody(request), identity });
      const runtimeModel = await loadRuntimeModel(config.servicesRoot);
      const service = runtimeModel.registry.getById(resolved.row.serviceId);
      if (!service) throw new ApiError("dependency_blocked", 409, "The queue row service is not available.");
      const value = await handleOperatorV2QueuePlanPreview({
        service, workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot, authorization, identity,
        actor: auth.actor.actorId ?? authorization.actor.actorId, runtimeFacade: createMcpGuardedActionFacade(runtimeModel, config), resolved,
        generation: config.runtimeGenerationId ?? "generation-1",
        modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1",
      });
      response.setHeader("cache-control", "no-store");
      writeJson(response, 200, operatorV2Envelope(value, requestId));
      return;
    }
    const inboxReview = request.method === "PATCH" ? /^\/api\/operator\/v2\/inbox\/([^/]+)$/u.exec(url.pathname) : null;
    const queueReview = request.method === "POST" ? /^\/api\/operator\/v2\/queue\/([^/]+)\/(acknowledge|defer)$/u.exec(url.pathname) : null;
    if (inboxReview || queueReview) {
      // #2128: reversible review writes, CAS-bound to the projection page the client read.
      if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Review mutation queries are not supported.");
      if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
      if (!operatorV2ReviewMutationAllowed(auth.actor.permissions)) throw new ApiError("permission_denied", 403, "Review write permission is required.");
      const identity = { workspace: path.resolve(config.workspaceRoot), services: path.resolve(config.servicesRoot),
        instance: config.operatorProjectionInstanceId, generation: config.runtimeGenerationId, actor: auth.actor };
      const reviewActor = auth.actor.actorId ?? "operator";
      const body = await readJsonBody(request);
      const value = inboxReview
        ? await handleOperatorV2InboxPatch({ workspaceRoot: config.workspaceRoot, rawRowId: inboxReview[1], body, identity, actor: reviewActor })
        : await handleOperatorV2QueueMutation({ workspaceRoot: config.workspaceRoot, rawRowId: queueReview![1],
          mutation: queueReview![2] as "acknowledge" | "defer", body, identity, actor: reviewActor });
      response.setHeader("cache-control", "no-store");
      writeJson(response, 200, operatorV2Envelope(value, requestId));
      return;
    }
    if (url.pathname.startsWith("/api/operator/v2/runtime/")) {
      let extendedActions = false;
      if (url.pathname === "/api/operator/v2/runtime/availability") {
        const requestedActions = url.searchParams.get("actions");
        if ([...url.searchParams.keys()].some(key => key !== "actions") ||
            (requestedActions !== null && requestedActions !== "extended")) {
          throw new ApiError("invalid_request", 400, "The runtime availability query is invalid.");
        }
        extendedActions = requestedActions === "extended";
      } else if (url.searchParams.size) {
        throw new ApiError("invalid_request", 400, "Runtime queries are not supported.");
      }
      const authorization = await authorizeOperatorV2RuntimeRequest(request, response, auth, config);
      if (!authorization) return;
      if (request.method === "GET" && url.pathname === "/api/operator/v2/runtime/availability") {
        const { revision, facade, generation } = await createOperatorV2RuntimeContext(config);
        const capabilities = [];
        const mutationBindings = [];
        const actions = extendedActions ? operatorV2RuntimeActions : operatorV2DefaultRuntimeActions;
        for (const action of actions) {
          let availability: OperatorV2Availability;
          try {
            await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action });
            const permission = operatorV2RuntimeActionPermission(action);
            if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), permission)) throw new ApiError("permission_denied", 403, "Runtime mutation permission is required.");
            availability = operatorV2GuardedAvailability(await facade.preflight(action, action === "runtime_set_autostart" ? { autostart: true } : {}));
          } catch (error) {
            const denied = error instanceof McpGuardedActionError && ["insufficient_scope", "insufficient_profile", "forbidden"].includes(error.code) || error instanceof ApiError && error.code === "permission_denied";
            availability = { supported: true, available: false, reasonCode: denied ? "permission_denied" : "source_unavailable" };
          }
          capabilities.push(operatorV2FleetCapability(action, availability));
          mutationBindings.push({ actionId: action, expectedRevision: availability.available ? revision : null, availability });
        }
        const projection = { runtimeRevision: revision, generation, modelEpoch: generation,
          capabilities, mutationBindings, availability: projectionAvailable };
        if (extendedActions) {
          const startup = await readRuntimeStartupSettings(config.workspaceRoot);
          writeJson(response, 200, operatorV2Envelope({ ...projection, startup: { autostart: startup.autostart } }, requestId));
        } else {
          writeJson(response, 200, operatorV2Envelope(projection, requestId));
        }
        return;
      }
      if (request.method !== "POST" || !["/api/operator/v2/runtime/preview", "/api/operator/v2/runtime/execute"].includes(url.pathname)) throw new ApiError("invalid_request", 400, "Unsupported runtime route.");
      const executing = url.pathname.endsWith("/execute");
      const body = operatorV2FleetBody(await readJsonBody(request), executing);
      const action = body.actionId;
      if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), operatorV2RuntimeActionPermission(action))) throw new ApiError("permission_denied", 403, "Runtime mutation permission is required.");
      await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action });
      const operationService = createDurableOperationService(config);
      const requestFingerprint = operatorV2MutationRequestFingerprint(body, authorization, { workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot) });
      if (executing) {
        const existing = await operationService.findGuardedExecutionClaim({ authorization, action, requestFingerprint,
          guardedExecutionId: guardedActionExecutionId(authorization.actor.actorId, authorization.actor.clientId, body.idempotencyKey!) });
        if (existing) {
          writeJson(response, 200, operatorV2Envelope({ kind: "accepted", operation: buildOperatorV2FleetOperation(existing.operation) }, requestId));
          return;
        }
      }
      const { revision, facade, generation } = await createOperatorV2RuntimeContext(config);
      if (body.expectedRevision !== revision) throw new ApiError("revision_conflict", 409, "The runtime revision is stale.");
      if (!executing) {
        const preview = await invokeMcpGuardedAction({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, facade, action,
          parameters: action === "runtime_set_autostart" ? { execute: false, autostart: body.autostart } : { execute: false } });
        if (!preview.preflight.executable) throw new ApiError("dependency_blocked", 422, "The runtime action has no executable plan.");
        writeJson(response, 200, operatorV2Envelope(operatorV2FleetPreview(preview, revision, generation, body.autostart), requestId));
        return;
      }
      const binding = await readGuardedConfirmationPlan({ workspaceRoot: config.workspaceRoot, authorization, action,
        confirmationId: body.confirmationId!, confirmationPhrase: body.confirmationResponse!, planId: body.planId! });
      const boundKeys = Object.keys(binding.parameters);
      if (action === "runtime_set_autostart") {
        if (boundKeys.length !== 1 || boundKeys[0] !== "autostart" || typeof binding.parameters.autostart !== "boolean") {
          throw new ApiError("binding_stale", 409, "The runtime preview parameters are invalid.");
        }
      } else if (boundKeys.length) {
        throw new ApiError("binding_stale", 409, "The runtime preview parameters are invalid.");
      }
      const parameters = { execute: true, idempotencyKey: body.idempotencyKey!, confirmationId: body.confirmationId!, confirmationPhrase: body.confirmationResponse!,
        ...(action === "runtime_set_autostart" ? { autostart: binding.parameters.autostart } : {}) };
      const preflight = await preflightMcpGuardedActionExecution({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, facade, action, parameters, hasDurableClaim: guardedExecutionId => operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }) });
      const submission = await operationService.submit({ authorization, action, targetIds: binding.targets, preserveTargetOrder: action !== "runtime_set_autostart",
        cancellationSupported: false, guardedExecutionId: preflight.guardedExecutionId, requestFingerprint,
        alwaysAccept: true, deduplicateByGuardedExecution: true,
        execute: async (signal, reportProgress, correlationId) => invokeMcpGuardedAction({ workspaceRoot: config.workspaceRoot,
          operatingMode: "guarded", authorization, facade, action, parameters, signal, reportProgress, correlationId }),
      });
      if (submission.kind !== "accepted") throw new ApiError("invalid_request", 400, "Durable runtime submission was not accepted.");
      writeJson(response, 200, operatorV2Envelope({ kind: "accepted", operation: buildOperatorV2FleetOperation(submission.payload.operation) }, requestId));
      return;
    }
    if ((request.method === "GET" || request.method === "POST" || request.method === "PATCH") && url.pathname.startsWith("/api/operator/v2/services/")) {
      const pathParts = url.pathname.split("/").filter(Boolean);
      const serviceId = decodeURIComponent(pathParts[4] ?? "");
      if (pathParts.length >= 6 && pathParts[5] === "terminal") {
        if (!auth.request.local || !isLoopbackAddress(request.socket.remoteAddress)) throw new ApiError("permission_denied", 403, "Terminal attachment requires a local client.");
        const operation = pathParts.slice(6).join("/");
        const control = request.method === "POST" && ["input/preview", "input/enable", "input", "resize"].includes(operation);
        const authorization = control
          ? await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true)
          : await authorizeOperatorV2RecoveryReadRequest(request, response, auth, config);
        if (!authorization) return;
        const actor = permissionActorFromRuntimeAuth(auth);
        if (!actorHasPermission(actor, "workspace:read")) throw new ApiError("permission_denied", 403, "Read permission is required.");
        assertOperatorV2DoctorPermission(auth, authorization);
        const inputAllowed = actorHasPermission(actor, "service:start") &&
          ["operator", "maintainer", "administrator"].includes(authorization.actor.permissionProfile) &&
          authorization.actor.scopes.includes("service-lasso:lifecycle:write") &&
          (authorization.actor.kind !== "oauth" || resolveMcpOperatingMode(config.mcpHttpIdentity) === "guarded");
        if (control && !inputAllowed) throw new ApiError("permission_denied", 403, "Terminal input permission is required.");
        const terminal = await config.operatorTerminalRuntime;
        if (!terminal) throw new ApiError("source_unavailable", 503, "The terminal runtime identity is unavailable.");
        let terminalModel: Awaited<ReturnType<typeof loadRuntimeModel>>;
        try { terminalModel = await loadRuntimeModel(config.servicesRoot); }
        catch { terminal.leases.revokeControl(serviceId); throw new ApiError("source_unavailable", 503, "The terminal declaration is unavailable."); }
        const service = terminalModel.registry.getById(serviceId);
        if (!service) { terminal.leases.revokeControl(serviceId); throw new ApiError("source_unavailable", 503, "The terminal declaration is unavailable."); }
        const value = await dispatchOperatorTerminalRoute({
          request, url, service, leases: terminal.leases, canonicalServicesRoot: terminal.canonicalServicesRoot,
          identity: { serviceId, actorId: authorization.actor.actorId, clientId: authorization.actor.clientId,
            generation: config.runtimeGenerationId ?? config.operatorProjectionInstanceId },
          identityOptions: config.mcpHttpIdentity ?? {}, requestLocal: auth.request.local, inputAllowed,
          readBody: options => readJsonBody(request, options),
          audit: async (action, metadata) => { await appendAuditEvent({
            workspaceRoot: config.workspaceRoot, source: "runtime-api",
            action: `service.terminal.v2.${action}`, actor: actor.id, subject: "service-terminal", serviceId,
            method: request.method ?? "POST", routeTemplate: "/api/operator/v2/services/:serviceId/terminal",
            outcome: "success", statusCode: 200, summary: "Authorized a bounded terminal request.", metadata,
          }); },
        });
        response.setHeader("cache-control", "no-store");
        writeJson(response, 200, operatorV2Envelope(value, requestId));
        return;
      }
      let serviceExecuteBody: Awaited<ReturnType<typeof readJsonBody>>;
      let serviceExecuteAuthorization: McpHttpAuthorization | null = null;
      if (pathParts.length === 6 && pathParts[5] === "execute" && request.method === "POST") {
        serviceExecuteAuthorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
        if (!serviceExecuteAuthorization) return;
        serviceExecuteBody = await readJsonBody(request);
        const body = serviceExecuteBody as Record<string, unknown> | null;
        if (body?.actionId === SERVICE_REMOVAL_ACTION ||
            typeof body?.confirmationResponse === "string" && body.confirmationResponse.startsWith("confirm service-remove-retain-data ")) {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Removal queries are not supported.");
          const value = await submitOperatorV2Removal({ request, auth, authorization: serviceExecuteAuthorization, config,
            serviceId, requestBody: body, executing: true });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
      }
      const runtimeModel = await loadRuntimeModel(config.servicesRoot);
      const service = runtimeModel.registry.getById(serviceId);
      if (!service) throw new ApiError("service_not_found", 404, "The requested service is not available.");
      if (pathParts.length >= 7 && pathParts[5] === "config") {
        const readPermission = () => {
          if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
          if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "workspace:read")) {
            throw new ApiError("permission_denied", 403, "Workspace read permission is required.");
          }
        };
        const decodeRevisionId = () => {
          try { return decodeURIComponent(pathParts[7] ?? ""); }
          catch { throw new ApiError("not_found", 404, "The requested configuration revision is not available."); }
        };
        if (request.method === "GET" && pathParts.length === 7 && pathParts[6] === "backups") {
          validateProjectionQuery(url.searchParams);
          readPermission();
          const value = await buildConfigBackupsProjection(service, config.workspaceRoot, url.searchParams, projectionBinding);
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        if (request.method === "GET" && pathParts.length === 7 && pathParts[6] === "drift") {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Configuration drift queries are not supported.");
          readPermission();
          const value = projectConfigDrift(await projectionSource(buildServiceConfigDriftReport(service, runtimeModel.registry.list())));
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        if (request.method === "GET" && pathParts.length === 9 && pathParts[6] === "backups" && pathParts[8] === "diff") {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Configuration diff queries are not supported.");
          readPermission();
          const value = await buildConfigDiffProjection(service, config.workspaceRoot, decodeRevisionId());
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        if (request.method === "POST" && pathParts.length === 10 && pathParts[6] === "backups"
            && pathParts[8] === "restore" && (pathParts[9] === "preview" || pathParts[9] === "execute")) {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Configuration restore queries are not supported.");
          const actor = permissionActorFromRuntimeAuth(auth);
          const policy = getServiceLifecycleActionPolicy("config")!;
          const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
          if (!authorization) return;
          assertMcpHostAllowed(request, config.mcpHttpIdentity);
          assertMcpOriginAllowed(request, config.mcpHttpIdentity);
          const value = await handleOperatorV2ConfigRestore({
            service, workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot,
            authorization, operationService: createDurableOperationService(config), actor: actor.id,
            revisionId: decodeRevisionId(), body: await readJsonBody(request), executing: pathParts[9] === "execute",
            enforceRestore: async confirmed => {
              if (!actorHasPermission(actor, policy.permission)) throw new ApiError("permission_denied", 403, "Configuration permission is required.");
              if (confirmed) await enforcePermission({ workspaceRoot: config.workspaceRoot, actor, ...policy, confirmed,
                method: "POST", serviceId,
                routeTemplate: "/api/operator/v2/services/:serviceId/config/backups/:revisionId/restore/execute",
                subject: "config_restore" });
            },
          });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
      }
      if (request.method === "GET" && pathParts.length === 6 && pathParts[5] === "recovery") {
        validateProjectionQuery(url.searchParams);
        const authorization = await authorizeOperatorV2RecoveryReadRequest(request, response, auth, config);
        if (!authorization) return;
        assertOperatorV2DoctorPermission(auth, authorization);
        const revision = await buildServiceMutationDefinitionRevision(service);
        const facade = createMcpGuardedActionFacade(runtimeModel, config);
        let availability: OperatorV2Availability;
        try {
          await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: authorization.actor.kind === "oauth" ? resolveMcpOperatingMode(config.mcpHttpIdentity) : "guarded", authorization, action: "service_recovery_doctor" });
          const plan = await facade.preflight("service_recovery_doctor", { serviceId });
          availability = { supported: true, available: plan.executable, reasonCode: plan.executable ? null : "not_configured" };
        } catch (error) {
          const denied = error instanceof McpGuardedActionError && ["insufficient_scope", "insufficient_profile", "forbidden", "mcp_read_only_mode"].includes(error.code);
          availability = { supported: true, available: false, reasonCode: denied ? "permission_denied" : "source_unavailable" };
        }
        const history = await projectionSource(readServiceRecoveryHistory(service, { strict: true }));
        writeJson(response, 200, operatorV2Envelope({ serviceId, definitionRevision: revision,
          generation: config.runtimeGenerationId ?? "generation-1", modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1",
          doctor: { id: "service_recovery_doctor", availability, requiredProfile: "operator",
            requiredScopes: ["service-lasso:read", "service-lasso:logs:read", "service-lasso:lifecycle:write"], confirmationPolicy: "required",
            bindingRequirements: ["definition_revision", "runtime_generation", "artifact_revision"], expectedRevision: availability.available ? revision : null },
          history: { ...projectionPage(projectOperatorV2Recovery(history), url.searchParams, projectionBinding), truncated: history.events.length > 100 } }, requestId));
        return;
      }
      if (request.method === "GET" && pathParts.length === 6 &&
          ["config-form", "setup-form", "action-form", "update-form", "removal-form"].includes(pathParts[5])) {
        if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
        if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "workspace:read")) {
          throw new ApiError("permission_denied", 403, "Workspace read permission is required.");
        }
        if ([...url.searchParams.keys()].length) throw new ApiError("invalid_request", 400, "Form queries are not supported.");
        const revision = await buildServiceMutationDefinitionRevision(service);
        let form;
        switch (pathParts[5]) {
          case "config-form": {
            let editable = false;
            try {
              const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
              if (authorization && actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:configure")) {
                await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action: CONFIG_PATCH_ACTION });
                editable = true;
              }
            } catch (error) {
              if (!(error instanceof McpHttpPolicyError) && !(error instanceof McpGuardedActionError)) throw error;
            }
            form = buildOperatorV2ConfigForm(service, revision, config.runtimeGenerationId ?? "operator-v2-epoch-1", editable);
            break;
          }
          case "setup-form": {
            const stepIds = listSetupStepIds(service);
            if (stepIds.length > 128) throw new ApiError("limit_exceeded", 400, "The setup form exceeds the operator limit.");
            let authorization: McpHttpAuthorization | null = null;
            try { authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true); }
            catch (error) { if (!(error instanceof McpHttpPolicyError)) throw error; }
            const grants: Record<string, OperatorV2Availability> = {};
            const facade = createMcpGuardedActionFacade(runtimeModel, config);
            for (const stepId of stepIds) {
              try {
                if (!authorization) {
                  grants[stepId] = { supported: true, available: false, reasonCode: "permission_denied" };
                  continue;
                }
                await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action: "setup_step_run" });
                const plan = await facade.preflight("setup_step_run", { serviceId, stepId });
                grants[stepId] = { supported: true, available: plan.executable, reasonCode: plan.executable ? null : plan.skippedReason === "setup_step_already_succeeded" ? "no_mutation_required" : "dependency_blocked" };
              } catch (error) {
                const permissionDenied = error instanceof McpGuardedActionError &&
                  ["insufficient_profile", "insufficient_scope", "mcp_read_only_mode"].includes(error.code);
                grants[stepId] = { supported: true, available: false, reasonCode: permissionDenied ? "permission_denied" : "source_unavailable" };
              }
            }
            form = buildOperatorV2SetupForm(service, revision, getLifecycleState(serviceId), grants);
            break;
          }
          case "action-form": {
            const actionIds = Object.keys(service.manifest.actions ?? {});
            const grants: Record<string, OperatorV2Availability> = {};
            if (actionIds.length > 0 && actionIds.length <= 128) {
              let authorization: McpHttpAuthorization | null = null;
              try { authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true); }
              catch (error) { if (!(error instanceof McpHttpPolicyError)) throw error; }
              const runPermitted = actorHasPermission(permissionActorFromRuntimeAuth(auth), "service.action.run");
              const facade = createMcpGuardedActionFacade(runtimeModel, config);
              for (const declaredActionId of actionIds) {
                if (!authorization || !runPermitted) {
                  grants[declaredActionId] = { supported: true, available: false, reasonCode: "permission_denied" };
                  continue;
                }
                try {
                  await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action: "declared_action_run" });
                  const plan = await facade.preflight("declared_action_run", { serviceId, stepId: declaredActionId });
                  grants[declaredActionId] = plan.executable ? { supported: true, available: true, reasonCode: null }
                    : plan.skippedReason === "declared_action_payload_unsupported"
                      ? { supported: false, available: false, reasonCode: "unsupported_capability" }
                      : { supported: true, available: false, reasonCode: "dependency_blocked" };
                } catch (error) {
                  const permissionDenied = error instanceof McpGuardedActionError &&
                    ["insufficient_profile", "insufficient_scope", "mcp_read_only_mode"].includes(error.code);
                  grants[declaredActionId] = { supported: true, available: false, reasonCode: permissionDenied ? "permission_denied" : "source_unavailable" };
                }
              }
            }
            form = buildOperatorV2ActionForm(service, revision, grants);
            break;
          }
          case "update-form": {
            const state = await readOperatorV2UpdateState(service);
            let grant: { availability: OperatorV2Availability; expectedRevision: string | null } | undefined;
            if (operatorV2UpdateCandidateId(state)) {
              grant = { availability: { supported: true, available: false, reasonCode: "permission_denied" }, expectedRevision: null };
              try {
                const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
                if (!authorization) return;
                if (actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:update")) {
                  await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action: "update_install" });
                  const plan = await createMcpGuardedActionFacade(runtimeModel, config).preflight("update_install", { serviceId });
                  const available = plan.executable && /^update-install-[a-f0-9]{64}$/.test(plan.revision ?? "") &&
                    operatorV2UpdateCandidateId(await readOperatorV2UpdateState(service)) === operatorV2UpdateCandidateId(state) &&
                    await buildServiceMutationDefinitionRevision(service) === revision;
                  grant = { availability: { supported: true, available, reasonCode: available ? null : "dependency_blocked" },
                    expectedRevision: available ? plan.revision! : null };
                }
              } catch (error) {
                const denied = error instanceof McpHttpPolicyError || error instanceof McpGuardedActionError &&
                  ["insufficient_profile", "insufficient_scope", "forbidden", "mcp_read_only_mode"].includes(error.code);
                grant = { availability: { supported: true, available: false, reasonCode: denied ? "permission_denied" : "source_unavailable" }, expectedRevision: null };
              }
            }
            form = buildOperatorV2UpdateForm(service, revision, state, grant);
            break;
          }
          default: {
            let availability: OperatorV2Availability = { supported: true, available: false, reasonCode: "permission_denied" };
            let expectedRevision: string | null = null;
            let removalGeneration = config.runtimeGenerationId ?? config.operatorProjectionInstanceId;
            let removalDefinitionRevision = revision;
            try {
              const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
              if (authorization) {
                await assertOperatorV2RemovalPermission(request, auth, config, authorization);
                const inspection = await operatorV2ServiceRemovalInspection(config, serviceId);
                expectedRevision = inspection.revision;
                removalGeneration = inspection.generation;
                removalDefinitionRevision = inspection.definitionRevision;
                availability = { supported: true, available: expectedRevision !== null, reasonCode: inspection.reasonCode };
              }
            } catch (error) {
              if (!(error instanceof McpHttpPolicyError || error instanceof McpGuardedActionError ||
                    error instanceof ApiError && error.code === "permission_denied")) throw error;
            }
            response.setHeader("cache-control", "no-store");
            form = buildOperatorV2RemovalForm(service, removalDefinitionRevision, removalGeneration, expectedRevision, availability);
            break;
          }
        }
        writeJson(response, 200, operatorV2Envelope(form, requestId));
        return;
      }
      if (request.method === "GET" && pathParts.length === 6 && pathParts[5] === "logs") {
        if (!auth.actor.authenticated) throw new ApiError("authentication_required", 401, "Authentication is required.");
        if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:diagnose")) {
          throw new ApiError("permission_denied", 403, "Service diagnostic permission is required.");
        }
        const page = await readOperatorV2Logs(service,
          getLifecycleState(serviceId).runtime.logs.runId, config.runtimeGenerationId ?? "", url.searchParams, config.workspaceRoot);
        writeJson(response, 200, operatorV2Envelope(page, requestId));
        return;
      }
      if (request.method === "GET" && pathParts.length === 6 && ["variables", "endpoints", "health-history", "history"].includes(pathParts[5])) {
        validateProjectionQuery(url.searchParams, ["scope", "status", "kind", "filter"]);
        const lifecycle = getLifecycleState(serviceId);
        const globalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
        const ports = Object.keys(lifecycle.runtime.ports).length ? lifecycle.runtime.ports : service.manifest.ports ?? {};
        let rows;
        switch (pathParts[5]) {
          case "variables": rows = projectVariables(buildServiceVariables(service, globalEnv, ports), url.searchParams); break;
          case "endpoints": rows = projectEndpoints(buildServiceNetwork(service, globalEnv, ports), lifecycle.running, lifecycle.runtime.ports); break;
          case "health-history": rows = projectHealth(await projectionSource(readServiceHealthHistory(service, { strict: true })), url.searchParams); break;
          default: {
            const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
            if (!authorization) return;
            const operations = (await createDurableOperationService(config).list({ authorization, limit: 100 })).operations;
            const kindQuery = new URLSearchParams(url.searchParams);
            if (kindQuery.has("filter")) kindQuery.set("kind", kindQuery.get("filter")!);
            const kind = projectionFilter(kindQuery, "kind", ["all", "lifecycle", "setup", "action", "update"]);
            rows = await projectionSource(readProjectionHistory(service, lifecycle, operations, kind));
          }
        }
        writeJson(response, 200, operatorV2Envelope(projectionPage<unknown>(rows, url.searchParams, projectionBinding), requestId));
        return;
      }
      if (["GET", "PATCH"].includes(request.method ?? "") && pathParts.length === 6 && pathParts[5] === "meta") {
        if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Metadata queries are not supported.");
        let current;
        if (request.method === "PATCH") {
          if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:configure")) throw new ApiError("permission_denied", 403, "Metadata write permission is required.");
          const body = await readJsonBody(request) as Record<string, unknown>;
          if (!body || typeof body !== "object" || Array.isArray(body) || Object.keys(body).some(key => !["expectedRevision", "favorite", "position"].includes(key)) ||
              typeof body.expectedRevision !== "string" || !("favorite" in body || "position" in body) || "favorite" in body && typeof body.favorite !== "boolean") throw new ApiError("invalid_request", 400, "Invalid metadata patch.");
          const position = body.position as { x: number; y: number } | null | undefined;
          if ("position" in body && position !== null && (!position || typeof position !== "object" || Object.keys(position).length !== 2 || !Number.isSafeInteger(position.x) || !Number.isSafeInteger(position.y) || Math.abs(position.x) > 100000 || Math.abs(position.y) > 100000)) throw new ApiError("invalid_request", 400, "Invalid metadata position.");
          current = await compareAndSwapServiceMeta(service.serviceRoot, body.expectedRevision, { favorite: body.favorite as boolean | undefined, dependencyGraphPosition: position });
          await appendAuditEvent({ workspaceRoot: config.workspaceRoot, serviceRoot: service.serviceRoot, source: "operator", action: "service.meta.update", actor: auth.actor.actorId ?? "operator", serviceId, method: "PATCH", routeTemplate: "/api/operator/v2/services/:id/meta", outcome: "success", statusCode: 200, summary: "Updated operator service preferences." });
        }
        current ??= await readServiceMetaRevision(service.serviceRoot);
        writeJson(response, 200, operatorV2Envelope({ serviceId, sourceRevision: current.revision, favorite: current.meta.favorite,
          position: current.meta.dependencyGraphPosition, availability: projectionAvailable }, requestId));
        return;
      }
      if (pathParts.length === 6 && pathParts[5] === "lifecycle-availability") {
        const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
        if (!authorization) return;
        const revision = await buildServiceMutationDefinitionRevision(service);
        const facade = createMcpGuardedActionFacade(runtimeModel, config);
        const actionAvailability: Record<string, { available: boolean; reasonCode: string | null }> = {};
        for (const [name, action] of Object.entries(durableLifecycleOperationActions)) {
          try {
            await assertMcpGuardedActionAuthorization({
              workspaceRoot: config.workspaceRoot,
              operatingMode: "guarded",
              authorization,
              action,
            });
            const plan = await facade.preflight(action, { serviceId });
            actionAvailability[name] = { available: plan.executable === true, reasonCode: plan.skippedReason };
          } catch (error) {
            actionAvailability[name] = {
              available: false,
              reasonCode: error instanceof McpGuardedActionError ? error.code : "dependency_blocked",
            };
          }
        }
        writeJson(response, 200, operatorV2Envelope(buildOperatorV2LifecycleAvailabilityFromActions(
          serviceId,
          revision,
          config.runtimeGenerationId ?? "generation-1",
          config.runtimeGenerationId ?? "operator-v2-epoch-1",
          actionAvailability,
        ), requestId));
        return;
      }
      if (pathParts.length === 6 && pathParts[5] === "config-preview") {
        if (request.method !== "POST" || url.searchParams.size) throw new ApiError("invalid_request", 400, "Unsupported configuration preview request.");
        const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
        if (!authorization) return;
        if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:configure")) {
          throw new ApiError("permission_denied", 403, "Configuration write permission is required.");
        }
        const value = await handleOperatorV2ConfigPatchPreview({
          service, workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot, authorization,
          actor: auth.actor.actorId ?? authorization.actor.actorId, body: await readJsonBody(request),
          generation: config.runtimeGenerationId ?? "generation-1",
          modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1",
        });
        response.setHeader("cache-control", "no-store");
        writeJson(response, 200, operatorV2Envelope(value, requestId));
        return;
      }
      if (pathParts.length === 6 && pathParts[5] === "preview") {
        const authorization = await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
        if (!authorization) return;
        const body = await readJsonBody(request) as { actionId?: unknown; definitionRevision?: unknown; expectedRevision?: unknown; input?: unknown };
        if (typeof body?.actionId !== "string") throw new ApiError("invalid_request", 400, "actionId is required.");
        if (body.actionId === SERVICE_REMOVAL_ACTION) {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Removal queries are not supported.");
          const value = await submitOperatorV2Removal({ request, auth, authorization, config,
            serviceId, requestBody: body, executing: false });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        if (body.actionId === "update_install") {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Update installation queries are not supported.");
          const value = await submitOperatorV2UpdateInstall({ request, auth, authorization, config, runtimeModel, service,
            body: body as Record<string, unknown>, executing: false });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        const guardedAction = operatorV2ActionToGuarded(body.actionId);
        if (!guardedAction) throw new ApiError("invalid_request", 400, "Unsupported actionId.");
        if (guardedAction === "service_recovery_doctor") {
          assertOperatorV2DoctorPermission(auth, authorization);
          assertMcpHostAllowed(request, config.mcpHttpIdentity);
          assertMcpOriginAllowed(request, config.mcpHttpIdentity);
          if (request.method !== "POST" || Object.keys(body).sort().join(",") !== "actionId,definitionRevision,expectedRevision") throw new ApiError("invalid_request", 400, "Doctor preview fields are invalid.");
        }
        const revision = await buildServiceMutationDefinitionRevision(service);
        if (body.definitionRevision !== revision || body.expectedRevision !== revision) {
          throw new ApiError("revision_conflict", 409, "The service definition revision is stale.");
        }
        let parameters: McpGuardedActionParameters = { serviceId };
        if (guardedAction === "setup_step_run") {
          const input = body.input as Record<string, unknown> | null;
          if (!input || typeof input !== "object" || Array.isArray(input) ||
              Object.keys(input).sort().join(",") !== "force,includeManual,stepId,values" ||
              typeof input.stepId !== "string" || typeof input.force !== "boolean" || typeof input.includeManual !== "boolean" ||
              !input.values || typeof input.values !== "object" || Array.isArray(input.values) || Object.keys(input.values).length ||
              input.force || input.includeManual) throw new ApiError("invalid_request", 400, "Unsupported setup input.");
          parameters = { serviceId, stepId: input.stepId };
        }
        if (guardedAction === "declared_action_run") {
          if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service.action.run")) {
            throw new ApiError("permission_denied", 403, "Declared action run permission is required.");
          }
          const input = body.input as Record<string, unknown> | null;
          if (!input || typeof input !== "object" || Array.isArray(input) ||
              Object.keys(input).join(",") !== "declaredActionId" || typeof input.declaredActionId !== "string") {
            throw new ApiError("invalid_request", 400, "Unsupported declared action input; operator/v2 runs declared actions without payloads.");
          }
          if (!Object.hasOwn(service.manifest.actions ?? {}, input.declaredActionId)) {
            throw new ApiError("not_found", 404, "The requested declared action is not available.");
          }
          parameters = { serviceId, stepId: input.declaredActionId };
        }
        const facade = createMcpGuardedActionFacade(runtimeModel, config);
        try {
          const preview = await invokeMcpGuardedAction({
            workspaceRoot: config.workspaceRoot,
            operatingMode: "guarded",
            authorization,
            facade,
            action: guardedAction as McpGuardedActionName,
            parameters: { ...parameters, execute: false },
          });
          if (!preview.preflight.executable && typeof preview.preflight.skippedReason === "string"
            && preview.preflight.skippedReason.endsWith("_preflight_blocked")) {
            throw new ApiError(
              "dependency_blocked",
              409,
              `The ${body.actionId} action is blocked: ${preview.preflight.effects.join("; ") || preview.preflight.skippedReason}.`,
            );
          }
          if (guardedAction === "service_recovery_doctor" && !preview.preflight.executable) throw new ApiError("dependency_blocked", 422, "A recovery doctor is not configured.");
          const expiresAt = preview.confirmation.expiresAt ?? new Date(Date.now() + 60_000).toISOString();
          writeJson(response, 200, operatorV2Envelope(buildOperatorV2Preview({
            serviceId,
            actionId: body.actionId,
            definitionRevision: revision,
            expectedRevision: revision,
            generation: config.runtimeGenerationId ?? "generation-1",
            modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1",
            planId: preview.preflight.planId,
            targets: preview.preflight.targets,
            effects: operatorV2Effects(body.actionId, preview.preflight.effects),
            confirmationId: preview.confirmation.id,
            confirmationPhrase: preview.confirmation.confirmationPhrase ?? null,
            confirmationExpiresAt: preview.confirmation.expiresAt,
            expiresAt,
          }), requestId));
          return;
        } catch (error) {
          // Availability reports an action whose preflight throws as dependency_blocked; preview must
          // refuse that action with the same typed reason instead of an internal error (#2031).
          if (error instanceof McpGuardedActionError && error.code === "preflight_failed") {
            let reason = error.message;
            try {
              await facade.preflight(guardedAction as McpGuardedActionName, parameters);
            } catch (cause) {
              if (cause instanceof Error && cause.message) reason = cause.message;
            }
            throw new ApiError("dependency_blocked", 409, `The ${body.actionId} action is blocked: ${reason}`);
          }
          throw durableLifecycleOperationError(error) ?? error;
        }
      }
      if (pathParts.length === 6 && pathParts[5] === "execute") {
        const authorization = serviceExecuteAuthorization ?? await authorizeOperatorV2LifecycleRequest(request, response, auth, config, true);
        if (!authorization) return;
        const body = (serviceExecuteAuthorization ? serviceExecuteBody : await readJsonBody(request)) as {
          planId?: unknown; idempotencyKey?: unknown; confirmationId?: unknown; confirmationResponse?: unknown; expectedRevision?: unknown;
        };
        if (typeof body?.idempotencyKey !== "string") {
          throw new ApiError("invalid_request", 400, "idempotencyKey is required.");
        }
        const idempotencyKey = body.idempotencyKey as string;
        const confirming = body.confirmationResponse !== undefined && body.confirmationResponse !== null;
        if (confirming && typeof body.confirmationResponse !== "string") {
          throw new ApiError("invalid_request", 400, "confirmationResponse must be a string.");
        }
        if (!confirming && body.confirmationId !== undefined && body.confirmationId !== null) {
          throw new ApiError("invalid_request", 400, "confirmationId requires a confirmationResponse.");
        }
        if (!confirming && (typeof body.planId !== "string" || body.planId.length === 0)) {
          throw new ApiError("invalid_request", 400, "planId is required when no confirmation response is supplied.");
        }
        const confirmationResponse = confirming ? body.confirmationResponse as string : undefined;
        if (confirming && operatorV2ActionFromPhrase(confirmationResponse as string) === "update_install") {
          if (url.searchParams.size) throw new ApiError("invalid_request", 400, "Update installation queries are not supported.");
          const value = await submitOperatorV2UpdateInstall({ request, auth, authorization, config, runtimeModel, service,
            body: body as Record<string, unknown>, executing: true });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        const revision = await buildServiceMutationDefinitionRevision(service);
        if (confirming) {
          if (!operatorV2ActionFromPhrase(confirmationResponse as string)) {
            throw new ApiError("invalid_request", 400, "confirmationResponse action is invalid.");
          }
        }
        if (confirming && operatorV2ActionFromPhrase(confirmationResponse as string) === CONFIG_PATCH_ACTION) {
          // Delegated before the generic revision check so an exact replay after a
          // successful apply (which changes the definition revision) returns the original operation.
          if (!actorHasPermission(permissionActorFromRuntimeAuth(auth), "service:configure")) {
            throw new ApiError("permission_denied", 403, "Configuration write permission is required.");
          }
          if (Object.keys(body).sort().join(",") !== "confirmationId,confirmationResponse,expectedRevision,idempotencyKey,planId" ||
              [body.planId, body.confirmationId, body.confirmationResponse, body.expectedRevision].some(value => typeof value !== "string" || !value)) {
            throw new ApiError("invalid_request", 400, "Configuration execute fields are invalid.");
          }
          const value = await handleOperatorV2ConfigPatchExecute({
            service, workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot, authorization,
            actor: auth.actor.actorId ?? authorization.actor.actorId, operationService: createDurableOperationService(config),
            body: body as { planId: string; idempotencyKey: string; confirmationId: string; confirmationResponse: string; expectedRevision: string },
          });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        if (confirming && operatorV2ActionFromPhrase(confirmationResponse as string) === QUEUE_PLAN_ACTION) {
          // #2133: delegated before the generic revision check; expectedRevision is the queue page
          // revision, and an exact replay after success returns the original operation.
          if (!operatorV2QueuePlanAllowed(auth.actor.permissions)) throw new ApiError("permission_denied", 403, "Queue plan permission is required.");
          if (Object.keys(body).sort().join(",") !== "confirmationId,confirmationResponse,expectedRevision,idempotencyKey,planId" ||
              [body.planId, body.confirmationId, body.confirmationResponse, body.expectedRevision].some(value => typeof value !== "string" || !value)) {
            throw new ApiError("invalid_request", 400, "Queue plan execute fields are invalid.");
          }
          const value = await handleOperatorV2QueuePlanExecute({
            service, workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot, authorization,
            identity: { workspace: path.resolve(config.workspaceRoot), services: path.resolve(config.servicesRoot),
              instance: config.operatorProjectionInstanceId, generation: config.runtimeGenerationId, actor: auth.actor },
            actor: auth.actor.actorId ?? authorization.actor.actorId, runtimeFacade: createMcpGuardedActionFacade(runtimeModel, config),
            operationService: createDurableOperationService(config),
            body: body as { planId: string; idempotencyKey: string; confirmationId: string; confirmationResponse: string; expectedRevision: string },
          });
          response.setHeader("cache-control", "no-store");
          writeJson(response, 200, operatorV2Envelope(value, requestId));
          return;
        }
        const executingDoctor = confirming && operatorV2ActionFromPhrase(confirmationResponse as string) === "service_recovery_doctor";
        const operationService = createDurableOperationService(config);
        let doctorRequestFingerprint: string | null = null;
        if (executingDoctor) {
          assertOperatorV2DoctorPermission(auth, authorization);
          assertMcpHostAllowed(request, config.mcpHttpIdentity);
          assertMcpOriginAllowed(request, config.mcpHttpIdentity);
          if (request.method !== "POST" || Object.keys(body).sort().join(",") !== "confirmationId,confirmationResponse,expectedRevision,idempotencyKey,planId") throw new ApiError("invalid_request", 400, "Doctor execute fields are invalid.");
          await assertMcpGuardedActionAuthorization({ workspaceRoot: config.workspaceRoot, operatingMode: "guarded", authorization, action: "service_recovery_doctor" });
          doctorRequestFingerprint = operatorV2MutationRequestFingerprint(body, authorization, { workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot), serviceId });
          const existing = await operationService.findGuardedExecutionClaim({ authorization, action: "service_recovery_doctor", requestFingerprint: doctorRequestFingerprint,
            guardedExecutionId: guardedActionExecutionId(authorization.actor.actorId, authorization.actor.clientId, idempotencyKey) });
          if (existing) {
            writeJson(response, 200, operatorV2Envelope({ kind: "accepted", operation: buildOperatorV2Operation(existing.operation) }, requestId));
            return;
          }
        }
        if (body.expectedRevision !== revision) {
          throw new ApiError("revision_conflict", 409, "The service definition revision is stale.");
        }
        const facade = createMcpGuardedActionFacade(runtimeModel, config);
        let actionId: string | null = confirming ? operatorV2ActionFromPhrase(confirmationResponse as string) : null;
        if (!confirming) {
          // #2078: a server-issued preview whose policy needs no confirmation (update_check) is bound
          // to its original plan by recomputing the same deterministic planId for this service. Any
          // action that requires confirmation never matches here, so guarded approval is preserved.
          for (const candidate of operatorV2NonConfirmingActionIds) {
            const guarded = operatorV2ActionToGuarded(candidate) as McpGuardedActionName | null;
            if (!guarded || guardedActionPolicy(guarded).confirmationRequired) continue;
            let currentPlanId: string;
            try {
              currentPlanId = await currentMcpGuardedActionPlanId(facade, guarded, { serviceId });
            } catch {
              continue;
            }
            if (currentPlanId === body.planId) { actionId = candidate; break; }
          }
          if (!actionId) {
            throw new ApiError("confirmation_required", 409, "This plan requires a confirmation response, or the preview is stale.");
          }
        }
        if (!actionId) throw new ApiError("invalid_request", 400, "confirmationResponse action is invalid.");
        if (actionId === "declared_action_run" && !actorHasPermission(permissionActorFromRuntimeAuth(auth), "service.action.run")) {
          throw new ApiError("permission_denied", 403, "Declared action run permission is required.");
        }
        const action = operatorV2ActionToGuarded(actionId);
        if (!action) throw new ApiError("invalid_request", 400, "Unsupported action.");
        if (action === "service_recovery_doctor") {
          assertOperatorV2DoctorPermission(auth, authorization);
          assertMcpHostAllowed(request, config.mcpHttpIdentity);
          assertMcpOriginAllowed(request, config.mcpHttpIdentity);
          if (request.method !== "POST" || Object.keys(body).sort().join(",") !== "confirmationId,confirmationResponse,expectedRevision,idempotencyKey,planId") throw new ApiError("invalid_request", 400, "Doctor execute fields are invalid.");
          const binding = await readGuardedConfirmationPlan({ workspaceRoot: config.workspaceRoot, authorization, action,
            confirmationId: String(body.confirmationId ?? ""), confirmationPhrase: confirmationResponse ?? "", planId: String(body.planId ?? "") });
          if (binding.parameters.serviceId !== serviceId) throw new ApiError("binding_stale", 409, "The recovery service binding changed.");
        }
        try {
          const parameters = actionId === "setup_step_run" || actionId === "declared_action_run"
            ? await readGuardedConfirmationParameters({ workspaceRoot: config.workspaceRoot, authorization,
              action: actionId as McpGuardedActionName, confirmationId: typeof body.confirmationId === "string" ? body.confirmationId : "",
              confirmationPhrase: confirmationResponse ?? "" })
            : { serviceId };
          if (parameters.serviceId !== serviceId) throw new ApiError("revision_conflict", 409, "The original service binding changed.");
          const preflight = await preflightMcpGuardedActionExecution({
            workspaceRoot: config.workspaceRoot,
            operatingMode: "guarded",
            authorization,
            facade,
            action: action as McpGuardedActionName,
            parameters: {
              ...parameters,
              execute: true,
              idempotencyKey,
              confirmationId: typeof body.confirmationId === "string" ? body.confirmationId : undefined,
              confirmationPhrase: confirmationResponse,
            },
            hasDurableClaim: guardedExecutionId => operationService.hasGuardedExecutionClaim({ authorization, guardedExecutionId }),
          });
          const submission = await operationService.submit({
            authorization,
            action: action as McpGuardedActionName,
            targetIds: [serviceId],
            cancellationSupported: isSafelyCancellableMcpAction(action as McpGuardedActionName),
            guardedExecutionId: preflight.guardedExecutionId,
            requestFingerprint: doctorRequestFingerprint ?? preflight.requestFingerprint,
            alwaysAccept: true,
            deduplicateByGuardedExecution: true,
            execute: async (signal, reportProgress, correlationId) => await invokeMcpGuardedAction({
              workspaceRoot: config.workspaceRoot,
              operatingMode: "guarded",
              authorization,
              facade,
              action: action as McpGuardedActionName,
              parameters: {
                ...parameters,
                execute: true,
                idempotencyKey,
                confirmationId: typeof body.confirmationId === "string" ? body.confirmationId : undefined,
                confirmationPhrase: confirmationResponse,
              },
              signal,
              reportProgress,
              correlationId,
            }),
          });
          if (submission.kind !== "accepted") throw new ApiError("invalid_request", 400, "Durable submission was not accepted.");
          const record = submission.payload.operation;
          const operation = buildOperatorV2Operation({
            operationId: record.operationId,
            action: record.action,
            targetIds: record.targetIds,
            status: record.status,
            phase: record.phase,
            outcome: record.outcome,
            correlationId: record.correlationId,
            createdAt: record.createdAt,
            updatedAt: record.updatedAt,
            expiresAt: record.expiresAt,
            cancellationSupported: record.cancellationSupported,
          });
          writeJson(response, 200, operatorV2Envelope({ kind: "accepted", operation }, requestId));
          return;
        } catch (error) {
          throw durableLifecycleOperationError(error) ?? error;
        }
      }
      if (request.method === "GET" && pathParts.length === 5) {
        const definitionRevision = await buildServiceMutationDefinitionRevision(service);
        const dependencySummary = runtimeModel.graph.getServiceDependencies(serviceId);
        const lifecycle = getLifecycleState(serviceId);
        const provider = isProviderRole(service.manifest);
        const healthStatus = await config.operatorHealthObserver.observe(service, lifecycle,
          collectRuntimeGlobalEnv(runtimeModel.registry.list()));
        const inboxState = await readOperatorInbox(config.workspaceRoot, { strict: true }).catch(() => null);
        const queueState = await readOperatorActionQueue(config.workspaceRoot, { strict: true }).catch(() => null);
        const ports = lifecycle.runtime.ports;
        const endpoints = resolveServiceEndpoints(service, ports).filter(endpoint => endpoint.kind === "network")
          .slice(0, 128).map(endpoint => {
            const port = ports[endpoint.id] ?? endpoint.port ?? null;
            const allocated = lifecycle.running && Object.hasOwn(ports, endpoint.id) && port !== null;
            const protocol = endpoint.protocol === "http" || endpoint.protocol === "https"
              ? endpoint.protocol : endpoint.transport === "udp" || endpoint.protocol === "udp" ? "udp" : "tcp";
            return { label: endpoint.id, protocol, port, availability: {
              supported: true, available: allocated, reasonCode: allocated ? null : "source_unavailable",
            } };
          });
        writeJson(response, 200, operatorV2Envelope(buildOperatorV2Detail({
          id: service.manifest.id,
          name: service.manifest.name,
          description: service.manifest.description,
          updateStatus: await observeOperatorUpdateStatus(service),
          inboxUnread: inboxState?.items.filter(item => item.relatedTarget?.serviceId === serviceId && item.state === "unread" && item.visibility === "visible").length ?? null,
          queuePending: queueState?.items.filter(item => item.source.serviceId === serviceId && item.status === "open").length ?? null,
          definitionRevision,
          generation: config.runtimeGenerationId ?? "generation-1",
          modelEpoch: config.runtimeGenerationId ?? "operator-v2-epoch-1",
          running: lifecycle.running,
          installed: lifecycle.installed,
          configured: lifecycle.configured,
          providerRole: provider ? "provider" : "service",
          healthStatus,
          dependencies: dependencySummary.dependencies.map((id) => ({
            fromServiceId: id,
            toServiceId: service.manifest.id,
            kind: "service",
            state: "unknown",
          })),
          endpoints,
          setupMetadata: Object.entries(service.manifest.setup?.steps ?? {}).slice(0, 128).map(([stepId, step]) => ({
            stepId,
            description: step.description ?? stepId,
            rerun: step.rerun ?? "manual",
            definitionRevision,
            inputFields: [],
            status: null,
            availability: { supported: true, available: true, reasonCode: null },
            expectedRevision: definitionRevision,
          })),
          actionMetadata: Object.entries(service.manifest.actions ?? {}).slice(0, 128).map(([actionId, action]) => ({
            actionId,
            description: action.description ?? action.label ?? actionId,
            definitionRevision,
            payloadPolicy: { inline: false, references: false, allowMixed: false, required: false },
            inputFields: null,
            payloadReferences: [],
            requiredProfile: "operator",
            requiredScopes: [],
            declaredPermission: action.permissions?.[0] ?? "service:read",
            availability: { supported: true, available: true, reasonCode: null },
            expectedRevision: definitionRevision,
          })),
        }), requestId));
        return;
      }
    }
  }

  if (request.method === "GET" && url.pathname === "/api/operator/v2/reconciliation-context") {
    let authorization: McpHttpAuthorization | null;
    if (!request.headers.authorization && !resolveMcpOAuthConfiguration(config.mcpHttpIdentity).enabled && auth.request.local && auth.actor.authenticated && (auth.actor.kind === "local-root" || auth.actor.kind === "local-token")) {
      authorization = {
        actor: {
          kind: auth.actor.kind,
          actorId: auth.actor.actorId ?? "local-operator",
          clientId: "service-lasso-tui",
          scopes: ["service-lasso:read"],
          permissionProfile: "administrator",
        },
      } as unknown as McpHttpAuthorization;
    } else {
      authorization = await authorizeDurableReconciliationContextRequest(request, response, auth, config);
      if (!authorization) return;
    }
    try {
      const reconciliationContext = await createDurableReconciliationContextResponse(config, authorization);
      await recordMcpAuthorizationAudit(
        config,
        request,
        "success",
        200,
        authorization,
        undefined,
        undefined,
        "/api/operator/v2/reconciliation-context",
      );
      writeJson(response, 200, reconciliationContext);
    } catch (error) {
      if (error instanceof ApiError && error.code === "reconciliation_context_unavailable") {
        try {
          await recordMcpAuthorizationAudit(
            config,
            request,
            "failure",
            503,
            authorization,
            "reconciliation_context_unavailable",
            undefined,
            "/api/operator/v2/reconciliation-context",
            "allowed",
          );
        } catch (auditError) {
          writeMcpPolicyError(
            response,
            auditError instanceof McpHttpPolicyError
              ? auditError
              : new McpHttpPolicyError("mcp_audit_unavailable", 503),
          );
          return;
        }
      }
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/services") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const services = await Promise.all(
      runtimeModel.discovered.map((service) =>
        createServiceSummary(service, runtimeModel.graph, runtimeModel.registry, sharedGlobalEnv),
      ),
    );
    writeJson(response, 200, createServicesResponse(services));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/updates") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, {
      action: "list",
      services: await listServiceUpdateStates(runtimeModel.registry.list()),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/catalog/packages") {
    try {
      writeJson(response, 200, await listServiceCatalogPackages({
        catalogUrl: config.serviceCatalogUrl,
        githubApiBaseUrl: config.serviceCatalogGithubApiBaseUrl,
        query: url.searchParams.get("query") ?? url.searchParams.get("q"),
        category: url.searchParams.get("category"),
        tag: url.searchParams.get("tag"),
      }));
    } catch (error) {
      throw new ApiError(
        "catalog_unavailable",
        502,
        error instanceof Error ? error.message : "Service catalog could not be loaded.",
      );
    }
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/catalog/install") {
    const requestBody = await readJsonBody(request);
    const auditActor = getAuditActor(requestBody);
    try {
      writeJson(response, 200, await installServiceCatalogSelections({
        catalogUrl: config.serviceCatalogUrl,
        githubApiBaseUrl: config.serviceCatalogGithubApiBaseUrl,
        servicesRoot: config.servicesRoot,
        workspaceRoot: config.workspaceRoot,
        actor: auditActor,
        request: requestBody as ServiceCatalogInstallRequest,
      }));
    } catch (error) {
      throw new ApiError(
        "catalog_install_unavailable",
        502,
        error instanceof Error ? error.message : "Catalog service install could not be completed.",
      );
    }
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/catalog/packages/")) {
    const pathParts = url.pathname.split("/").filter(Boolean).map((part) => decodeURIComponent(part));
    const packageId = pathParts[2] === "packages" ? pathParts[3] : "";
    if (!packageId || pathParts.length < 4 || pathParts.length > 5 || (pathParts.length === 5 && pathParts[4] !== "releases")) {
      throw new ApiError("invalid_action", 400, "Unknown service catalog route.");
    }

    if (pathParts.length === 4) {
      try {
        const servicePackage = await getServiceCatalogPackage(packageId, {
          catalogUrl: config.serviceCatalogUrl,
          githubApiBaseUrl: config.serviceCatalogGithubApiBaseUrl,
        });
        if (!servicePackage) {
          throw new ApiError("not_found", 404, `Unknown catalog package: ${packageId}.`);
        }
        writeJson(response, 200, { package: servicePackage });
      } catch (error) {
        if (error instanceof ApiError) {
          throw error;
        }
        throw new ApiError(
          "catalog_unavailable",
          502,
          error instanceof Error ? error.message : "Service catalog could not be loaded.",
        );
      }
      return;
    }

    try {
      writeJson(response, 200, await listServiceCatalogPackageReleases(packageId, {
        catalogUrl: config.serviceCatalogUrl,
        githubApiBaseUrl: config.serviceCatalogGithubApiBaseUrl,
      }));
    } catch (error) {
      const message = error instanceof Error ? error.message : "Service catalog package releases could not be loaded.";
      throw new ApiError(
        message.startsWith("Unknown catalog package:")
          ? "not_found"
          : "catalog_releases_unavailable",
        message.startsWith("Unknown catalog package:") ? 404 : 502,
        message,
      );
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/workflows/registry") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, createManagedWorkflowRegistryResponse(buildManagedWorkflowRegistry(runtimeModel.discovered)));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/files/workspaces") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, createServiceWorkspaceRegistryResponse(buildServiceWorkspaceRegistry(runtimeModel.discovered)));
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/files/archive-selection") {
    const requestBody = await readJsonBody(request);
    const auditActor = getAuditActor(requestBody);
    const parsedRequest = parseArchiveSelectionExportRequest(requestBody);
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const service = runtimeModel.registry.getById(parsedRequest.source.serviceId);

    try {
      const payload = await createArchiveSelectionExport({
        services: runtimeModel.discovered,
        registry: runtimeModel.registry,
        workspaceRoot: config.workspaceRoot,
        request: parsedRequest,
      });
      await emitOperatorInboxDiagnosticsEvent(config.workspaceRoot, {
        kind: "archive.completed",
        summary: `Archived ${payload.export.selectedPaths.length} file selection item(s) through @archive.`,
        serviceId: payload.export.serviceId,
        backupExportId: payload.export.artifactId,
        route: payload.export.artifact.downloadUrl,
      });
      await appendAuditEvent({
        serviceRoot: service?.serviceRoot,
        workspaceRoot: service ? undefined : config.workspaceRoot,
        source: "runtime-api",
        action: "service.file.export",
        actor: auditActor,
        subject: payload.export.artifactId,
        serviceId: payload.export.serviceId,
        method: "POST",
        routeTemplate: "/api/files/archive-selection",
        outcome: "success",
        statusCode: 200,
        summary: `Archived ${payload.export.selectedPaths.length} file selection item(s) through @archive.`,
        relatedRevisionId: payload.export.provider.runId,
        metadata: {
          sourceId: payload.export.sourceId,
          rootId: payload.export.rootId,
          archiveFormat: payload.export.archiveFormat,
          artifactId: payload.export.artifactId,
          artifactFileName: payload.export.artifact.fileName,
          artifactSizeBytes: payload.export.artifact.sizeBytes,
          checksumAlgorithm: payload.export.artifact.checksum.algorithm,
          providerServiceId: payload.export.provider.serviceId,
          providerActionId: payload.export.provider.actionId,
          providerVersion: payload.export.provider.version,
          selectedPaths: payload.export.selectedPaths,
        },
      });
      writeJson(response, 200, payload);
    } catch (error) {
      await appendAuditEvent({
        serviceRoot: service?.serviceRoot,
        workspaceRoot: service ? undefined : config.workspaceRoot,
        source: "runtime-api",
        action: "service.file.export",
        actor: auditActor,
        subject: parsedRequest.source.sourceId,
        serviceId: parsedRequest.source.serviceId,
        method: "POST",
        routeTemplate: "/api/files/archive-selection",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        summary: "Failed to archive a selected file source through @archive.",
        reason: getAuditFailureReason(error),
        metadata: {
          sourceId: parsedRequest.source.sourceId,
          archiveFormat: parsedRequest.archiveFormat ?? "7z",
          selectedPathCount: parsedRequest.source.paths.length,
        },
      });
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/files/exports/") && url.pathname.endsWith("/download")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    if (pathParts.length !== 5) {
      notFound(response);
      return;
    }

    const artifact = await readArchiveExportArtifact(config.workspaceRoot, decodeURIComponent(pathParts[3] ?? ""));
    response.statusCode = 200;
    response.setHeader("content-type", "application/x-7z-compressed");
    response.setHeader("content-disposition", `attachment; filename="${artifact.metadata.artifact.fileName}"`);
    response.end(artifact.bytes);
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/recovery") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, {
      action: "status",
      services: await Promise.all(runtimeModel.registry.list().map(async (service) => ({
        serviceId: service.manifest.id,
        recovery: await readServiceRecoveryHistory(service),
      }))),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/audit") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(
      response,
      200,
      await readAuditEvents({
        workspaceRoot: config.workspaceRoot,
        serviceRoots: runtimeModel.registry.list().map((service) => service.serviceRoot),
        query: parseAuditQuery(url.searchParams),
      }),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/operator/notifications") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    writeJson(
      response,
      200,
      createOperatorNotificationsResponse(
        await buildOperatorNotifications(runtimeModel.discovered, runtimeModel.registry, sharedGlobalEnv),
      ),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/operator/inbox") {
    const inbox = await readOperatorInbox(config.workspaceRoot);
    writeJson(response, 200, {
      inbox: listOperatorInboxItems(inbox, parseOperatorInboxQuery(url.searchParams)),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/inbox") {
    const inbox = await readOperatorInbox(config.workspaceRoot);
    writeJson(response, 200, {
      inbox: toServiceAdminInboxView(inbox, parseOperatorInboxQuery(url.searchParams)),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/operator/inbox/counts") {
    const inbox = await readOperatorInbox(config.workspaceRoot);
    writeJson(response, 200, {
      inbox: {
        counts: countOperatorInboxItems(inbox.items),
      },
    });
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/operator/inbox/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const inboxItemId = decodeURIComponent(pathParts[3] ?? "");
    const inbox = await readOperatorInbox(config.workspaceRoot);
    const inboxItem = inbox.items.find((item) => item.id === inboxItemId);
    if (!inboxItem) {
      throw new ApiError("inbox_item_not_found", 404, "Unknown operator inbox item id: " + inboxItemId + ".");
    }
    writeJson(response, 200, {
      inboxItem,
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/operator/inbox/record") {
    const inbox = await upsertOperatorInboxItem(config.workspaceRoot, parseOperatorInboxRecordBody(await readJsonBody(request)));
    writeJson(response, 200, {
      inbox: {
        items: inbox.items,
        counts: countOperatorInboxItems(inbox.items),
      },
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/operator/inbox/bulk") {
    const body = parseOperatorInboxBulkBody(await readJsonBody(request));
    const inbox = await bulkMutateOperatorInboxItems(config.workspaceRoot, body.action, body.ids, body.now);
    writeJson(response, 200, {
      inbox: {
        items: inbox.items,
        counts: countOperatorInboxItems(inbox.items),
      },
    });
    return;
  }

  if (request.method === "POST" && url.pathname.startsWith("/api/operator/inbox/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const inboxItemId = decodeURIComponent(pathParts[3] ?? "");
    const mutation = pathParts[4];
    if (!inboxItemId || (mutation !== "read" && mutation !== "unread" && mutation !== "hide" && mutation !== "unhide")) {
      throw new ApiError("invalid_action", 400, "Unknown operator inbox mutation route.");
    }
    const body = parseOperatorInboxMutationBody(await readJsonBody(request));
    const inbox = await mutateOperatorInboxItem(config.workspaceRoot, inboxItemId, mutation, body.now);
    writeJson(response, 200, {
      inbox: {
        items: inbox.items,
        counts: countOperatorInboxItems(inbox.items),
      },
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/operator/commands") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const commandResponse = await executeOperatorCommandFacade(parseOperatorCommandBody(await readJsonBody(request)), {
      discovered: runtimeModel.discovered,
      registry: runtimeModel.registry,
      graph: runtimeModel.graph,
      servicesRoot: config.servicesRoot,
      workspaceRoot: config.workspaceRoot,
      version: config.version,
      sharedGlobalEnv,
      trustedChatBridge: isTrustedChatBridgeRequest(request),
    });

    writeJson(response, commandResponse.statusCode, commandResponse);
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/operator/confirmations") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const requestBody = await readJsonBody(request) as OperatorCommandConfirmationIssueRequest;
    try {
      const confirmationResponse = await issueOperatorCommandConfirmation(requestBody, {
        workspaceRoot: config.workspaceRoot,
        registry: runtimeModel.registry,
        trustedChatBridge: isTrustedChatBridgeRequest(request),
      });
      await appendOperatorCommandConfirmationRuntimeAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.confirmation.issue",
        routeTemplate: "/api/operator/confirmations",
        outcome: "success",
        statusCode: 201,
        audit: confirmationResponse.audit,
      });
      writeJson(response, 201, confirmationResponse);
    } catch (error) {
      await appendOperatorCommandConfirmationRuntimeAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.confirmation.issue",
        routeTemplate: "/api/operator/confirmations",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        actor: getConfirmationRequestActor(requestBody),
        reason: toApiErrorBody(error).error,
      });
      throw error;
    }
    return;
  }

  if (request.method === "POST" && url.pathname.startsWith("/api/operator/confirmations/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    if (pathParts.length !== 5 || (pathParts[4] !== "confirm" && pathParts[4] !== "execute")) {
      throw new ApiError("invalid_action", 400, "Unknown operator confirmation route.");
    }
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const confirmationId = decodeURIComponent(pathParts[3] ?? "");
    const confirmationModel = {
      workspaceRoot: config.workspaceRoot,
      registry: runtimeModel.registry,
      trustedChatBridge: isTrustedChatBridgeRequest(request),
    };
    if (pathParts[4] === "confirm") {
      const requestBody = await readJsonBody(request) as OperatorCommandConfirmationConfirmRequest;
      try {
        const confirmationResponse = await confirmOperatorCommandConfirmation(
          confirmationId,
          requestBody,
          confirmationModel,
        );
        await appendOperatorCommandConfirmationRuntimeAuditEvent({
          workspaceRoot: config.workspaceRoot,
          action: "operator.confirmation.confirm",
          routeTemplate: "/api/operator/confirmations/:id/confirm",
          outcome: "success",
          statusCode: 200,
          audit: confirmationResponse.audit,
        });
        writeJson(response, 200, confirmationResponse);
      } catch (error) {
        await appendOperatorCommandConfirmationRuntimeAuditEvent({
          workspaceRoot: config.workspaceRoot,
          action: "operator.confirmation.confirm",
          routeTemplate: "/api/operator/confirmations/:id/confirm",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          confirmationId,
          actor: getConfirmationRequestActor(requestBody),
          reason: toApiErrorBody(error).error,
        });
        throw error;
      }
      return;
    }

    const requestBody = await readJsonBody(request) as OperatorCommandConfirmationExecuteRequest;
    try {
      const executionResponse = await executeOperatorCommandConfirmation(
        confirmationId,
        requestBody,
        confirmationModel,
        async (record) => {
          const service = runtimeModel.registry.getById(record.targetServiceId);
          if (!service) {
            throw new ApiError("service_not_found", 404, `Unknown service id: ${record.targetServiceId}.`);
          }
          return await executeLifecycleAction(
            record.command,
            service,
            runtimeModel.registry,
            config.workspaceRoot,
            config.endpointAllocationPlan,
            config.runtimeGenerationId,
            resolveRuntimeInstanceId(config),
            record.command === "stop" ? { kind: "confirmed-operator-stop" } : undefined,
          );
        },
      );
      const statusCode = executionResponse.action.ok ? 200 : 409;
      await appendOperatorCommandConfirmationRuntimeAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.confirmation.execute",
        routeTemplate: "/api/operator/confirmations/:id/execute",
        outcome: executionResponse.action.ok ? "success" : "failure",
        statusCode,
        audit: executionResponse.audit,
      });
      writeJson(response, statusCode, executionResponse);
    } catch (error) {
      await appendOperatorCommandConfirmationRuntimeAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.confirmation.execute",
        routeTemplate: "/api/operator/confirmations/:id/execute",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        confirmationId,
        actor: getConfirmationRequestActor(requestBody),
        reason: toApiErrorBody(error).error,
      });
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/operator/actions") {
    writeJson(response, 200, {
      queue: await readOperatorActionQueue(config.workspaceRoot),
    });
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/operator/actions/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const actionId = decodeURIComponent(pathParts[3] ?? "");
    const resource = pathParts[4];
    if (actionId && resource === "acknowledgements") {
      writeJson(response, 200, {
        itemId: actionId,
        acknowledgements: await readOperatorActionAcknowledgementHistory(config.workspaceRoot, actionId),
      });
      return;
    }
  }

  if (request.method === "POST" && url.pathname === "/api/operator/actions/record") {
    try {
      const queue = await upsertOperatorActionItem(config.workspaceRoot, parseOperatorActionRecordBody(await readJsonBody(request)));
      await appendOperatorActionQueueAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.action.record",
        routeTemplate: "/api/operator/actions/record",
        outcome: "success",
        statusCode: 200,
        item: getOperatorActionAuditItem(queue),
      });
      writeJson(response, 200, {
        queue,
      });
    } catch (error) {
      await appendOperatorActionQueueAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.action.record",
        routeTemplate: "/api/operator/actions/record",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "POST" && url.pathname.startsWith("/api/operator/actions/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const actionId = decodeURIComponent(pathParts[3] ?? "");
    const mutation = pathParts[4];
    if (!actionId || (mutation !== "acknowledge" && mutation !== "defer" && mutation !== "reopen")) {
      const error = new ApiError("invalid_action", 400, "Unknown operator action mutation route.");
      await appendOperatorActionQueueAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: "operator.action.reopen",
        routeTemplate: "/api/operator/actions/:id/:mutation",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        itemId: actionId,
        mutation: safeAuditText(mutation),
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    const auditAction =
      mutation === "acknowledge"
        ? "operator.action.acknowledge"
        : mutation === "defer"
          ? "operator.action.defer"
          : "operator.action.reopen";
    try {
      const body = parseOperatorActionMutationBody(await readJsonBody(request));
      const queue = await mutateOperatorActionItem(config.workspaceRoot, actionId, mutation, body);
      await appendOperatorActionQueueAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: auditAction,
        routeTemplate: "/api/operator/actions/:id/:mutation",
        outcome: "success",
        statusCode: 200,
        item: getOperatorActionAuditItem(queue, actionId),
        actor: body.actor,
        reason: body.reason,
        mutation,
      });
      writeJson(response, 200, {
        queue,
      });
    } catch (error) {
      await appendOperatorActionQueueAuditEvent({
        workspaceRoot: config.workspaceRoot,
        action: auditAction,
        routeTemplate: "/api/operator/actions/:id/:mutation",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        itemId: actionId,
        mutation,
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/setup/status") {
    const setupStatus = await readRuntimeSetupStatus({
      workspaceRoot: config.workspaceRoot,
      bindHost: config.bindHost,
    });
    writeJson(response, 200, {
      setup: {
        ...toPublicRuntimeSetupStatus(setupStatus),
        auth,
      },
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/setup/bootstrap") {
    if (config.baselineServiceIds && (!config.runtimeShutdownSlot?.invoke || config.runtimeShutdownSlot.stopping)) {
      throw new ApiError("runtime_startup_not_ready", 503,
        "Managed runtime is not ready for first-run bootstrap. Retry after startup completes.");
    }
    const body = await readJsonBody(request);
    const setup = await runSecretsBrokerBootstrapStage(
      "secrets_broker_setup_status_failed",
      async () => await readRuntimeSetupStatus({
        workspaceRoot: config.workspaceRoot,
        bindHost: config.bindHost,
      }),
    );
    const tokenAccepted = isSetupTokenAccepted(getSetupBootstrapToken(request, body));
    const actor = auth.actor.authenticated && auth.actor.actorId
      ? auth.actor.actorId
      : setup.operator.osUsername;

    if (!isSetupBootstrapAllowed(setup, tokenAccepted)) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime",
        action: "setup.bootstrap.denied",
        actor,
        method: "POST",
        routeTemplate: "/api/setup/bootstrap",
        outcome: "failure",
        statusCode: 403,
        summary: "First-run setup bootstrap denied by local setup trust boundary.",
        reason: setup.trustBoundary.blockers.join(",") || "setup_bootstrap_not_allowed",
        metadata: {
          bindHost: setup.trustBoundary.bindHost,
          localOnly: setup.trustBoundary.localOnly,
          setupTokenConfigured: setup.trustBoundary.setupTokenConfigured,
        },
      });
      throw new ApiError(
        "setup_bootstrap_forbidden",
        403,
        "First-run setup bootstrap requires a local-only runtime bind or a configured setup token.",
      );
    }

    await runSecretsBrokerBootstrapStage(
      "secrets_broker_bootstrap_audit_unavailable",
      async () => await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime",
        action: "setup.bootstrap.started",
        actor,
        method: "POST",
        routeTemplate: "/api/setup/bootstrap",
        outcome: "success",
        statusCode: 202,
        summary: "First-run setup bootstrap started.",
      }),
    );
    const runtimeModel = await runSecretsBrokerBootstrapStage(
      "secrets_broker_registry_load_failed",
      async () => await loadRuntimeModel(config.servicesRoot),
    );
    const broker = runtimeModel.registry.getById("@secretsbroker");
    if (!broker) {
      throw new ApiError(
        "secrets_broker_unavailable",
        409,
        "Secrets Broker is not installed in the current service registry.",
      );
    }
    const currentBrokerState = getLifecycleState(broker.manifest.id);
    if (!currentBrokerState.installed || !currentBrokerState.configured) {
      throw new ApiError(
        "secrets_broker_not_prepared",
        409,
        "Secrets Broker must be installed and configured before setup bootstrap.",
      );
    }
    if (currentBrokerState.running) {
      const stopped = await runSecretsBrokerBootstrapStage(
        "secrets_broker_existing_process_stop_failed",
        async () => await stopService(broker),
      );
      await runSecretsBrokerBootstrapStage(
        "secrets_broker_stopped_state_persist_failed",
        async () => await writeServiceState(broker, stopped.state),
      );
    }
    const bootstrap = await runSecretsBrokerBootstrapStage(
      "secrets_broker_key_bootstrap_failed",
      async () => await bootstrapLocalVault(config.workspaceRoot, runtimeModel.registry),
    );
    const started = await runSecretsBrokerBootstrapStage(
      "secrets_broker_process_start_failed",
      async () => await startService(broker, runtimeModel.registry, {
        workspaceRoot: config.workspaceRoot,
        runtimeGenerationId: config.runtimeGenerationId,
        runtimeInstanceId: resolveRuntimeInstanceId(config),
        allocationRevision: config.endpointAllocationPlan?.allocationId,
        plannedPorts: config.endpointAllocationPlan
          ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)[broker.manifest.id]
          : undefined,
      }),
    );
    await runSecretsBrokerBootstrapStage(
      "secrets_broker_running_state_persist_failed",
      async () => await writeServiceState(broker, started.state),
    );
    if (!started.ok || !started.state.running) {
      throw new ApiError(
        "secrets_broker_start_failed",
        503,
        "Secrets Broker did not start after vault bootstrap.",
      );
    }
    const brokerRuntime = await runSecretsBrokerBootstrapStage(
      "secrets_broker_runtime_context_failed",
      async () => await loadSecretsBrokerRuntimeContext(config.workspaceRoot, runtimeModel.registry),
    );
    const brokerReady = await runSecretsBrokerBootstrapStage(
      "secrets_broker_readiness_probe_failed",
      async () => {
        let ready = false;
        for (let attempt = 0; attempt < 20 && !ready; attempt += 1) {
          ready = (await brokerRuntime?.probe())?.ready === true;
          if (!ready) await new Promise((resolve) => setTimeout(resolve, 250));
        }
        return ready;
      },
    );
    if (!brokerReady) {
      throw new ApiError(
        "secrets_broker_not_ready",
        503,
        "Secrets Broker did not prove authenticated IPC readiness after vault bootstrap.",
      );
    }
    const provisionedSecrets = await runSecretsBrokerBootstrapStage(
      "secrets_broker_provisioning_failed",
      async () => await provisionFirstRunGeneratedSecrets(
        runtimeModel.registry,
        brokerRuntime!,
      ),
    );
    await runSecretsBrokerBootstrapStage(
      "secrets_broker_local_operator_onboarding_failed",
      async () => await ensureLocalOperatorAuth({
        workspaceRoot: config.workspaceRoot,
        servicesRoot: config.servicesRoot,
        brokerClient: { request: brokerRuntime!.operatorRequest },
      }),
    );
    await runSecretsBrokerBootstrapStage(
      "secrets_broker_bootstrap_audit_unavailable",
      async () => {
        await appendAuditEvent({
          workspaceRoot: config.workspaceRoot,
          source: "runtime",
          action: "setup.vault.created",
          actor,
          method: "POST",
          routeTemplate: "/api/setup/bootstrap",
          outcome: "success",
          statusCode: 201,
          summary: "Encrypted Service Lasso vault initialized and protected for the current operator.",
        });
        await appendAuditEvent({
          workspaceRoot: config.workspaceRoot,
          source: "runtime",
          action: "setup.root_identity.created",
          actor,
          method: "POST",
          routeTemplate: "/api/setup/bootstrap",
          outcome: "success",
          statusCode: 201,
          summary: "Root identity bootstrap was recorded for the local vault.",
        });
        await appendAuditEvent({
          workspaceRoot: config.workspaceRoot,
          source: "runtime",
          action: "setup.bootstrap.completed",
          actor,
          method: "POST",
          routeTemplate: "/api/setup/bootstrap",
          outcome: "success",
          statusCode: 201,
          summary: "First-run setup bootstrap completed.",
        });
      },
    );

    const bootstrappedLocalAuth = await loadLocalAuthMaterial({
      workspaceRoot: config.workspaceRoot,
    });
    const bootstrappedAuth = resolveRuntimeRequestAuth(request, {
      bindHost: config.bindHost,
      forceSso: bootstrappedLocalAuth.forceSso,
      localTokenConfigured: bootstrappedLocalAuth.localTokenConfigured,
      localOperatorConfigured: bootstrappedLocalAuth.localOperatorConfigured,
      firstRunPending: bootstrappedLocalAuth.firstRunPending,
      credentialsAcknowledged: bootstrappedLocalAuth.credentialsAcknowledged,
      verifyLocalSecret: bootstrappedLocalAuth.verifyLocalSecret,
    });

    const completedSetup = await readRuntimeSetupStatus({
      workspaceRoot: config.workspaceRoot,
      bindHost: config.bindHost,
    });
    await emitInboxRuntimeSetupCompleted(config.workspaceRoot);
    await emitInboxBrokerAttentionFromKnownFacts(
      config.workspaceRoot,
      knownBrokerFactsFromRuntime(runtimeModel.registry, completedSetup),
    );

    let continuation: BaselineContinuationResponse | undefined;
    if (config.baselineServiceIds && completedSetup.vault.ready && !completedSetup.setupMode
      && config.runtimeShutdownSlot?.invoke && !config.runtimeShutdownSlot.stopping) {
      try {
        continuation = await continuePreparedBaselineServices(
          runtimeModel, config.baselineServiceIds, {
            workspaceRoot: config.workspaceRoot,
            runtimeGenerationId: config.runtimeGenerationId,
            runtimeInstanceId: resolveRuntimeInstanceId(config),
            endpointAllocationPlan: config.endpointAllocationPlan,
          },
        );
      } catch {
        // Onboarding has succeeded. Keep it successful even when continuation
        // fails; existing lifecycle state/start traces retain service evidence.
        continuation = { action: "startAll", ok: false, results: [], skipped: [] };
      }
    }

    writeJson(response, 201, {
      bootstrap: {
        ok: bootstrap.ok,
        state: bootstrap.state,
        provisionedSecretCount: provisionedSecrets.length,
        ...(continuation ? { continuation } : {}),
      },
      setup: {
        ...toPublicRuntimeSetupStatus(completedSetup),
        auth: bootstrappedAuth,
      },
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/setup") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, {
      setup: {
        ...(await readRuntimeSetupStatus({
          workspaceRoot: config.workspaceRoot,
          bindHost: config.bindHost,
        })),
        auth,
      },
      services: runtimeModel.registry
        .list()
        .map((service) => ({
          serviceId: service.manifest.id,
          steps: listSetupStepIds(service),
          state: getLifecycleState(service.manifest.id).setup,
        }))
        .filter((service) => service.steps.length > 0),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/platform/workflow-packages") {
    const state = await readWorkflowRepoSyncState(workflowRepoStatePath(config));
    const activeSources = state.active?.sources ?? [];
    const catalog = activeSources.length > 0
      ? await loadWorkflowCatalogFromDirectories(activeSources.map((source) => ({ root: source.packageRoot, source: source.source })))
      : validateWorkflowCatalogEntries(exampleWorkflowPackageCatalog);
    const packages = listWorkflowPackagesSecretSafe(catalog.entries);
    writeJson(response, 200, {
      ok: catalog.ok,
      packages,
      diagnostics: catalog.diagnostics,
      sources: countWorkflowPackageSources(packages),
      activeRevision: state.active?.revision ?? null,
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/platform/workflow-packages/validate") {
    const entries = parseWorkflowCatalogValidateBody(await readJsonBody(request));
    const validation = validateWorkflowCatalogEntries(entries);
    let packages: ReturnType<typeof listWorkflowPackagesSecretSafe> = [];
    try {
      packages = listWorkflowPackagesSecretSafe(validation.entries);
    } catch {
      packages = [];
    }
    writeJson(response, 200, {
      ok: validation.ok,
      packages,
      diagnostics: validation.diagnostics,
      sources: countWorkflowPackageSources(packages),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/platform/workflow-repos/state") {
    writeJson(response, 200, await readWorkflowRepoSyncState(workflowRepoStatePath(config)));
    return;
  }

  if (
    request.method === "POST" &&
    (url.pathname === "/api/platform/workflow-repos/sync" || url.pathname === "/api/platform/workflow-repos/activate")
  ) {
    const action = url.pathname.endsWith("/sync") ? "workflow.repo.sync" : "workflow.repo.activate";
    const routeTemplate = url.pathname.endsWith("/sync")
      ? "/api/platform/workflow-repos/sync"
      : "/api/platform/workflow-repos/activate";
    const actor = firstHeader(request.headers["x-service-lasso-user-id"]);
    let sources: WorkflowRepoSource[] = [];
    try {
      sources = parseWorkflowRepoSourcesBody(await readJsonBody(request));
      const result = await activateWorkflowRepoSources(sources, {
        workspaceRoot: workflowRepoWorkspaceRoot(config),
        statePath: workflowRepoStatePath(config),
        fetcher: async ({ source, destination }) => {
          await cp(resolveLocalWorkflowRepo(source.repo), destination, { recursive: true, force: true });
          return { revision: source.ref, packageRoot: source.path ?? "." };
        },
      });
      await appendWorkflowRepoRuntimeAuditEvent({
        config,
        action,
        routeTemplate,
        outcome: result.ok ? "success" : "failure",
        statusCode: result.ok ? 200 : 400,
        actor,
        result,
        sources,
        reason: result.ok ? null : result.state.failed?.reason ?? result.diagnostics[0]?.code ?? null,
      });
      writeJson(response, result.ok ? 200 : 400, result);
    } catch (error) {
      await appendWorkflowRepoRuntimeAuditEvent({
        config,
        action,
        routeTemplate,
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        actor,
        sources,
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/platform/workflow-repos/rollback") {
    const actor = firstHeader(request.headers["x-service-lasso-user-id"]);
    try {
      const result = await rollbackWorkflowRepoActivation({
        workspaceRoot: workflowRepoWorkspaceRoot(config),
        statePath: workflowRepoStatePath(config),
      });
      await appendWorkflowRepoRuntimeAuditEvent({
        config,
        action: "workflow.repo.rollback",
        routeTemplate: "/api/platform/workflow-repos/rollback",
        outcome: "success",
        statusCode: 200,
        actor,
        result,
      });
      writeJson(response, 200, result);
    } catch (error) {
      await appendWorkflowRepoRuntimeAuditEvent({
        config,
        action: "workflow.repo.rollback",
        routeTemplate: "/api/platform/workflow-repos/rollback",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        actor,
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/updates/check") {
    const checkActor = permissionActorFromRuntimeAuth(auth);
    const checkPolicy = getDurableHttpMutationPolicy("update-check");
    await enforcePermission({
      workspaceRoot: config.workspaceRoot,
      actor: checkActor,
      permission: checkPolicy.permission,
      sensitive: checkPolicy.sensitive,
      confirmed: false,
      method: "POST",
      routeTemplate: "/api/updates/check",
      subject: "update-check",
    });
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const body = parseUpdateCheckBody(await readJsonBody(request));
    const result = await checkServiceUpdatesForCli(runtimeModel.registry.list(), body.serviceId);
    await Promise.all(result.services.map(async (checked) => {
      const service = runtimeModel.registry.getById(checked.serviceId);
      if (!service) {
        return;
      }
      if (checked.result.status === "update_available" || checked.result.status === "check_failed" || checked.result.status === "unavailable") {
        await emitOperatorInboxUpdateEvent(config.workspaceRoot, {
          serviceId: checked.serviceId,
          status: checked.result.status === "update_available" ? "available" : "failed",
          summary: checked.result.status === "update_available"
            ? `Update ${checked.result.available?.tag ?? "candidate"} is available for service "${checked.serviceId}".`
            : `Update check failed for service "${checked.serviceId}": ${checked.result.reason}`,
          details: checked.result.provenance.releaseUrl ?? checked.result.reason,
          updateId: checked.result.available?.tag ?? checked.result.provenance.tag,
          route: "/services/" + encodeURIComponent(checked.serviceId) + "/updates",
          observedAt: checked.result.checkedAt,
        });
      }

      await appendAuditEvent({
        serviceRoot: service.serviceRoot,
        source: "runtime-api",
        action: "service.update.check",
        actor: checkActor.id,
        subject: "update-check",
        serviceId: checked.serviceId,
        method: "POST",
        routeTemplate: "/api/updates/check",
        outcome: checked.result.status === "check_failed" || checked.result.status === "unavailable" ? "failure" : "success",
        statusCode: 200,
        summary: `Update check returned ${checked.result.status}; recommended action ${checked.recommendedAction}.`,
        relatedRevisionId: checked.result.available?.tag ?? null,
      });
    }));
    writeJson(response, 200, result);
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/services/meta") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const payload: ServicesMetaResponse["services"] = await Promise.all(
      runtimeModel.discovered.map((service) => buildPersistedServiceMeta(service.manifest.id, service.serviceRoot)),
    );
    writeJson(response, 200, createServicesMetaResponse(payload));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/dashboard") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const services = await Promise.all(
      runtimeModel.discovered.map((service) =>
        buildDashboardService(service, runtimeModel.registry, runtimeModel.graph, sharedGlobalEnv, permissionActorFromRuntimeAuth(auth)),
      ),
    );

    writeJson(response, 200, createDashboardSummaryResponse(buildDashboardSummary(services)));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/dashboard/services") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const services: DashboardServiceResponse[] = await Promise.all(
      runtimeModel.discovered.map((service) =>
        buildDashboardService(service, runtimeModel.registry, runtimeModel.graph, sharedGlobalEnv, permissionActorFromRuntimeAuth(auth)),
      ),
    );

    writeJson(response, 200, createDashboardServicesResponse(services));
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/dashboard/services/")) {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const serviceId = decodeURIComponent(url.pathname.split("/").filter(Boolean)[3] ?? "");
    const service = runtimeModel.registry.getById(serviceId);

    if (!service) {
      notFound(response);
      return;
    }

    writeJson(
      response,
      200,
      createDashboardServiceDetailResponse(
        await buildDashboardService(service, runtimeModel.registry, runtimeModel.graph, sharedGlobalEnv, permissionActorFromRuntimeAuth(auth)),
      ),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/services/log-info") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const serviceId = url.searchParams.get("service");
    const { type } = parseServiceLogReadRequest(url.searchParams);

    if (!serviceId) {
      throw new ApiError("invalid_request", 400, "Missing required \"service\" query parameter.");
    }

    const service = runtimeModel.registry.getById(serviceId)
      ?? (!serviceId.startsWith("@") ? runtimeModel.registry.getById(`@${serviceId}`) : undefined);
    if (!service) {
      notFound(response);
      return;
    }

    writeJson(
      response,
      200,
      createServiceLogInfoResponse({
        ...(await buildServiceLogInfo(
          service,
          type,
          getLifecycleState(service.manifest.id).runtime.logs.runId ?? "current",
        )),
        stdin: buildServiceStdinCapability(service),
        capabilities: {
          stdin: buildServiceStdinCapability(service),
        },
      }),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/logs/read") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const serviceId = url.searchParams.get("service");
    const { type, sourceId } = parseServiceLogReadRequest(url.searchParams);
    const cursorParam = url.searchParams.get("cursor");
    const beforeParam = url.searchParams.get("before");
    const limitParam = url.searchParams.get("limit");

    if (!serviceId) {
      throw new ApiError("invalid_request", 400, "Missing required \"service\" query parameter.");
    }

    const service = runtimeModel.registry.getById(serviceId)
      ?? (!serviceId.startsWith("@") ? runtimeModel.registry.getById(`@${serviceId}`) : undefined);
    if (!service) {
      notFound(response);
      return;
    }

    const before = parseOptionalInteger(cursorParam) ?? parseOptionalInteger(beforeParam);
    const limit = parseOptionalInteger(limitParam);

    writeJson(
      response,
      200,
      createServiceLogChunkResponse(
        await readServiceLogChunk(
          service,
          before,
          limit,
          type,
          getLifecycleState(service.manifest.id).runtime.logs.runId ?? "current",
          sourceId,
        ),
      ),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/logs/search") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const serviceId = url.searchParams.get("service");
    const type = parseServiceLogReadType(url.searchParams.get("type"));
    const query = url.searchParams.get("q") ?? url.searchParams.get("query");
    const cursor = parseOptionalInteger(url.searchParams.get("cursor"));
    const limit = parseOptionalInteger(url.searchParams.get("limit"));
    const includeArchives = parseBooleanQuery(url.searchParams.get("includeArchives"));

    if (!serviceId) {
      throw new ApiError("invalid_request", 400, "Missing required \"service\" query parameter.");
    }

    if (query === null || query.trim().length === 0) {
      throw new ApiError("invalid_request", 400, "Missing required \"q\" query parameter.");
    }

    const service = runtimeModel.registry.getById(serviceId)
      ?? (!serviceId.startsWith("@") ? runtimeModel.registry.getById(`@${serviceId}`) : undefined);
    if (!service) {
      notFound(response);
      return;
    }

    writeJson(
      response,
      200,
      createServiceLogSearchResponse(await searchServiceLogs(service, query, { cursor, includeArchives, limit, type })),
    );
    return;
  }

  const brokerProxyRoute = matchBrokerManagementProxyRoute(method, url);
  if (brokerProxyRoute) {
    const input = method === "POST" ? await readJsonBody(request) : undefined;
    if (method === "POST" && (!input || typeof input !== "object" || Array.isArray(input))) {
      throw new ApiError("invalid_request", 400, "Secrets Broker management request must be a JSON object.");
    }
    const inputRecord = (input ?? {}) as Record<string, unknown>;
    const ref = typeof inputRecord.ref === "string" ? inputRecord.ref : null;
    await enforcePermission({
      workspaceRoot: config.workspaceRoot,
      serviceId: "@secretsbroker",
      actor: permissionActorFromRuntimeAuth(auth),
      permission: brokerProxyRoute.permission,
      sensitive: brokerProxyRoute.sensitive,
      confirmed: inputRecord.confirm === true,
      method,
      routeTemplate: url.pathname,
      subject: brokerProxyRoute.brokerPath,
    });

    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const rotationImpactPlan = ref && DIRECT_BROKER_ROTATION_MUTATION_PATHS.has(brokerProxyRoute.brokerPath)
      ? buildSecretRotationImpactPlan(runtimeModel.discovered, ref)
      : null;
    if (rotationImpactPlan && brokerRotationMutationRequiresOrchestration(brokerProxyRoute.brokerPath, rotationImpactPlan)) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "secretsbroker.rotation.direct.denied",
        actor: auth.actor.actorId ?? "unknown",
        subject: safeAuditText(ref) ?? undefined,
        serviceId: "@secretsbroker",
        method,
        routeTemplate: "/api/services/@secretsbroker/secrets/rotation/:operation",
        outcome: "failure",
        statusCode: 409,
        summary: "Direct Broker rotation mutation denied because linked services require Core orchestration.",
        reason: "rotation_orchestration_required",
        metadata: {
          impactedServiceCount: rotationImpactPlan.services.length,
          blockerCount: rotationImpactPlan.blockers.length,
        },
      });
      throw new ApiError(
        "rotation_orchestration_required",
        409,
        "This secret is linked to managed services and must be rotated through the Service Lasso orchestration API.",
      );
    }
    const broker = runtimeModel.registry.getById("@secretsbroker");
    const lifecycle = broker ? getLifecycleState(broker.manifest.id) : null;
    if (!broker) {
      throw new ApiError(
        "secrets_broker_not_ready",
        503,
        "Secrets Broker management is unavailable because the broker is not installed.",
      );
    }
    const brokerRuntime = await loadSecretsBrokerRuntimeContext(config.workspaceRoot, runtimeModel.registry);
    const protectedRuntimeReady = Boolean(
      brokerRuntime && lifecycle?.running && lifecycle.installed && lifecycle.configured,
    );

    const requestId = randomUUID();
    const actorId = auth.actor.actorId ?? "unknown";
    const decommissionEvidence = brokerProxyRoute.brokerPath === "/v1/management/secrets/decommission/dry-run"
      ? buildBrokerDecommissionDependencyEvidence(runtimeModel.discovered, ref ?? "")
      : null;
    const brokerBody = method === "POST"
      ? {
          ...inputRecord,
          ...(decommissionEvidence ?? {}),
          requestId,
          serviceId: "@serviceadmin",
          actor: {
            actorId,
            actorKind: auth.actor.kind,
          },
        }
      : undefined;

    try {
      const managementRequest = {
        method: method as "GET" | "POST",
        path: brokerProxyRoute.brokerPath,
        body: brokerBody,
      };
      const result = protectedRuntimeReady
        ? await brokerRuntime!.management(managementRequest)
        : await requestLegacySecretsBrokerManagement(broker, managementRequest);
      if (!result) {
        throw new ApiError(
          "secrets_broker_not_ready",
          503,
          "Secrets Broker protected runtime credentials and legacy operator credentials are unavailable.",
        );
      }
      const successfulReveal = brokerProxyRoute.revealBoundary && result.statusCode === 200;
      if (successfulReveal) {
        if (!ref) {
          throw new ApiError("invalid_request", 400, "Secrets Broker reveal requires a ref.");
        }
        if (protectedRuntimeReady) {
          validateBrokerRevealResponse(result.body, requestId, ref);
        } else {
          validateLegacyBrokerRevealResponse(result.body, ref);
        }
      }
      if (responseContainsForbiddenBrokerMaterial(
        result.body,
        successfulReveal && protectedRuntimeReady,
        0,
        brokerProxyRoute.brokerPath === "/v1/telemetry",
      )) {
        throw new ApiError(
          "broker_contract_invalid",
          502,
          "Secrets Broker management response crossed the allowed value boundary.",
        );
      }

      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: brokerProxyRoute.auditAction,
        actor: actorId,
        subject: safeAuditText(ref) ?? undefined,
        serviceId: "@secretsbroker",
        method,
        routeTemplate: "/api/services/@secretsbroker/:family/:operation",
        outcome: result.statusCode >= 200 && result.statusCode < 300 ? "success" : "failure",
        statusCode: result.statusCode,
        summary: "Secrets Broker management proxy returned a typed broker response.",
        metadata: {
          actorKind: auth.actor.kind,
          brokerPath: brokerProxyRoute.brokerPath.split("?")[0],
        },
      });
      writeJson(response, result.statusCode, result.body);
    } catch (error) {
      if (error instanceof ApiError) throw error;
      if (error instanceof SecretsBrokerManagementError) {
        const statusCode = error.code === "invalid_request" ? 400 : error.code === "broker_unavailable" ? 503 : 502;
        await appendAuditEvent({
          workspaceRoot: config.workspaceRoot,
          source: "runtime-api",
          action: brokerProxyRoute.auditAction,
          actor: actorId,
          subject: safeAuditText(ref) ?? undefined,
          serviceId: "@secretsbroker",
          method,
          routeTemplate: "/api/services/@secretsbroker/:family/:operation",
          outcome: "failure",
          statusCode,
          summary: "Secrets Broker management proxy failed closed.",
          reason: error.code,
          metadata: {
            actorKind: auth.actor.kind,
            brokerPath: brokerProxyRoute.brokerPath.split("?")[0],
          },
        });
        throw new ApiError(error.code, statusCode, error.message);
      }
      throw error;
    }
    return;
  }

  if (url.pathname.startsWith("/api/services/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const serviceId = decodeURIComponent(pathParts[2] ?? "");
    const service = runtimeModel.registry.getById(serviceId);

    if (!service) {
      notFound(response);
      return;
    }

    if (pathParts[3] === "proxy") {
      if (serviceId !== SECRETSBROKER_SERVICE_ID) {
        throw new ApiError(
          "unsupported_service",
          404,
          `Service proxy is not available for "${serviceId}".`,
        );
      }

      const proxyPath = `/${pathParts.slice(4).join("/")}`;
      const brokerRuntime = await loadSecretsBrokerRuntimeContext(
        config.workspaceRoot,
        runtimeModel.registry,
      );
      await proxySecretsBrokerRequest(
        request,
        response,
        service,
        proxyPath,
        url.search,
        brokerRuntime?.operatorRequest,
      );
      return;
    }

    if (pathParts.length === 4 && pathParts[3] === "backup") {
      if (serviceId !== SECRETSBROKER_SERVICE_ID) {
        throw new ApiError(
          "unsupported_service",
          404,
          `Broker backup is not available for "${serviceId}".`,
        );
      }

      if (request.method === "POST") {
        const body = await readJsonBody(request);
        const outputPath =
          body && typeof body === "object" && !Array.isArray(body) && typeof (body as { out?: unknown }).out === "string"
            ? (body as { out: string }).out
            : undefined;
        writeJson(response, 200, await createSecretsBrokerBackup(service, { outputPath }));
        return;
      }
    }

    if (pathParts.length === 4 && pathParts[3] === "restore") {
      if (serviceId !== SECRETSBROKER_SERVICE_ID) {
        throw new ApiError(
          "unsupported_service",
          404,
          `Broker restore is not available for "${serviceId}".`,
        );
      }

      if (request.method === "POST") {
        const body = await readJsonBody(request);
        const archivePath =
          body && typeof body === "object" && !Array.isArray(body) && typeof (body as { in?: unknown }).in === "string"
            ? (body as { in: string }).in
            : "";
        writeJson(response, 200, await restoreSecretsBrokerBackup(service, archivePath));
        return;
      }
    }

    if (serviceId === SECRETSBROKER_SERVICE_ID) {
      const aliasPath = resolveSecretsBrokerAdminAliasPath(pathParts.slice(3).join("/"));
      if (aliasPath) {
        const brokerRuntime = await loadSecretsBrokerRuntimeContext(
          config.workspaceRoot,
          runtimeModel.registry,
        );
        await proxySecretsBrokerRequest(
          request,
          response,
          service,
          aliasPath,
          url.search,
          brokerRuntime?.operatorRequest,
        );
        return;
      }
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "audit") {
      writeJson(
        response,
        200,
        await readAuditEvents({
          serviceRoots: [service.serviceRoot],
          query: {
            ...parseAuditQuery(url.searchParams),
            serviceId,
          },
        }),
      );
      return;
    }

    if (request.method === "PATCH" && pathParts.length === 4 && pathParts[3] === "meta") {
      let auditActor = "unknown";
      let auditReason: string | null = null;
      try {
        const { patch, actor, reason } = parseServiceMetaPatch(await readJsonBody(request));
        auditActor = actor?.trim() || "unknown";
        auditReason = reason?.trim() || null;
        const persisted = await writeServiceMeta(service.serviceRoot, patch);
        const changedFields = [
          patch.favorite !== undefined ? "favorite" : null,
          "dependencyGraphPosition" in patch ? "dependencyGraphPosition" : null,
        ].filter((field): field is string => Boolean(field));

        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.meta.update",
          actor: auditActor,
          subject: "service-meta",
          serviceId,
          method: "PATCH",
          routeTemplate: "/api/services/:serviceId/meta",
          outcome: "success",
          statusCode: 200,
          summary: changedFields.join(", "),
          reason: auditReason,
          metadata: {
            changedFields,
            favorite: persisted.favorite,
            dependencyGraphPosition: persisted.dependencyGraphPosition
              ? {
                  x: persisted.dependencyGraphPosition.x,
                  y: persisted.dependencyGraphPosition.y,
                }
              : null,
          },
        });
        writeJson(
          response,
          200,
          createServiceMetaResponse(serviceId, {
            id: serviceId,
            favorite: persisted.favorite,
            dependencyGraphPosition: persisted.dependencyGraphPosition,
          }),
        );
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.meta.update",
          actor: auditActor,
          subject: "service-meta",
          serviceId,
          method: "PATCH",
          routeTemplate: "/api/services/:serviceId/meta",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: "Failed to update service metadata.",
          reason: getAuditFailureReason(error),
          metadata: {
            validationStatus: "invalid",
          },
        });
        throw error;
      }
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "health") {
      const lifecycle = getLifecycleState(serviceId);
      const health = await evaluateServiceHealth(service.manifest, lifecycle, service.serviceRoot, service, sharedGlobalEnv);
      const recorded = await recordServiceHealthTransitionResult(service, health);
      await emitInboxForHealthTransition(config.workspaceRoot, {
        serviceId,
        running: lifecycle.running,
        health,
        transition: recorded,
      });
      writeJson(response, 200, createServiceHealthResponse(serviceId, health, recorded.history));
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "health" && pathParts[4] === "history") {
      writeJson(response, 200, createServiceHealthHistoryResponse(serviceId, await readServiceHealthHistory(service)));
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "logs") {
      writeJson(response, 200, createServiceLogsResponse(await buildServiceLogs(service, getLifecycleState(serviceId))));
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "metrics") {
      writeJson(response, 200, createServiceMetricsResponse(await buildServiceMetrics(service, getLifecycleState(serviceId))));
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "telemetry") {
      const knownServiceIds = new Set(runtimeModel.discovered.map((candidate) => candidate.manifest.id));
      writeJson(
        response,
        200,
        createServiceTelemetryPreviewResponse(
          await buildServiceTelemetrySnapshot(service, sharedGlobalEnv, knownServiceIds),
        ),
      );
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "variables") {
      const lifecycle = getLifecycleState(serviceId);
      const resolvedPorts = Object.keys(lifecycle.runtime.ports).length > 0 ? lifecycle.runtime.ports : service.manifest.ports ?? {};
      writeJson(
        response,
        200,
        createServiceVariablesResponse(buildServiceVariables(service, sharedGlobalEnv, resolvedPorts)),
      );
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "network") {
      const lifecycle = getLifecycleState(serviceId);
      const resolvedPorts = Object.keys(lifecycle.runtime.ports).length > 0 ? lifecycle.runtime.ports : service.manifest.ports ?? {};
      writeJson(
        response,
        200,
        createServiceNetworkResponse(buildServiceNetwork(service, sharedGlobalEnv, resolvedPorts)),
      );
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "config") {
      writeJson(response, 200, await readServiceConfigDocument(service, config.workspaceRoot));
      return;
    }

    if (request.method === "PUT" && pathParts.length === 4 && pathParts[3] === "config") {
      let requestBody: unknown;
      let body: { content: string; actor?: string; reason?: string | null } | undefined;
      const relativeConfigPath = path.relative(service.serviceRoot, service.manifestPath).split(path.sep).join("/");
      try {
        requestBody = await readJsonBody(request);
        body = parseServiceConfigSaveBody(requestBody);
        const result = await saveServiceConfigDocument(service, config.workspaceRoot, body);
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.config.save",
          actor: result.backup.actor,
          subject: "server.json",
          serviceId,
          method: "PUT",
          routeTemplate: "/api/services/:serviceId/config",
          outcome: "success",
          statusCode: 200,
          summary: "Saved service config document.",
          reason: result.backup.reason,
          relatedRevisionId: result.backup.id,
          metadata: {
            configPath: result.backup.path,
            previousHash: result.backup.previousHash,
            currentHash: result.backup.currentHash,
            validationStatus: result.backup.validationStatus,
          },
        });
        writeJson(response, 200, result);
      } catch (error) {
        const requestRecord =
          requestBody && typeof requestBody === "object" && !Array.isArray(requestBody)
            ? (requestBody as Record<string, unknown>)
            : {};
        const requestedContent = body?.content ?? requestRecord.content;
        const requestedReason = body?.reason ?? (typeof requestRecord.reason === "string" ? requestRecord.reason : null);
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.config.save",
          actor: body?.actor ?? getAuditActor(requestBody),
          subject: "server.json",
          serviceId,
          method: "PUT",
          routeTemplate: "/api/services/:serviceId/config",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: "Failed to save service config document.",
          reason: getAuditFailureReason(error),
          metadata: {
            configPath: relativeConfigPath,
            previousHash: await hashFileContent(service.manifestPath),
            currentHash: typeof requestedContent === "string" ? sha256(requestedContent) : null,
            validationStatus: "invalid",
            requestedReason: typeof requestedReason === "string" && requestedReason.trim() ? requestedReason.trim() : null,
          },
        });
        throw error;
      }
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "config" && pathParts[4] === "backups") {
      writeJson(response, 200, {
        serviceId,
        fileName: "server.json",
        revisions: await listServiceConfigRevisions(service, config.workspaceRoot),
      });
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "config-drift") {
      writeJson(response, 200, {
        drift: await buildServiceConfigDriftReport(service, runtimeModel.registry.list()),
      });
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "secrets" && pathParts[4] === "audit") {
      writeJson(response, 200, buildServiceSecretReferenceAudit(service));
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "secrets" && pathParts[4] === "rotation-readiness") {
      writeJson(response, 200, buildServiceSecretRotationReadinessReport(service));
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "secrets" && pathParts[4] === "provider-auth-required") {
      writeJson(response, 200, buildServiceSecretProviderAuthRequiredSummary(service));
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "secrets" && pathParts[4] === "rotation-plan") {
      const ref = url.searchParams.get("ref")?.trim();
      if (!ref) {
        throw new ApiError("invalid_request", 400, 'Missing required "ref" query parameter.');
      }
      writeJson(response, 200, buildSecretRotationImpactPlan(runtimeModel.discovered, ref));
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "updates") {
      writeJson(response, 200, {
        serviceId,
        update: await readServiceUpdateState(service),
      });
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "recovery") {
      writeJson(response, 200, {
        serviceId,
        recovery: await readServiceRecoveryHistory(service),
      });
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "recovery" && pathParts[4] === "restart-preflight") {
      writeJson(response, 200, {
        serviceId,
        preflight: buildRestartSafetyPreflightReport(service, runtimeModel.registry),
      });
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "setup") {
      writeJson(response, 200, {
        serviceId,
        steps: listSetupStepIds(service),
        setup: getLifecycleState(serviceId).setup,
      });
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "actions") {
      const payload: ServiceActionRunsResponse = {
        serviceId,
        runs: await listServiceActionRuns(service),
      };
      writeJson(response, 200, payload);
      return;
    }

    if (request.method === "GET" && pathParts.length === 6 && pathParts[3] === "actions" && pathParts[5] === "runs") {
      const actionId = decodeURIComponent(pathParts[4] ?? "");
      const payload: ServiceActionRunsResponse = {
        serviceId,
        actionId,
        runs: await listServiceActionRuns(service, actionId),
      };
      writeJson(response, 200, payload);
      return;
    }

    if (request.method === "POST" && pathParts.length === 6 && pathParts[3] === "actions" && pathParts[5] === "runs") {
      const actionId = decodeURIComponent(pathParts[4] ?? "");
      const requestBody = await readJsonBody(request);
      const runRequest = parseServiceActionRunRequest(requestBody);
      const actionDefinition = service.manifest.actions?.[actionId];
      if (!actionDefinition) {
        throw new ApiError("unknown_action", 404, `Unknown action "${actionId}" for service "${service.manifest.id}".`);
      }
      const trustedActor = permissionActorFromRuntimeAuth(auth);
      let auditActor = trustedActor.id;
      try {
        const permission = await enforcePermission({
          serviceRoot: service.serviceRoot,
          serviceId,
          actor: trustedActor,
          permission: "service.action.run",
          sensitive: actionDefinition.requiresConfirmation === true,
          confirmed: runRequest.confirm,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/actions/:actionId/runs",
          subject: actionId,
        });
        auditActor = permission.actor.id;
        runRequest.actor = permission.actor;
        const payload: ServiceActionRunResponse = await runServiceAction(
          service,
          runtimeModel.registry,
          actionId,
          runRequest,
          {
            workspaceRoot: config.workspaceRoot,
            runtimeGenerationId: config.runtimeGenerationId,
            runtimeInstanceId: resolveRuntimeInstanceId(config),
            allocationRevision: config.endpointAllocationPlan?.allocationId,
          },
        );
        if (payload.run.metadata.source === "scheduler" || payload.run.metadata.source === "dagu") {
          await emitOperatorInboxWorkflowEvent(config.workspaceRoot, {
            workflowId: payload.run.metadata.workflowId ?? payload.run.metadata.scheduleId ?? actionId,
            status: payload.run.status,
            summary: `Scheduled action "${actionId}" ${payload.run.status} for service "${serviceId}".`,
            serviceId,
            actionId,
            runId: payload.run.runId,
            scheduleId: payload.run.metadata.scheduleId,
            route: "/services/" + encodeURIComponent(serviceId) + "/actions/" + encodeURIComponent(actionId),
            observedAt: payload.run.finishedAt,
          });
        }
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.action.run",
          actor: auditActor,
          subject: actionId,
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/actions/:actionId/runs",
          outcome: payload.ok ? "success" : "failure",
          statusCode: 200,
          summary: `Service action ${actionId} completed from ${payload.run.metadata.source}.`,
          relatedRevisionId: payload.run.runId,
        });
        writeJson(response, 200, payload);
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.action.run",
          actor: auditActor,
          subject: actionId,
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/actions/:actionId/runs",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: `Failed to run service action ${actionId}.`,
          reason: getAuditFailureReason(error),
        });
        throw error;
      }
      return;
    }

    if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "start-trace") {
      const startTrace = getLifecycleState(serviceId).runtime.startTrace;
      const payload: ServiceStartTraceResponse = {
        serviceId,
        trace: startTrace.current,
        history: startTrace.history,
      };
      writeJson(response, 200, payload);
      return;
    }

    if (request.method === "POST" && pathParts.length >= 5 && pathParts[3] === "setup" && pathParts[4] === "run") {
      const stepId = pathParts.length === 6 ? decodeURIComponent(pathParts[5] ?? "") : undefined;
      const setupActor = permissionActorFromRuntimeAuth(auth);
      const setupPolicy = getDurableHttpMutationPolicy("setup-run");
      try {
        await enforcePermission({
          serviceRoot: service.serviceRoot,
          serviceId,
          actor: setupActor,
          permission: setupPolicy.permission,
          sensitive: setupPolicy.sensitive,
          confirmed: false,
          method: "POST",
          routeTemplate: stepId ? "/api/services/:serviceId/setup/run/:stepId" : "/api/services/:serviceId/setup/run",
          subject: stepId ?? "all",
        });
        const result = await runServiceSetup(service, runtimeModel.registry, {
          stepId,
          includeManual: stepId !== undefined,
          lifecycleOptions: {
            workspaceRoot: config.workspaceRoot,
            runtimeGenerationId: config.runtimeGenerationId,
            runtimeInstanceId: resolveRuntimeInstanceId(config),
            allocationRevision: config.endpointAllocationPlan?.allocationId,
          },
        });
        await writeServiceState(service, result.state);
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.setup.run",
          actor: setupActor.id,
          subject: stepId ?? "all",
          serviceId,
          method: "POST",
          routeTemplate: stepId ? "/api/services/:serviceId/setup/run/:stepId" : "/api/services/:serviceId/setup/run",
          outcome: result.ok ? "success" : "failure",
          statusCode: 200,
          summary: `Setup run completed for ${result.runs.length} step(s), ${result.skipped.length} skipped.`,
          relatedRevisionId: result.runs[0]?.runId ?? null,
        });
        writeJson(response, 200, result);
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.setup.run",
          actor: setupActor.id,
          subject: stepId ?? "all",
          serviceId,
          method: "POST",
          routeTemplate: stepId ? "/api/services/:serviceId/setup/run/:stepId" : "/api/services/:serviceId/setup/run",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: "Failed to run service setup.",
          reason: getAuditFailureReason(error),
        });
        throw error;
      }
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "recovery" && pathParts[4] === "doctor") {
      const doctorActor = permissionActorFromRuntimeAuth(auth);
      const doctorPolicy = getDurableHttpMutationPolicy("recovery-doctor");
      try {
        await enforcePermission({
          serviceRoot: service.serviceRoot,
          serviceId,
          actor: doctorActor,
          permission: doctorPolicy.permission,
          sensitive: doctorPolicy.sensitive,
          confirmed: false,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/recovery/doctor",
          subject: "doctor",
        });
        const doctor = await runAndRecordDoctorPreflight(service);
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.recovery.doctor",
          actor: doctorActor.id,
          subject: "doctor",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/recovery/doctor",
          outcome: doctor.ok ? "success" : "failure",
          statusCode: 200,
          summary: `Recovery doctor completed with ${doctor.steps.length} step(s).`,
        });
        writeJson(response, 200, {
          serviceId,
          doctor,
          recovery: await readServiceRecoveryHistory(service),
        });
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.recovery.doctor",
          actor: doctorActor.id,
          subject: "doctor",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/recovery/doctor",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: "Failed to run recovery doctor.",
          reason: getAuditFailureReason(error),
        });
        throw error;
      }
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "pinned-release"
        && (pathParts[4] === "check" || pathParts[4] === "install")) {
      const install = pathParts[4] === "install";
      const policy = getDurableHttpMutationPolicy(install ? "update-install" : "update-check");
      const body = await readJsonBody(request);
      if (!body || typeof body !== "object" || Array.isArray(body)) {
        throw new ApiError("invalid_request", 400, "A JSON object is required.");
      }
      const input = body as Record<string, unknown>;
      if (install ? Object.keys(input).some(key => key !== "tag" && key !== "confirm")
          || typeof input.tag !== "string" || !/^[A-Za-z0-9][A-Za-z0-9.-]{0,127}$/.test(input.tag)
          : Object.keys(input).length > 0) {
        throw new ApiError("invalid_request", 400, "Invalid pinned release request.");
      }
      const actor = permissionActorFromRuntimeAuth(auth);
      const routeTemplate = install ? "/api/services/:serviceId/pinned-release/install" : "/api/services/:serviceId/pinned-release/check";
      await enforcePermission({
        serviceRoot: service.serviceRoot, serviceId, actor, permission: policy.permission,
        sensitive: policy.sensitive, confirmed: input.confirm === true, method: "POST",
        routeTemplate, subject: "pinned-release",
      });
      try {
        if (install && input.confirm !== true) throw new ApiError("confirmation_required", 403, "Confirm the exact release before installation.");
        const result = install
          ? await installPinnedOperatorRelease(service, input.tag as string)
          : await checkPinnedOperatorRelease(service);
        if (install) {
          await appendAuditEvent({
            serviceRoot: service.serviceRoot, source: "runtime-api", action: "service.update.install",
            actor: actor.id, subject: "pinned-release", serviceId, method: "POST", routeTemplate,
            outcome: "success", statusCode: 200, summary: "Installed the confirmed pinned release.",
          });
        }
        writeJson(response, 200, result);
      } catch (error) {
        if (error instanceof PinnedOperatorReleaseError) throw new ApiError(error.code, error.status, error.message);
        throw error;
      }
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "update" && pathParts[4] === "download") {
      const downloadActor = permissionActorFromRuntimeAuth(auth);
      const downloadPolicy = getDurableHttpMutationPolicy("update-download");
      try {
        await enforcePermission({
          serviceRoot: service.serviceRoot,
          serviceId,
          actor: downloadActor,
          permission: downloadPolicy.permission,
          sensitive: downloadPolicy.sensitive,
          confirmed: false,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/update/download",
          subject: "update-candidate",
        });
        const result = await downloadServiceUpdateCandidate(service);
        await emitOperatorInboxUpdateEvent(config.workspaceRoot, {
          serviceId,
          status: "downloaded",
          summary: `Update candidate ${result.update.downloadedCandidate?.tag ?? result.result.available?.tag ?? "current"} downloaded for service "${serviceId}".`,
          updateId: result.update.downloadedCandidate?.tag ?? result.result.available?.tag,
          route: "/services/" + encodeURIComponent(serviceId) + "/updates",
          observedAt: result.update.downloadedCandidate?.downloadedAt ?? result.update.updatedAt,
        });
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.update.download",
          actor: downloadActor.id,
          subject: "update-candidate",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/update/download",
          outcome: "success",
          statusCode: 200,
          summary: `Downloaded update candidate with status ${result.result.status}.`,
          relatedRevisionId: result.update.available?.tag ?? null,
        });
        writeJson(response, 200, result);
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.update.download",
          actor: downloadActor.id,
          subject: "update-candidate",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/update/download",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: "Failed to download update candidate.",
          reason: getAuditFailureReason(error),
        });
        if (!isPermissionGateError(error)) {
          await emitInboxUpdateFailure(
            config.workspaceRoot,
            serviceId,
            `Update download failed for service "${serviceId}".`,
          );
        }
        throw error;
      }
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "update" && pathParts[4] === "install") {
      const installActor = permissionActorFromRuntimeAuth(auth);
      const installPolicy = getDurableHttpMutationPolicy("update-install");
      try {
        const body = parseUpdateInstallBody(await readJsonBody(request));
        await enforcePermission({
          serviceRoot: service.serviceRoot,
          serviceId,
          actor: installActor,
          permission: installPolicy.permission,
          sensitive: installPolicy.sensitive,
          confirmed: body.confirm,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/update/install",
          subject: "update-candidate",
        });
        const result = await installServiceUpdateCandidate(service, {
          force: body.force,
          registry: runtimeModel.registry,
          workspaceRoot: config.workspaceRoot,
        });
        await emitInboxUpdateInstallOutcome(config.workspaceRoot, result);
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.update.install",
          actor: installActor.id,
          subject: "update-candidate",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/update/install",
          outcome: "success",
          statusCode: 200,
          summary: `Installed update candidate with force=${result.forced}.`,
          relatedRevisionId: result.state.installArtifacts.artifact?.tag ?? null,
        });
        writeJson(response, 200, result);
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.update.install",
          actor: installActor.id,
          subject: "update-candidate",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/update/install",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: "Failed to install update candidate.",
          reason: getAuditFailureReason(error),
        });
        if (!isPermissionGateError(error)) {
          await emitInboxUpdateFailure(
            config.workspaceRoot,
            serviceId,
            `Update install failed for service "${serviceId}".`,
          );
        }
        throw error;
      }
      return;
    }

    if (request.method === "GET" && pathParts.length === 6 && pathParts[3] === "update" && pathParts[4] === "install" && pathParts[5] === "plan") {
      writeJson(response, 200, await buildUpdateInstallDryRunPlan(service, { force: url.searchParams.get("force") === "true" }));
      return;
    }

    if (request.method === "GET" && pathParts.length === 3) {
      writeJson(
        response,
        200,
        createServiceDetailResponse(
          await createServiceSummary(service, runtimeModel.graph, runtimeModel.registry, sharedGlobalEnv),
        ),
      );
      return;
    }

    if (request.method === "POST" && pathParts.length === 4 && pathParts[3] === "stdin") {
      const stdinCapability = buildServiceStdinCapability(service);
      const requestBody = await readJsonBody(request);
      const parsed = parseStdinWriteBody(requestBody);
      const actor = safeAuditText(parsed.actor, "unknown") ?? "unknown";

      if (!stdinCapability.available) {
        await appendAuditEvent({
          workspaceRoot: config.workspaceRoot,
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.stdin.write",
          actor,
          subject: "service-stdin",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/{serviceId}/stdin",
          outcome: "failure",
          statusCode: 409,
          summary: `Rejected stdin write for service "${serviceId}" because no safe stdin channel is available.`,
          reason: stdinCapability.reason ?? "stdin_unavailable",
          metadata: {
            byteLength: Buffer.byteLength(parsed.input, "utf8"),
            policy: stdinCapability.policy ?? "unavailable",
            provider: stdinCapability.provider ?? null,
          },
        });
        throw new ApiError("stdin_unavailable", 409, stdinCapability.reason ?? "No safe stdin channel is advertised.");
      }

      const writeResult = await writeManagedProcessStdin(service.manifest.id, parsed.input);
      if (!writeResult.ok) {
        const statusCode = writeResult.code === "not_running" ? 409 : writeResult.code === "no_pipe" ? 409 : 500;
        await appendAuditEvent({
          workspaceRoot: config.workspaceRoot,
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: "service.stdin.write",
          actor,
          subject: "service-stdin",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/{serviceId}/stdin",
          outcome: "failure",
          statusCode,
          summary: `Rejected stdin write for service "${serviceId}".`,
          reason: writeResult.code,
          metadata: {
            byteLength: Buffer.byteLength(parsed.input, "utf8"),
            policy: stdinCapability.policy ?? "allowed",
            provider: stdinCapability.provider ?? "direct",
          },
        });
        throw new ApiError("stdin_write_failed", statusCode, writeResult.message);
      }

      const audit = await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        serviceRoot: service.serviceRoot,
        source: "runtime-api",
        action: "service.stdin.write",
        actor,
        subject: "service-stdin",
        serviceId,
        method: "POST",
        routeTemplate: "/api/services/{serviceId}/stdin",
        outcome: "success",
        statusCode: 200,
        summary: `Accepted stdin write for service "${serviceId}" (${String(writeResult.byteLength)} bytes).`,
        metadata: {
          byteLength: writeResult.byteLength,
          newlineAppended: writeResult.newlineAppended,
          policy: "allowed",
          provider: stdinCapability.provider ?? "direct",
        },
      });

      writeJson(response, 200, {
        serviceId: service.manifest.id,
        accepted: true,
        auditId: audit.id,
        message: "Input accepted by runtime stdin.",
      });
      return;
    }

if (request.method === "GET" && pathParts.length === 4 && pathParts[3] === "terminal") {
      writeJson(response, 200, {
        serviceId: service.manifest.id,
        ...inspectTerminalSession(service.manifest.id),
      });
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "terminal" && pathParts[4] === "attach") {
      const result = attachTerminalSession(service.manifest.id);
      if (!result.ok) {
        throw new ApiError(result.code, 409, result.message);
      }
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        serviceRoot: service.serviceRoot,
        source: "runtime-api",
        action: "service.terminal.attach",
        actor: permissionActorFromRuntimeAuth(auth).id,
        subject: "service-terminal",
        serviceId,
        method: "POST",
        routeTemplate: "/api/services/{serviceId}/terminal/attach",
        outcome: "success",
        statusCode: 200,
        summary: `Attached a terminal session for service "${serviceId}".`,
        metadata: { rows: result.rows, cols: result.cols, readOnly: result.readOnly },
      });
      writeJson(response, 200, { serviceId: service.manifest.id, ...result });
      return;
    }

    if (request.method === "GET" && pathParts.length === 5 && pathParts[3] === "terminal" && pathParts[4] === "output") {
      const token = request.headers["x-service-lasso-terminal-token"];
      const terminalAuth = authorizeTerminalSession(service.manifest.id, typeof token === "string" ? token : null);
      if (!terminalAuth.ok) {
        throw new ApiError(terminalAuth.code, terminalAuth.code === "unauthorized" ? 401 : 409, "A valid terminal session token is required.");
      }
      const after = Number.parseInt(url.searchParams.get("after") ?? "0", 10);
      writeJson(response, 200, {
        serviceId: service.manifest.id,
        ...readTerminalOutput(service.manifest.id, Number.isFinite(after) ? after : 0),
      });
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "terminal" && pathParts[4] === "input") {
      const token = request.headers["x-service-lasso-terminal-token"];
      const terminalAuth = authorizeTerminalSession(service.manifest.id, typeof token === "string" ? token : null);
      if (!terminalAuth.ok) {
        throw new ApiError(terminalAuth.code, terminalAuth.code === "unauthorized" ? 401 : 409, "A valid terminal session token is required.");
      }
      const body = (await readJsonBody(request)) as { data?: unknown };
      const data = typeof body.data === "string" ? Buffer.from(body.data, "base64") : Buffer.alloc(0);
      if (data.byteLength > TERMINAL_INPUT_LIMIT_BYTES) {
        throw new ApiError("terminal_input_too_large", 413, "Terminal input exceeds the bounded frame size.");
      }
      const result = writeTerminalInput(service.manifest.id, data);
      if (!result.ok) {
        const status = result.code === "invalid" ? 400 : result.code === "read_only" ? 403 : 409;
        throw new ApiError(result.code, status, result.message);
      }
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        serviceRoot: service.serviceRoot,
        source: "runtime-api",
        action: "service.terminal.input",
        actor: permissionActorFromRuntimeAuth(auth).id,
        subject: "service-terminal",
        serviceId,
        method: "POST",
        routeTemplate: "/api/services/{serviceId}/terminal/input",
        outcome: "success",
        statusCode: 200,
        summary: `Accepted terminal input for service "${serviceId}" (${String(result.byteLength)} bytes).`,
        metadata: { byteLength: result.byteLength },
      });
      writeJson(response, 200, { serviceId: service.manifest.id, accepted: true, byteLength: result.byteLength });
      return;
    }

    if (request.method === "POST" && pathParts.length === 5 && pathParts[3] === "terminal" && pathParts[4] === "resize") {
      const token = request.headers["x-service-lasso-terminal-token"];
      const terminalAuth = authorizeTerminalSession(service.manifest.id, typeof token === "string" ? token : null);
      if (!terminalAuth.ok) {
        throw new ApiError(terminalAuth.code, terminalAuth.code === "unauthorized" ? 401 : 409, "A valid terminal session token is required.");
      }
      const body = (await readJsonBody(request)) as { rows?: unknown; cols?: unknown };
      const rows = typeof body.rows === "number" ? body.rows : Number.NaN;
      const cols = typeof body.cols === "number" ? body.cols : Number.NaN;
      const result = resizeTerminalSession(service.manifest.id, rows, cols);
      if (!result.ok) {
        const status = result.code === "invalid" ? 400 : result.code === "read_only" ? 403 : 409;
        throw new ApiError(result.code, status, result.message);
      }
      writeJson(response, 200, { serviceId: service.manifest.id, resized: true, rows, cols });
      return;
    }

    if (request.method === "POST" && pathParts.length === 4) {
      const action = pathParts[3];
      const lifecyclePolicy = getServiceLifecycleActionPolicy(action);
      if (!lifecyclePolicy) {
        throw new ApiError("invalid_action", 400, `Unknown lifecycle action: ${action}`);
      }
      const body = parseLifecycleActionBody(await readJsonBody(request));
      const lifecycleActor = permissionActorFromRuntimeAuth(auth);
      try {
        await enforcePermission({
          serviceRoot: service.serviceRoot,
          serviceId,
          actor: lifecycleActor,
          permission: lifecyclePolicy.permission,
          sensitive: lifecyclePolicy.sensitive,
          confirmed: body.confirm,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/:action",
          subject: action,
        });
        const result = await executeLifecycleAction(
          action,
          service,
          runtimeModel.registry,
          config.workspaceRoot,
          config.endpointAllocationPlan,
          config.runtimeGenerationId,
          resolveRuntimeInstanceId(config),
          { kind: "authenticated-request", actor: lifecycleActor, confirmed: body.confirm },
        );
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: `service.lifecycle.${action}`,
          actor: lifecycleActor.id,
          subject: "service-lifecycle",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/:action",
          outcome: result.ok ? "success" : "failure",
          statusCode: 200,
          summary: result.message,
        });
        writeJson(response, 200, result);
      } catch (error) {
        await appendAuditEvent({
          serviceRoot: service.serviceRoot,
          source: "runtime-api",
          action: `service.lifecycle.${action}`,
          actor: lifecycleActor.id,
          subject: "service-lifecycle",
          serviceId,
          method: "POST",
          routeTemplate: "/api/services/:serviceId/:action",
          outcome: "failure",
          statusCode: getApiErrorStatusCode(error),
          summary: `Failed to execute lifecycle action ${action}.`,
          reason: getAuditFailureReason(error),
        });
        await emitInboxLifecycleFailure(config.workspaceRoot, serviceId, action);
        throw error;
      }
      return;
    }
  }

  if (request.method === "GET" && url.pathname === "/api/runtime") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const serviceSummaries = await Promise.all(
      runtimeModel.discovered.map((service) =>
        createServiceSummary(service, runtimeModel.graph, runtimeModel.registry, sharedGlobalEnv),
      ),
    );
    const runningServices = serviceSummaries.filter((service) => service.lifecycle?.running).length;
    const healthyServices = serviceSummaries.filter((service) => service.health?.healthy).length;

    writeJson(
      response,
      200,
      createRuntimeSummaryResponse({
        servicesRoot: config.servicesRoot,
        workspaceRoot: config.workspaceRoot,
        totalServices: runtimeModel.registry.count(),
        enabledServices: runtimeModel.registry.countEnabled(),
        dependencyEdges: runtimeModel.graph.listEdges().length,
        runningServices,
        healthyServices,
      }),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/instance") {
    writeJson(response, 200, await createRuntimeInstanceSnapshot(config, {
      generationId: config.runtimeGenerationId,
    }));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/doctor") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, await buildRuntimeDoctorStatus({
      config,
      registry: runtimeModel.registry,
      graph: runtimeModel.graph,
    }));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/security") {
    writeJson(response, 200, createRuntimeAuthResponse(auth));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/settings/startup") {
    writeJson(response, 200, { startup: await readRuntimeStartupSettings(config.workspaceRoot) });
    return;
  }

  if (request.method === "PUT" && url.pathname === "/api/runtime/settings/startup") {
    const input = parseRuntimeStartupSettingsBody(await readJsonBody(request));
    const actor = permissionActorFromRuntimeAuth(auth);
    try {
      await enforcePermission({
        workspaceRoot: config.workspaceRoot,
        actor,
        permission: "service:configure",
        sensitive: false,
        confirmed: false,
        method: "PUT",
        routeTemplate: "/api/runtime/settings/startup",
        subject: "runtime-startup",
      });
      const startup = await writeRuntimeStartupSettings(config.workspaceRoot, input);
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "runtime.startup-settings.updated",
        actor: actor.id,
        subject: "runtime-startup",
        method: "PUT",
        routeTemplate: "/api/runtime/settings/startup",
        outcome: "success",
        statusCode: 200,
        summary: "Updated the runtime automatic startup preference.",
      });
      writeJson(response, 200, { startup });
    } catch (error) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "runtime.startup-settings.updated",
        actor: actor.id,
        subject: "runtime-startup",
        method: "PUT",
        routeTemplate: "/api/runtime/settings/startup",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        summary: "Failed to update the runtime automatic startup preference.",
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/runtime/auth/local") {
    const parsed = parseLocalAuthValidateInput(await readJsonBody(request));
    if (typeof parsed === "string") {
      throw new ApiError("invalid_request", 400, parsed);
    }
    const result = validateLocalAuth(parsed, localAuth, {
      clientAddress: auth.request.clientAddress,
      forceSso: localAuth.forceSso,
      local: auth.request.local,
    });
    await appendAuditEvent({
      workspaceRoot: config.workspaceRoot,
      source: "runtime-api",
      action: result.ok ? "auth.local.accepted" : "auth.local.denied",
      actor: result.ok ? "local-operator" : "unauthenticated",
      method: "POST",
      routeTemplate: "/api/runtime/auth/local",
      outcome: result.ok ? "success" : "failure",
      statusCode: result.ok ? 200 : result.statusCode,
      summary: result.ok
        ? "Local operator authentication succeeded."
        : "Local operator authentication was rejected.",
      reason: result.ok ? "local_auth_accepted" : result.error,
      metadata: {
        method: parsed.method,
        clientAddress: auth.request.clientAddress,
        forceSso: localAuth.forceSso,
      },
    });
    if (!result.ok) {
      throw new ApiError(
        result.error,
        result.statusCode,
        result.error === "force_sso_required"
          ? "Remote local login is disabled because FORCE_SSO is enabled."
          : result.error === "local_auth_rate_limited"
            ? "Too many remote local-login attempts. Retry later or use loopback break-glass."
            : "Local operator authentication was rejected.",
      );
    }
    writeJson(response, 200, {
      auth: {
        ...createRuntimeAuthResponse(auth).auth,
        actor: {
          authenticated: true,
          kind: "local-token",
          actorId: "local-admin-token",
        },
        mode: "local-token",
        blockers: [],
      },
      session: {
        kind: "local-token",
        token: result.sessionToken,
      },
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/auth/first-run") {
    if (!auth.request.local) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "auth.first-run.denied",
        actor: "unauthenticated",
        method: "GET",
        routeTemplate: "/api/runtime/auth/first-run",
        outcome: "failure",
        statusCode: 403,
        summary: "Remote first-run credential reveal was denied.",
        reason: "first_run_loopback_only",
        metadata: {
          clientAddress: auth.request.clientAddress,
        },
      });
      throw new ApiError(
        "first_run_loopback_only",
        403,
        "First-run credentials are only available on loopback.",
      );
    }
    const envelope = await readFirstRunEnvelope(config.workspaceRoot);
    if (!envelope) {
      const state = await readLocalOperatorAuthState(config.workspaceRoot);
      if (state && state.credentialsAcknowledged === false) {
        throw new ApiError(
          "first_run_vault_not_ready",
          503,
          "First-run credentials are not in Secrets Broker yet.",
        );
      }
      throw new ApiError(
        "first_run_not_pending",
        404,
        "First-run credentials are not pending.",
      );
    }
    await appendAuditEvent({
      workspaceRoot: config.workspaceRoot,
      source: "runtime-api",
      action: "auth.first-run.revealed",
      actor: "local-root",
      method: "GET",
      routeTemplate: "/api/runtime/auth/first-run",
      outcome: "success",
      statusCode: 200,
      summary: "Loopback first-run credentials were revealed without logging secret values.",
      reason: "first_run_pending",
      metadata: {
        username: envelope.username,
        pending: true,
        vaultPath: LOCAL_OPERATOR_SECRET_KV_PATH,
        vaultFieldNames: [...FIRST_RUN_VAULT_FIELD_NAMES],
      },
    });
    writeJson(response, 200, {
      firstRun: {
        pending: true,
        username: envelope.username,
        token: envelope.token,
        password: envelope.password,
        vaultPath: LOCAL_OPERATOR_SECRET_KV_PATH,
        vaultFieldNames: [...FIRST_RUN_VAULT_FIELD_NAMES],
      },
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/runtime/auth/first-run/acknowledge") {
    if (!auth.request.local) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "auth.first-run.acknowledge.denied",
        actor: "unauthenticated",
        method: "POST",
        routeTemplate: "/api/runtime/auth/first-run/acknowledge",
        outcome: "failure",
        statusCode: 403,
        summary: "Remote first-run acknowledge was denied.",
        reason: "first_run_loopback_only",
        metadata: {
          clientAddress: auth.request.clientAddress,
        },
      });
      throw new ApiError(
        "first_run_loopback_only",
        403,
        "First-run acknowledge is only available on loopback.",
      );
    }
    const acknowledged = await acknowledgeLocalOperatorFirstRun(config.workspaceRoot);
    clearLocalAuthMaterialCache();
    if (!acknowledged) {
      throw new ApiError(
        "first_run_not_pending",
        404,
        "First-run credentials are not pending.",
      );
    }
    await appendAuditEvent({
      workspaceRoot: config.workspaceRoot,
      source: "runtime-api",
      action: "auth.first-run.acknowledged",
      actor: "local-root",
      method: "POST",
      routeTemplate: "/api/runtime/auth/first-run/acknowledge",
      outcome: "success",
      statusCode: 200,
      summary: "Operator acknowledged that first-run credentials were saved.",
      reason: "first_run_acknowledged",
      metadata: {
        credentialsAcknowledged: true,
      },
    });
    writeJson(response, 200, {
      firstRun: {
        pending: false,
        credentialsAcknowledged: true,
      },
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/security") {
    writeJson(response, 200, {
      security: createRuntimeAuthResponse(auth),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/capabilities") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(
      response,
      200,
      createRuntimeCapabilitiesResponse({
        version: config.version,
        services: runtimeModel.discovered,
        features: config.features,
      }),
    );
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/endpoints/allocation") {
    writeJson(response, 200, {
      allocation: await readRuntimeEndpointAllocationPlan(config.workspaceRoot),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/ports/conflict") {
    const port = parseOptionalInteger(url.searchParams.get("port"));
    if (!isUsablePort(port)) {
      throw new ApiError("invalid_request", 400, '"port" query parameter must be an integer between 1 and 65535.');
    }

    writeJson(
      response,
      200,
      await explainPortConflict({
        workspaceRoot: config.workspaceRoot,
        host: url.searchParams.get("host"),
        port,
        serviceId: url.searchParams.get("serviceId"),
        portName: url.searchParams.get("portName"),
      }),
    );
    return;
  }

  // #1463 has its own closed surface. The default resolver intentionally
  // refuses creation until an independently owner-pinned producer catalog is
  // installed; it is not a generic upload endpoint.
  if (url.pathname === "/api/v1/service-transfers" || /^\/api\/v1\/service-transfers\/stg_[A-Za-z0-9_-]{32}(?:\/(?:chunks\/(?:0|[1-9][0-9]{0,1})|finalize|confirmation|registration))?$/u.test(url.pathname)) {
    if ([...url.searchParams.keys()].length !== 0) throw new ApiError("invalid_request", 400, "Transfer request query is invalid.");
    const preliminary = /^\/api\/v1\/service-transfers\/stg_[A-Za-z0-9_-]{32}(?:\/(.*))?$/u.exec(url.pathname);
    parseClosedTransferHeaders(request, request.method, preliminary?.[1] ?? "");
    const authorization = transferBearerCredential(request);
    void authorization; // trusted request-policy authentication remains authoritative.
    const permissionActor = permissionActorFromRuntimeAuth(auth);
    await enforcePermission({ workspaceRoot: config.workspaceRoot, actor: permissionActor, permission: "service:configure", method: request.method ?? "GET", routeTemplate: "/api/v1/service-transfers", subject: "release-asset" });
    // This is a normal-startup-owned opaque record. The route only reads it;
    // neither a caller nor an API option can choose or mint a workspace bucket.
    const workspaceId = await readWorkspaceAuthority({ workspaceRoot: config.workspaceRoot, servicesRoot: config.servicesRoot });
    if (!workspaceId) throw new ApiError("registration_unavailable", 503, "Staged transfer workspace authority is unavailable.");
    const actor = { id: permissionActor.id, workspaceId, canConfigure: true };
    const adapter = config.stagedServiceTransfer ?? {
      resolver: new ServiceProducerReleaseResolver(config.stagedServiceTransferCatalogPath),
      importer: createStagedReleaseAssetImporter({ servicesRoot: config.servicesRoot }),
    };
    const transfer = new StagedServiceTransfer(config.workspaceRoot, adapter.resolver, adapter.importer, adapter.now ?? Date.now, {
      claim: async (input) => {
        const operation = await claimStagedRegistrationOperation({
          workspaceRoot: config.workspaceRoot, actorId: input.actorId, workspaceId: input.workspaceId,
          idempotencyKey: input.idempotencyKey, fingerprint: input.fingerprint, stageId: input.stageId,
          byteObjectId: input.byteObjectId, byteLength: input.byteLength, fullDigest: input.fullDigest,
          repo: input.identity.repo, releaseTag: input.identity.releaseTag, commitSha: input.identity.commitSha,
          serviceId: input.identity.targetServiceId, manifestSha256: input.identity.manifestSha256,
          releaseId: input.identity.releaseId, platform: input.identity.platform, assetName: input.identity.assetName,
          archiveType: input.identity.archiveType, manifestAssetId: input.identity.manifestAssetId ?? null,
          checksumAssetId: input.identity.checksumAssetId ?? null,
        });
        return { id: operation.id, state: operation.status, replayed: operation.replayed };
      },
      complete: async (input) => await completeStagedRegistrationOperation({ workspaceRoot: config.workspaceRoot, ...input }),
    });
    try {
      if (request.method === "POST" && url.pathname === "/api/v1/service-transfers") {
        const body = await readTransferJsonBody(request, { maxBytes: 8 * 1024 });
        const provenance = body && typeof body === "object" && !Array.isArray(body) ? (body as { provenance?: unknown }).provenance : null;
        if (!body || typeof body !== "object" || Array.isArray(body) || Object.keys(body).length !== 4 ||
          !Object.prototype.hasOwnProperty.call(body, "targetServiceId") || !Object.prototype.hasOwnProperty.call(body, "provenance") ||
          !Object.prototype.hasOwnProperty.call(body, "platform") || !Object.prototype.hasOwnProperty.call(body, "manifestSchemaVersion") ||
          !provenance || typeof provenance !== "object" || Array.isArray(provenance) || Object.keys(provenance).length !== 3 ||
          !Object.prototype.hasOwnProperty.call(provenance, "repo") || !Object.prototype.hasOwnProperty.call(provenance, "releaseTag") || !Object.prototype.hasOwnProperty.call(provenance, "commitSha")) {
          throw new ApiError("invalid_request", 400, "Transfer create body is invalid.");
        }
        const created = await transfer.create(actor, body as { targetServiceId: string; provenance: { repo: string; releaseTag: string; commitSha: string }; platform: string; manifestSchemaVersion: string });
        writeJson(response, 201, created); return;
      }
      const match = /^\/api\/v1\/service-transfers\/(stg_[A-Za-z0-9_-]{32})(?:\/(.*))?$/u.exec(url.pathname);
      if (!match) { notFound(response); return; }
      const stageId = match[1]!, tail = match[2] ?? "";
      if (request.method === "GET" && !tail) { writeJson(response, 200, await transfer.status(actor, stageId)); return; }
      if (request.method === "PUT" && /^chunks\/(0|[1-9][0-9]{0,1})$/u.test(tail)) {
        const token = exactTransferHeader(request, "x-service-transfer-token", /^sut_[A-Za-z0-9_-]{43}$/u);
        const digest = exactTransferHeader(request, "x-chunk-sha256", /^[a-f0-9]{64}$/u);
        const range = parseTransferRange(exactTransferHeader(request, "content-range", /^bytes [0-9]+-[0-9]+\/[0-9]+$/u));
        await transfer.upload(actor, stageId, Number(tail.slice(7)), token, digest, await readBinaryBody(request, 1024 * 1024), range);
        response.statusCode = 204; response.end(); return;
      }
      if (request.method === "POST" && tail === "finalize") { writeJson(response, 200, await transfer.finalize(actor, stageId)); return; }
      if (request.method === "POST" && tail === "confirmation") { writeJson(response, 200, await transfer.confirmation(actor, stageId)); return; }
      if (request.method === "POST" && tail === "registration") {
        const confirmation = exactTransferHeader(request, "x-service-transfer-confirmation", /^scf_[A-Za-z0-9_-]{32}$/u);
        const body = await readTransferJsonBody(request, { maxBytes: 8 * 1024 });
        if (!body || typeof body !== "object" || Array.isArray(body) || Object.keys(body).length !== 1 || typeof (body as { idempotencyKey?: unknown }).idempotencyKey !== "string") throw new ApiError("invalid_request", 400, "Transfer registration body is invalid.");
        const registered = await transfer.register(actor, stageId, confirmation, (body as { idempotencyKey: string }).idempotencyKey);
        writeJson(response, registered.replayed ? 200 : 202, { operation: registered.operation, replayed: registered.replayed }); return;
      }
    } catch (error) {
      if (error instanceof TransferError) throw new ApiError(error.code, error.statusCode, "Staged service transfer request denied.");
      throw error;
    }
    notFound(response); return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/operator/operations/")) {
    const operationId = decodeURIComponent(url.pathname.slice("/api/operator/operations/".length));
    if (!operationId || operationId.includes("/")) {
      throw new ApiError("operation_not_found", 404, "Service registration operation was not found.");
    }
    const actor = permissionActorFromRuntimeAuth(auth);
    writeJson(response, 200, {
      operation: await readRemoteServiceRegistrationOperation({
        workspaceRoot: config.workspaceRoot,
        actor,
        operationId,
      }),
    });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/runtime/actions/importService") {
    const body = parseRemoteServiceRegistrationRequest(await readJsonBody(request));
    const actor = permissionActorFromRuntimeAuth(auth);
    const policy = getDurableHttpMutationPolicy("service-registration");
    try {
      await enforcePermission({
        workspaceRoot: config.workspaceRoot,
        actor,
        permission: policy.permission,
        sensitive: policy.sensitive,
        confirmed: true,
        method: "POST",
        routeTemplate: "/api/runtime/actions/importService",
        subject: body.repo,
      });
      const operation = await registerReleasedService({
        workspaceRoot: config.workspaceRoot,
        servicesRoot: config.servicesRoot,
        actor,
        request: body,
        ...(config.operatorReleaseRegistrationSource ? { releaseSource: config.operatorReleaseRegistrationSource } : {}),
      });
      const statusCode = operation.replayed ? 200 : operation.status === "completed" ? 201 : 409;
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "runtime.importService",
        actor: actor.id,
        subject: operation.serviceId,
        method: "POST",
        routeTemplate: "/api/runtime/actions/importService",
        outcome: operation.status === "completed" ? "success" : "failure",
        statusCode,
        summary: operation.replayed ? "Replayed service registration operation." : "Recorded service registration operation.",
        reason: operation.errorCode,
      });
      writeJson(response, statusCode, { operation });
    } catch (error) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "runtime.importService",
        actor: actor.id,
        subject: body.repo,
        method: "POST",
        routeTemplate: "/api/runtime/actions/importService",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        summary: "Failed to register released service.",
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "POST" && url.pathname.startsWith("/api/runtime/actions/")) {
    const action = url.pathname.split("/").filter(Boolean)[3];

    if (action === "shutdown") {
      const body = parseLifecycleActionBody(await readJsonBody(request));
      const shutdownActor = permissionActorFromRuntimeAuth(auth);
      await enforcePermission({
        workspaceRoot: config.workspaceRoot,
        actor: shutdownActor,
        permission: "runtime:shutdown",
        sensitive: true,
        confirmed: body.confirm,
        method: "POST",
        routeTemplate: "/api/runtime/actions/shutdown",
        subject: "runtime",
      });
      const stop = config.runtimeShutdownSlot?.invoke;
      if (!stop) {
        throw new ApiError("runtime_shutdown_unavailable", 503, "Runtime shutdown is not registered for this listener.");
      }
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "runtime.shutdown",
        actor: shutdownActor.id,
        subject: "runtime",
        method: "POST",
        routeTemplate: "/api/runtime/actions/shutdown",
        outcome: "success",
        statusCode: 202,
        summary: "Accepted confirmed runtime shutdown.",
      });
      writeJson(response, 202, {
        ok: true,
        action: "shutdown",
        accepted: true,
      });
      queueMicrotask(() => {
        void stop();
      });
      return;
    }

    if (action !== "startAll" && action !== "stopAll" && action !== "autostart" && action !== "reload") {
      throw new ApiError("invalid_action", 400, `Unknown runtime action: ${action}`);
    }

    const orchestrationActor = permissionActorFromRuntimeAuth(auth);
    const orchestrationPolicy = getRuntimeOrchestrationActionPolicy(action);
    if (!orchestrationPolicy) {
      throw new ApiError("invalid_action", 400, `Unknown runtime action: ${action}`);
    }
    const body = parseLifecycleActionBody(await readJsonBody(request));
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    try {
      await enforcePermission({
        workspaceRoot: config.workspaceRoot,
        actor: orchestrationActor,
        permission: orchestrationPolicy.permission,
        sensitive: orchestrationPolicy.sensitive,
        confirmed: body.confirm,
        method: "POST",
        routeTemplate: "/api/runtime/actions/:action",
        subject: action,
      });
      const result = await executeRuntimeOrchestrationAction(
        action,
        runtimeModel,
        config.workspaceRoot,
        config.endpointAllocationPlan,
        config.runtimeGenerationId,
        resolveRuntimeInstanceId(config),
      );
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: `runtime.${action}`,
        actor: orchestrationActor.id,
        subject: "runtime",
        method: "POST",
        routeTemplate: "/api/runtime/actions/:action",
        outcome: result.ok ? "success" : "failure",
        statusCode: 200,
        summary: `Runtime action ${action} completed for ${result.results.length} service result(s).`,
      });
      writeJson(response, 200, result);
    } catch (error) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: `runtime.${action}`,
        actor: orchestrationActor.id,
        subject: "runtime",
        method: "POST",
        routeTemplate: "/api/runtime/actions/:action",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        summary: `Failed to execute runtime action ${action}.`,
        reason: getAuditFailureReason(error),
      });
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/runtime/actions/importService/plan") {
    const manifestPath = url.searchParams.get("manifestPath");
    if (!manifestPath) {
      throw new ApiError("invalid_request", 400, '"manifestPath" query parameter is required.');
    }

    writeJson(
      response,
      200,
      await buildAppServiceImportDryRunPlan({
        manifestPath,
        servicesRoot: config.servicesRoot,
      }),
    );
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/runtime/actions/") && url.pathname.endsWith("/plan")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const action = pathParts[3];

    if (action !== "startAll" && action !== "stopAll" && action !== "autostart") {
      throw new ApiError("invalid_action", 400, "Unknown runtime plan action: " + action);
    }

    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, buildRuntimeOrchestrationDryRunPlan(action, runtimeModel.graph, runtimeModel.registry));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/dependencies") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(
      response,
      200,
      createDependenciesResponse({
        nodes: runtimeModel.graph.listNodes(),
        edges: runtimeModel.graph.listEdges(),
      }),
    );
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/dependencies/")) {
    const pathParts = url.pathname.split("/").filter(Boolean);
    const serviceId = decodeURIComponent(pathParts[2] ?? "");

    if (pathParts.length === 4 && pathParts[3] === "dependents") {
      const runtimeModel = await loadRuntimeModel(config.servicesRoot);
      writeJson(response, 200, createDependencyReverseLookupResponse(runtimeModel.graph.getReverseDependencies(serviceId)));
      return;
    }
  }

  if (request.method === "GET" && url.pathname === "/api/diagnostics/dependencies") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    writeJson(response, 200, {
      diagnostics: await buildBaselineDependencyDiagnostics(
        runtimeModel.discovered,
        runtimeModel.registry,
        runtimeModel.graph,
        sharedGlobalEnv,
      ),
    });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/diagnostics/bundle") {
    const serviceId = url.searchParams.get("serviceId") ?? undefined;
    const bundle = await buildDiagnosticsBundle({
      servicesRoot: config.servicesRoot,
      workspaceRoot: config.workspaceRoot,
      version: config.version,
      serviceId,
    });
    await emitOperatorInboxDiagnosticsEvent(config.workspaceRoot, {
      kind: "diagnostics.completed",
      summary: `Diagnostics bundle prepared for ${serviceId ? `service "${serviceId}"` : "runtime"}.`,
      serviceId: serviceId ?? null,
      backupExportId: "diagnostics:" + bundle.generatedAt,
      route: "/api/diagnostics/bundle" + (serviceId ? "?serviceId=" + encodeURIComponent(serviceId) : ""),
      observedAt: bundle.generatedAt,
    });
    writeJson(response, 200, bundle);
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/secrets/audit") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, buildSecretReferenceAudit(runtimeModel.discovered));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/secrets/rotation-readiness") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, buildSecretRotationReadinessReport(runtimeModel.discovered));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/secrets/provider-auth-required") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, buildSecretProviderAuthRequiredSummary(runtimeModel.discovered));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/secrets/rotation-plan") {
    const ref = url.searchParams.get("ref")?.trim();
    if (!ref) {
      throw new ApiError("invalid_request", 400, 'Missing required "ref" query parameter.');
    }
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, buildSecretRotationImpactPlan(runtimeModel.discovered, ref));
    return;
  }

  if (request.method === "GET" && url.pathname.startsWith("/api/secrets/rotation/operations/")) {
    const operationId = decodeURIComponent(url.pathname.split("/").filter(Boolean)[4] ?? "");
    await enforcePermission({
      workspaceRoot: config.workspaceRoot,
      actor: permissionActorFromRuntimeAuth(auth),
      permission: "workspace:read",
      sensitive: false,
      confirmed: false,
      method: "GET",
      routeTemplate: "/api/secrets/rotation/operations/:operationId",
      subject: operationId,
    });
    const operation = await readSecretRotationExecutionState(config.workspaceRoot, operationId);
    if (!operation) throw new ApiError("rotation_operation_not_found", 404, "Rotation operation was not found.");
    writeJson(response, 200, { operation });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/secrets/rotation/execute") {
    const body = await readJsonBody(request);
    if (!body || typeof body !== "object" || Array.isArray(body)) {
      throw new ApiError("invalid_request", 400, "Rotation execution request must be a JSON object.");
    }
    const input = body as Record<string, unknown>;
    const actorId = auth.actor.actorId ?? "unknown";
    await enforcePermission({
      workspaceRoot: config.workspaceRoot,
      serviceId: "@secretsbroker",
      actor: permissionActorFromRuntimeAuth(auth),
      permission: "security:manage",
      sensitive: true,
      confirmed: input.confirm === true,
      method: "POST",
      routeTemplate: "/api/secrets/rotation/execute",
      subject: typeof input.ref === "string" ? input.ref : "rotation",
    });
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const broker = runtimeModel.registry.getById("@secretsbroker");
    const brokerLifecycle = broker ? getLifecycleState(broker.manifest.id) : null;
    const brokerRuntime = config.secretRotationTestHooks?.brokerRuntime ?? (
      broker && brokerLifecycle?.running && brokerLifecycle.installed && brokerLifecycle.configured
        ? await loadSecretsBrokerRuntimeContext(config.workspaceRoot, runtimeModel.registry)
        : null
    );
    if (!brokerRuntime) {
      throw new ApiError("secrets_broker_not_ready", 503, "Secrets Broker must be prepared, running, and authenticated before rotation.");
    }
    try {
      const operation = await executeSecretRotation({
        operationId: typeof input.operationId === "string" ? input.operationId : "",
        ref: typeof input.ref === "string" ? input.ref : "",
        planFingerprint: typeof input.planFingerprint === "string" ? input.planFingerprint : "",
        reason: typeof input.reason === "string" ? input.reason : "",
        confirm: input.confirm === true,
        value: typeof input.value === "string" ? input.value : undefined,
        actorId,
      }, {
        workspaceRoot: config.workspaceRoot,
        services: runtimeModel.discovered,
        registry: runtimeModel.registry,
        brokerRuntime,
        runtimeGenerationId: config.runtimeGenerationId,
        runtimeInstanceId: resolveRuntimeInstanceId(config),
        allocationId: config.endpointAllocationPlan?.allocationId,
        plannedPortsByService: config.endpointAllocationPlan
          ? servicePortsFromEndpointAllocation(config.endpointAllocationPlan)
          : undefined,
      });
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "secrets.rotation.execute",
        actor: actorId,
        subject: safeAuditText(operation.ref) ?? undefined,
        serviceId: "@secretsbroker",
        method: "POST",
        routeTemplate: "/api/secrets/rotation/execute",
        outcome: operation.outcome === "committed" ? "success" : "failure",
        statusCode: operation.outcome === "blocked" ? 503 : 200,
        summary: `Secret rotation transaction reached terminal outcome ${operation.outcome}.`,
        reason: safeAuditText(typeof input.reason === "string" ? input.reason : null),
        metadata: {
          operationId: operation.operationId,
          phase: operation.phase,
          impactedServiceCount: operation.plan.services.length,
          completedOperationCount: operation.completedOperations.length,
        },
      });
      writeJson(response, operation.outcome === "blocked" ? 503 : 200, { operation });
    } catch (error) {
      await appendAuditEvent({
        workspaceRoot: config.workspaceRoot,
        source: "runtime-api",
        action: "secrets.rotation.execute",
        actor: actorId,
        subject: safeAuditText(input.ref) ?? undefined,
        serviceId: "@secretsbroker",
        method: "POST",
        routeTemplate: "/api/secrets/rotation/execute",
        outcome: "failure",
        statusCode: getApiErrorStatusCode(error),
        summary: "Secret rotation transaction failed closed.",
        reason: getAuditFailureReason(error),
        metadata: {
          operationId: safeAuditText(input.operationId),
        },
      });
      throw error;
    }
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/variables") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const payload = runtimeModel.discovered.map((service) =>
      buildServiceVariables(
        service,
        sharedGlobalEnv,
        Object.keys(getLifecycleState(service.manifest.id).runtime.ports).length > 0
          ? getLifecycleState(service.manifest.id).runtime.ports
          : service.manifest.ports ?? {},
      ),
    );
    writeJson(response, 200, { services: payload });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/globalenv") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    writeJson(response, 200, createGlobalEnvResponse(collectRuntimeGlobalEnv(runtimeModel.registry.list())));
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/network") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const sharedGlobalEnv = collectRuntimeGlobalEnv(runtimeModel.registry.list());
    const payload = runtimeModel.discovered.map((service) =>
      buildServiceNetwork(
        service,
        sharedGlobalEnv,
        Object.keys(getLifecycleState(service.manifest.id).runtime.ports).length > 0
          ? getLifecycleState(service.manifest.id).runtime.ports
          : service.manifest.ports ?? {},
      ),
    );
    writeJson(response, 200, { services: payload });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/metrics") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const payload = await Promise.all(
      runtimeModel.discovered.map((service) => buildServiceMetrics(service, getLifecycleState(service.manifest.id))),
    );
    writeJson(response, 200, { services: payload });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/telemetry") {
    writeJson(
      response,
      200,
      createRuntimeTelemetryPreviewResponse(
        await buildRuntimeTelemetrySnapshot(
          config,
          apiRequestTelemetry,
          getApiRequestTelemetryDroppedCount,
          getTelemetryContinuousExportState(),
        ),
      ),
    );
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/telemetry/export-test") {
    const telemetry = await buildRuntimeTelemetrySnapshot(
      config,
      apiRequestTelemetry,
      getApiRequestTelemetryDroppedCount,
      getTelemetryContinuousExportState(),
    );
    writeJson(response, 200, { exportTest: await sendRuntimeTelemetryMockExport(telemetry) });
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/telemetry/export") {
    const telemetry = await buildRuntimeTelemetrySnapshot(
      config,
      apiRequestTelemetry,
      getApiRequestTelemetryDroppedCount,
      getTelemetryContinuousExportState(),
    );
    writeJson(response, 200, { export: await sendRuntimeTelemetryExport(telemetry) });
    return;
  }

  if (request.method === "GET" && url.pathname === "/api/log-shipping") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const services = runtimeModel.discovered.map((service) => ({
      service,
      lifecycle: getLifecycleState(service.manifest.id),
    }));
    writeJson(response, 200, createRuntimeLogShippingPreviewResponse(await buildRuntimeLogShippingPreview(services)));
    return;
  }

  if (request.method === "POST" && url.pathname === "/api/log-shipping/export-test") {
    const runtimeModel = await loadRuntimeModel(config.servicesRoot);
    const services = runtimeModel.discovered.map((service) => ({
      service,
      lifecycle: getLifecycleState(service.manifest.id),
    }));
    const logShipping = await buildRuntimeLogShippingPreview(services);
    writeJson(response, 200, { exportTest: await sendRuntimeLogShippingMockExport(logShipping) });
    return;
  }

  notFound(response);
}

function operatorV2ErrorStatus(error: unknown): number {
  return operatorV2MappedError(error).status;
}

/**
 * Maps a Core error onto the operator v2 error contract. Typed guarded-action and durable-operation
 * errors (idempotency, confirmation, capacity, state) keep a typed 4xx/503 refusal instead of
 * falling through to 500 internal_error (#2048).
 */
function operatorV2MappedError(error: unknown): { status: number; code: string; retryability: string } {
  const guardedError = error instanceof McpGuardedActionError || error instanceof McpOperationError
    ? durableLifecycleOperationError(error) ?? error : error;
  const body = toApiErrorBody(guardedError);
  const code = body.error;
  switch (code) {
  case "service_not_found": return { status: 404, code: "not_found", retryability: "never" };
  case "source_unavailable": return { status: 503, code: "source_unavailable", retryability: "read_retry" };
  case "source_corrupt": return { status: 503, code: "source_corrupt", retryability: "read_retry" };
  case "limit_exceeded": return { status: 400, code: "limit_exceeded", retryability: "never" };
  case "snapshot_expired": return { status: 410, code: "snapshot_expired", retryability: "read_retry" };
  case "revision_conflict": return { status: 409, code: "revision_conflict", retryability: "new_preview" };
  case "confirmation_required": return { status: 409, code: "confirmation_required", retryability: "new_preview" };
  case "confirmation_expired": return { status: 409, code: "confirmation_expired", retryability: "new_preview" };
  case "binding_stale": return { status: 409, code: "binding_stale", retryability: "new_preview" };
  case "mcp_host_not_allowed":
  case "mcp_origin_not_allowed":
  case "permission_denied":
  case "forbidden":
  case "insufficient_profile":
  case "insufficient_scope":
  case "mcp_insufficient_scope":
  case "mcp_read_only_mode": return { status: 403, code: "permission_denied", retryability: "never" };
  case "mcp_unauthorized":
  case "remote_auth_required":
  case "trusted_ingress_identity_missing":
  case "trusted_ingress_identity_mismatch":
  case "force_sso_required":
  case "authorization_required":
  case "authentication_required": return { status: 401, code: "authentication_required", retryability: "never" };
  case "invalid_request":
  case "invalid_body":
  case "invalid_json":
  case "invalid_idempotency_key":
  case "invalid_operation_id":
  case "invalid_cursor": return { status: 400, code: "invalid_request", retryability: "never" };
  case "idempotency_conflict": return { status: 409, code: "idempotency_conflict", retryability: "never" };
  case "idempotency_in_progress": return { status: 409, code: "idempotency_in_progress", retryability: "read_retry" };
  case "operation_not_found": return { status: 404, code: "not_found", retryability: "never" };
  case "mcp_rate_limited":
  case "operation_capacity":
  case "confirmation_capacity": return { status: 429, code: "limit_exceeded", retryability: "read_retry" };
  case "unsupported_capability": return { status: 422, code: "unsupported_capability", retryability: "never" };
  case "dependency_blocked": return { status: 422, code: "dependency_blocked", retryability: "new_preview" };
  default: break;
  }
  if (code.endsWith("_unavailable") || code.endsWith("_state_invalid")) {
    return { status: 503, code: "source_unavailable", retryability: "read_retry" };
  }
  if (code.startsWith("confirmation_")) {
    // Confirmation mismatch, reuse and not-found refusals all require a fresh preview.
    return { status: 409, code: "confirmation_required", retryability: "new_preview" };
  }
  if (body.statusCode >= 400 && body.statusCode < 500) {
    return { status: body.statusCode, code: "invalid_request", retryability: "never" };
  }
  return { status: 500, code: "internal_error", retryability: "never" };
}

function operatorV2ErrorBody(error: unknown): { contractVersion: string; requestId: string; generatedAt: string; error: { code: string; messageKey: string; retryability: string; fieldErrors: unknown[] } } {
  const mapped = operatorV2MappedError(error);
  return {
    contractVersion: "service-lasso-operator.v2",
    requestId: randomUUID(),
    generatedAt: new Date().toISOString(),
    error: {
      code: mapped.code,
      messageKey: `operator.error.${mapped.code}`,
      retryability: mapped.retryability,
      fieldErrors: [],
    },
  };
}

async function routeRequest(
  request: IncomingMessage,
  response: ServerResponse,
  config: ApiRouteConfig,
  workflowRunFacadeState: WorkflowRunFacadeState,
  apiRequestTelemetry: ApiRequestTelemetryPreview[],
  getApiRequestTelemetryDroppedCount: () => number,
  getTelemetryContinuousExportState: () => TelemetryContinuousExportRuntimeState | null,
): Promise<void> {
  const route = async () => await routeRequestWithoutMutationCoordination(
    request,
    response,
    config,
    workflowRunFacadeState,
    apiRequestTelemetry,
    getApiRequestTelemetryDroppedCount,
    getTelemetryContinuousExportState,
  );
  if (!isMutatingHttpMethod(request.method ?? "GET") || isRuntimeMutationCoordinationExempt(request)) {
    await route();
    return;
  }
  await withRuntimeMutationCoordination(config.workspaceRoot, route);
}

type ReconciliationContextInitialization =
  | { ok: true; authorityId: string }
  | { ok: false; error: unknown };

const apiServerInitialization = new WeakMap<Server, Promise<ReconciliationContextInitialization>>();

/**
 * Test-only direct servers do not use startApiServer's awaited startup path.
 * Expose their owned initialization promise so their teardown can quiesce it.
 */
export async function waitForApiServerInitialization(server: Server): Promise<void> {
  const initialization = apiServerInitialization.get(server);
  if (!initialization) throw new Error("Server does not have an owned API initialization.");
  const initialized = await initialization;
  if (!initialized.ok) throw initialized.error;
}

export function createApiServer(options: ApiServerOptions = {}): Server {
  return createApiServerOnCandidate(options);
}

function stackServiceIntent(
  service: DiscoveredService,
  lifecycle: ReturnType<typeof getLifecycleState>,
  config: ApiRouteConfig,
  setupBlocked: boolean | undefined,
): "expected" | "gated" | "optional" | "disabled" | "unsupported" | "prepared" | "unprepared" | undefined {
  if (!serviceArtifactSupportsHostPlatform(service)) return "unsupported";
  if (isProviderRole(service.manifest)) {
    return lifecycle.installed && lifecycle.configured ? "prepared" : "unprepared";
  }
  if (service.manifest.enabled === false) return "disabled";
  const selected = config.baselineServiceIds?.has(service.manifest.id) ?? config.features.autostart;
  if (!selected) return "optional";
  if (config.baselineServiceIds !== null && !isSetupBootstrapService(service.manifest.id)) {
    if (setupBlocked === undefined) return undefined;
    if (setupBlocked) return "gated";
  }
  return shouldStartService(service, lifecycle) ? "expected" : "optional";
}

function createApiServerOnCandidate(options: ApiServerOptions, existingServer?: Server, healthCheckSamples = new HttpCheckSampleRecorder()): Server {
  if (options.mcpPolicyTestHooks && process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error("MCP policy test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
  }
  if (options.secretRotationTestHooks && process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error("Secret rotation test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
  }
  const resolvedConfig = resolveRuntimeConfig(options);
  const reconciliationContextIdentity = initializeReconciliationContextIdentity(resolvedConfig.workspaceRoot).then(
    (authorityId): ReconciliationContextInitialization => ({ ok: true, authorityId }),
    (error: unknown): ReconciliationContextInitialization => ({ ok: false, error }),
  );
  const operatorProjectionInstanceId = randomUUID();
  const operatorTerminalRuntime = Promise.all([
    realpath(resolvedConfig.servicesRoot),
    reconciliationContextIdentity.then(result => {
      if (!result.ok) throw new Error("Terminal workspace identity is unavailable.");
      return realpath(resolvedConfig.workspaceRoot);
    }),
  ]).then(([canonicalServicesRoot, workspaceRoot]) => ({
    canonicalServicesRoot,
    leases: new OperatorTerminalLeases(undefined, Date.now, {
      workspaceRoot, canonicalServicesRoot, generation: options.runtimeGenerationId ?? operatorProjectionInstanceId,
    }),
  }), () => null);
  const routeConfig: ApiRouteConfig = {
    ...resolvedConfig,
    healthCheckSamples,
    operatorHealthObserver: new OperatorV2HealthObserver(),
    runtimeStartedMonotonic: performance.now(),
    operatorProjectionInstanceId,
    operatorTerminalRuntime,
    baselineServiceIds: options.baselineBootstrap
      ? new Set(options.baselineBootstrap.serviceIds ?? DEFAULT_BASELINE_SERVICE_IDS)
      : null,
    bindHost: options.host ?? process.env.SERVICE_LASSO_HOST ?? "127.0.0.1",
    features: {
      autostart: options.autostart === true,
      monitor: options.monitor === true,
      updateScheduler: options.updateScheduler === true,
    },
    serviceCatalogUrl: options.serviceCatalogUrl,
    serviceCatalogGithubApiBaseUrl: options.serviceCatalogGithubApiBaseUrl,
    operatorReleaseRegistrationSource: parseReleaseRegistrationLoopbackOrigin(options.operatorReleaseRegistrationLoopbackOriginForTests),
    endpointAllocationPlan: options.endpointAllocationPlan,
    runtimeGenerationId: options.runtimeGenerationId ?? null,
    mcpHttpIdentity: options.mcpHttpIdentity,
    mcpRateLimiter: createMcpRateLimiter(options.mcpPolicyTestHooks?.now),
    mcpPolicyTestHooks: options.mcpPolicyTestHooks,
    secretRotationTestHooks: options.secretRotationTestHooks,
    runtimeShutdownSlot: options.runtimeShutdownSlot,
    stagedServiceTransfer: options.stagedServiceTransfer,
    stagedServiceTransferCatalogPath: options.stagedServiceTransferCatalogPath,
    reconciliationContextIdentity,
  };
  const workflowRunFacadeState = cloneWorkflowRunFacadeState(options.workflowRunFacadeState ?? exampleWorkflowRunFacadeState);
  const apiRequestTelemetryState = options.apiRequestTelemetryState ?? { requests: [], droppedCount: 0 };
  const apiRequestTelemetry = apiRequestTelemetryState.requests;
  const getTelemetryContinuousExportState = () => options.telemetryExportScheduler?.getStatus() ?? null;
  const ownershipChallenge: RuntimeApiOwnershipChallenge = {
    active: true,
    key: randomBytes(32),
  };

  const server: RuntimeApiServer = (existingServer ?? createServer()) as RuntimeApiServer;
  server.once("close", () => { void operatorTerminalRuntime.then(terminal => terminal?.leases.dispose()); });
  server.on("request", (request, response) => {
    if (request.method === "GET" && request.url === RUNTIME_API_OWNERSHIP_PROBE_PATH) {
      const challenge = firstHeader(request.headers[RUNTIME_API_OWNERSHIP_CHALLENGE_HEADER]);
      if (!ownershipChallenge.active || !challenge) {
        notFound(response);
        return;
      }
      response.statusCode = 204;
      response.setHeader("cache-control", "no-store");
      response.setHeader(
        RUNTIME_API_OWNERSHIP_PROOF_HEADER,
        createHmac("sha256", ownershipChallenge.key).update(challenge, "utf8").digest("hex"),
      );
      response.end();
      return;
    }
    const startedAt = performance.now();
    const method = request.method ?? "GET";
    const route = classifyTelemetryRoute(new URL(request.url ?? "/", "http://localhost").pathname);
    const telemetryIdentity = createApiRequestTelemetryIdentity();
    response.setHeader(TELEMETRY_CORRELATION_ID_HEADER, telemetryIdentity.correlationId);
    response.setHeader(TELEMETRY_TRACE_ID_HEADER, telemetryIdentity.traceId);
    response.setHeader(TELEMETRY_TRACEPARENT_HEADER, telemetryIdentity.traceparent);

    response.once("finish", () => {
      apiRequestTelemetry.push(buildApiRequestTelemetryPreview({
        method,
        routeGroup: route.routeGroup,
        routeTemplate: route.routeTemplate,
        mutating: route.mutating || isMutatingHttpMethod(method),
        statusCode: response.statusCode,
        durationMs: performance.now() - startedAt,
        identity: telemetryIdentity,
      }));
      if (apiRequestTelemetry.length > API_TELEMETRY_BUFFER_LIMIT) {
        const overflowCount = apiRequestTelemetry.length - API_TELEMETRY_BUFFER_LIMIT;
        apiRequestTelemetry.splice(0, overflowCount);
        apiRequestTelemetryState.droppedCount += overflowCount;
      }
    });

    void routeRequest(
      request,
      response,
      routeConfig,
      workflowRunFacadeState,
      apiRequestTelemetry,
      () => apiRequestTelemetryState.droppedCount,
      getTelemetryContinuousExportState,
    ).catch((error: unknown) => {
      const pathname = new URL(request.url ?? "/", "http://127.0.0.1").pathname;
      // The durable reconciliation-context route predates the operator v2 envelope and keeps its own
      // service-lasso-durable-reconciliation-context.v1 error contract (503 reconciliation_context_unavailable).
      if ((pathname === "/api/operator/v2" || pathname.startsWith("/api/operator/v2/"))
        && pathname !== "/api/operator/v2/reconciliation-context") {
        if (!response.writableEnded) {
          if (error instanceof McpHttpPolicyError) {
            if (error.wwwAuthenticate) response.setHeader("www-authenticate", error.wwwAuthenticate);
            if (error.retryAfterSeconds) response.setHeader("retry-after", String(error.retryAfterSeconds));
          }
          writeJson(response, operatorV2ErrorStatus(error), operatorV2ErrorBody(error));
        }
        return;
      }
      const body = toApiErrorBody(error);
      writeJson(response, body.statusCode, body);
    });
  });
  Object.defineProperty(server, runtimeApiOwnershipChallengeSymbol, {
    value: ownershipChallenge,
  });
  apiServerInitialization.set(server, reconciliationContextIdentity);
  return server;
}

async function closeApiServer(server: Server): Promise<void> {
  const closed = once(server, "close");
  server.close();
  server.closeIdleConnections?.();
  server.closeAllConnections?.();
  await closed;
}

function runtimeApiPortPolicy(options: ApiServerOptions, requestedPort: number): RuntimeEndpointAllocationPolicy {
  const configured = options.portPolicy ?? process.env.SERVICE_LASSO_API_PORT_POLICY;
  if (configured === "automatic" || configured === "preferred" || configured === "fixed") return configured;
  if (configured !== undefined) {
    throw new Error(`Invalid SERVICE_LASSO_API_PORT_POLICY: ${configured}.`);
  }
  return requestedPort === 0 ? "automatic" : "preferred";
}

/**
 * Binds the runtime API and fails closed if listen never becomes ready.
 * Occupied preferred ports must surface EADDRINUSE so allocation can retry.
 */
function listenRuntimeApi(server: Server, port: number, host: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const onError = (error: Error): void => {
      server.off("listening", onListening);
      reject(error);
    };
    const onListening = (): void => {
      server.off("error", onError);
      resolve();
    };
    server.once("error", onError);
    server.once("listening", onListening);
    server.listen(port, host);
  });
}

function runtimeBindRetryLimit(): number {
  const configured = process.env.SERVICE_LASSO_BIND_RETRY_LIMIT;
  if (configured === undefined) return 2;
  const parsed = Number(configured);
  if (!Number.isInteger(parsed) || parsed < 0 || parsed > 10) {
    throw new Error(`Invalid SERVICE_LASSO_BIND_RETRY_LIMIT: ${configured}.`);
  }
  return parsed;
}

function isAddressInUse(error: unknown): boolean {
  return Boolean(error && typeof error === "object" && "code" in error && error.code === "EADDRINUSE");
}

class RuntimeApiSelectorOwnershipError extends Error {
  readonly code = "EADDRINUSE";

  constructor() {
    super("Runtime API advertised selector did not resolve to the candidate listener.");
    this.name = "RuntimeApiSelectorOwnershipError";
  }
}

async function proveRuntimeApiSelectorOwnership(server: Server, selectorUrl: string): Promise<void> {
  const ownershipChallenge = (server as RuntimeApiServer)[runtimeApiOwnershipChallengeSymbol];
  if (!ownershipChallenge?.active) {
    throw new RuntimeApiSelectorOwnershipError();
  }
  const challenge = randomUUID();
  const expectedProof = createHmac("sha256", ownershipChallenge.key).update(challenge, "utf8").digest("hex");
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), RUNTIME_API_OWNERSHIP_PROBE_TIMEOUT_MS);
  try {
    const response = await fetch(`${selectorUrl.replace(/\/$/u, "")}${RUNTIME_API_OWNERSHIP_PROBE_PATH}`, {
      headers: { [RUNTIME_API_OWNERSHIP_CHALLENGE_HEADER]: challenge },
      redirect: "error",
      signal: controller.signal,
    });
    const providedProof = response.headers.get(RUNTIME_API_OWNERSHIP_PROOF_HEADER) ?? "";
    const expectedBuffer = Buffer.from(expectedProof, "utf8");
    const providedBuffer = Buffer.from(providedProof, "utf8");
    if (response.status !== 204 || expectedBuffer.length !== providedBuffer.length || !timingSafeEqual(expectedBuffer, providedBuffer)) {
      throw new RuntimeApiSelectorOwnershipError();
    }
  } catch (error) {
    if (error instanceof RuntimeApiSelectorOwnershipError) throw error;
    throw new RuntimeApiSelectorOwnershipError();
  } finally {
    clearTimeout(timeout);
    ownershipChallenge.active = false;
    ownershipChallenge.key.fill(0);
  }
}

const BASELINE_BOOTSTRAP_INTENT_ACTION = "baseline_bootstrap_intended";
const BASELINE_SERVICE_INTENT_PREFIX = "baseline_service_requested:";
const COMMITTED_SERVICE_ADOPTION_INTENT_PREFIX = "committed_service_adoption_intended:";
const COMMITTED_SERVICE_ADOPTION_COMPLETE_PREFIX = "committed_service_adoption_completed:";

function requestedBaselineServiceIds(options: ApiServerOptions): string[] | null {
  if (!options.baselineBootstrap) return null;
  return [...new Set(options.baselineBootstrap.serviceIds ?? DEFAULT_BASELINE_SERVICE_IDS)];
}

function journalBaselineServiceIds(journal: StartupTransactionJournal): string[] | null {
  if (!journal.completedActions.includes(BASELINE_BOOTSTRAP_INTENT_ACTION)) return null;
  return journal.completedActions
    .filter((action) => action.startsWith(BASELINE_SERVICE_INTENT_PREFIX))
    .map((action) => action.slice(BASELINE_SERVICE_INTENT_PREFIX.length));
}

function baselineIntentMatches(journal: StartupTransactionJournal, requestedServiceIds: readonly string[] | null): boolean {
  return JSON.stringify(journalBaselineServiceIds(journal)) === JSON.stringify(requestedServiceIds);
}

export async function startApiServer(options: ApiServerOptions = {}): Promise<RunningApiServer> {
  // Reject a requested stdio adapter before the runtime owns an endpoint or
  // starts any scheduler. The adapter itself is attached only after the active
  // runtime reaches owned readiness below.
  if (options.mcpStdio) resolveMcpStdioAuthorization(options.mcpStdio);
  return await withFixtureStartupPathForTests(options.fixtureStartupPathForTests, () => startApiServerInternal(options));
}

function journalCommittedServiceAdoptionIds(journal: StartupTransactionJournal): string[] {
  return journal.completedActions
    .filter((action) => action.startsWith(COMMITTED_SERVICE_ADOPTION_INTENT_PREFIX))
    .map((action) => action.slice(COMMITTED_SERVICE_ADOPTION_INTENT_PREFIX.length));
}

async function verifiedCommittedServiceAdoptionIds(
  journal: StartupTransactionJournal,
  discovered: DiscoveredService[],
  workspaceRoot: string,
): Promise<Set<string>> {
  const discoveredIds = new Set(discovered.map((service) => service.manifest.id));
  const verified = new Set<string>();
  for (const serviceId of journal.startedServiceIds) {
    if (!discoveredIds.has(serviceId) || !journal.completedActions.includes(`service_started:${serviceId}`)) continue;
    const owner = await findProcessOwnership(workspaceRoot, "service", serviceId);
    const state = getLifecycleState(serviceId);
    if (
      owner?.pid &&
      owner.generationId === journal.generationId &&
      owner.allocation.revision === journal.allocationRevision &&
      state.running &&
      state.runtime.pid === owner.pid &&
      state.runtime.generationId === journal.generationId &&
      state.runtime.allocationRevision === journal.allocationRevision &&
      await classifyRegisteredProcess(owner) === "owned"
    ) {
      verified.add(serviceId);
    }
  }
  return verified;
}

async function startApiServerInternal(
  options: ApiServerOptions,
  inheritedCommittedServiceAdoptionIds: ReadonlySet<string> = new Set(),
): Promise<RunningApiServer> {
  if (options.autostart && options.baselineBootstrap) {
    throw new Error("Runtime startup cannot combine manifest autostart and CLI baseline bootstrap modes.");
  }
  const baselineServiceIds = requestedBaselineServiceIds(options);
  const config = await ensureRuntimeConfig(resolveRuntimeConfig(options));
  await initializeReconciliationContextIdentity(config.workspaceRoot);
  const recoveryModel = await loadRuntimeModel(config.servicesRoot);
  const recovery = await inspectStartupRecovery(config, recoveryModel.discovered);
  let recoveryClassification = recovery.classification;
  if (recoveryClassification === "resume" && recovery.journal) {
    const interruptedBaselineServiceIds = journalBaselineServiceIds(recovery.journal);
    if (
      interruptedBaselineServiceIds !== null ||
      baselineServiceIds !== null ||
      !baselineIntentMatches(recovery.journal, baselineServiceIds)
    ) {
      recoveryClassification = "rollback";
    }
  }
  let recoveryAllocationPlan: RuntimeEndpointAllocationPlan | null = null;
  let recoveryAdoptServiceIds: ReadonlySet<string> | undefined;
  const committedServiceAdoptionIds = new Set(inheritedCommittedServiceAdoptionIds);
  if (recovery.journal) {
    for (const serviceId of journalCommittedServiceAdoptionIds(recovery.journal)) {
      committedServiceAdoptionIds.add(serviceId);
    }
  }
  let generationId = createRuntimeGenerationId();
  let journal: StartupTransactionJournal;
  let recoveredGeneration: Awaited<ReturnType<typeof recoverRuntimeGeneration>> | null = null;

  if (recoveryClassification === "blocked") {
    throw new StartupTransactionRecoveryRequiredError(recovery.journal!);
  }
  if (recoveryClassification === "commit_cleanup") {
    const committed = {
      journal: await activateStartupTransactionRecovery(recovery.journal!, "resume"),
    };
    let verifiedServiceIds = new Set<string>();
    try {
      await rehydrateDiscoveredServices(recoveryModel.discovered, {
        workspaceRoot: config.workspaceRoot,
        runtimeGenerationId: recovery.journal!.generationId,
        runtimeInstanceId: recovery.journal!.instanceId,
        allocationRevision: recovery.journal!.allocationRevision,
        adoptServiceIds: new Set(recovery.journal!.startedServiceIds),
      });
      verifiedServiceIds = await verifiedCommittedServiceAdoptionIds(
        recovery.journal!,
        recoveryModel.discovered,
        config.workspaceRoot,
      );
      committed.journal = await completeCommittedStartupMaterializationCleanup(committed.journal);
      committed.journal = await settleStartupTransaction(committed.journal, "committed", {
        completedActions: ["recovery_commit_cleanup_completed"],
        removeCompensations: [...committed.journal.pendingCompensations],
      });
    } catch {
      committed.journal = await settleStartupTransaction(committed.journal, "blocked", {
        failureCode: "materialization_commit_cleanup_failed",
      }).catch(() => committed.journal);
      throw new StartupTransactionRecoveryRequiredError(committed.journal);
    }
    return await startApiServerInternal(options, verifiedServiceIds);
  }
  if (recoveryClassification === "resume") {
    generationId = recovery.journal!.generationId;
    journal = recovery.journal!;
    recoveryAllocationPlan = recovery.allocationPlan;
    recoveryAdoptServiceIds = new Set(
      recovery.services.filter((service) => service.ownership === "owned").map((service) => service.serviceId),
    );
  } else if (recoveryClassification === "rollback") {
    const interrupted = { journal: await activateStartupTransactionRecovery(recovery.journal!, "rollback") };
    await rollbackInterruptedStartup(config, recoveryModel, recovery, interrupted);
    journal = await beginStartupTransaction({
      generationId,
      instanceId: resolveRuntimeInstanceId(config),
      servicesRoot: config.servicesRoot,
      workspaceRoot: config.workspaceRoot,
      recoveredFromTransactionId: interrupted.journal.transactionId,
    });
  } else {
    journal = await beginStartupTransaction({
      generationId,
      instanceId: resolveRuntimeInstanceId(config),
      servicesRoot: config.servicesRoot,
      workspaceRoot: config.workspaceRoot,
    });
  }
  const transaction = { journal };
  let generation: Awaited<ReturnType<typeof beginRuntimeGeneration>> | null = null;
  try {
    if (committedServiceAdoptionIds.size > 0) {
      transaction.journal = await advanceStartupTransaction(transaction.journal, transaction.journal.phase, {
        completedActions: [...committedServiceAdoptionIds]
          .sort()
          .map((serviceId) => `${COMMITTED_SERVICE_ADOPTION_INTENT_PREFIX}${serviceId}`),
      });
    }
    if (recoveryClassification !== "resume" && baselineServiceIds) {
      transaction.journal = await advanceStartupTransaction(transaction.journal, transaction.journal.phase, {
        completedActions: [
          BASELINE_BOOTSTRAP_INTENT_ACTION,
          ...baselineServiceIds.map((serviceId) => `${BASELINE_SERVICE_INTENT_PREFIX}${serviceId}`),
        ],
      });
    }
    if (recoveryClassification === "resume") {
      transaction.journal = await activateStartupTransactionRecovery(transaction.journal, "resume");
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        transaction.journal.phase,
        {
          completedActions: ["recovery_preparation_started"],
          addCompensations: ["mark_generation_failed"],
        },
      );
      if (options.startupTransactionTestHooks?.beforeRecoveryGeneration) {
        if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
          throw new Error("Startup transaction test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
        }
        await options.startupTransactionTestHooks.beforeRecoveryGeneration({ journal: transaction.journal });
      }
      recoveredGeneration = await recoverRuntimeGeneration(config, generationId);
    }
    if (!recoveredGeneration) {
      await runStartupTransactionPhaseHook(options, transaction.journal);
      generation = await beginRuntimeGeneration(config, { generationId });
      observeFixtureStartupPath("generation", "new");
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        "preflight_reconciliation",
        {
          completedActions: ["generation_started"],
          addCompensations: ["mark_generation_failed"],
        },
      );
    } else {
      generation = recoveredGeneration;
      observeFixtureStartupPath("generation", "resumed");
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        transaction.journal.phase,
        {
          completedActions: ["generation_recovered"],
        },
      );
    }
    return await startApiServerGeneration(options, config, generation, transaction, {
      allocationPlan: recoveryAllocationPlan,
      adoptServiceIds: recoveryAdoptServiceIds,
      committedServiceAdoptionIds,
    });
  } catch (error) {
    if (generation && transaction.journal.pendingCompensations.includes("mark_generation_failed")) {
      try {
        await publishRuntimeGeneration(config, generation.generationId, { phase: "failed" });
        transaction.journal = await advanceStartupTransaction(
          transaction.journal,
          transaction.journal.phase,
          {
            completedActions: ["generation_failed"],
            removeCompensations: ["mark_generation_failed"],
          },
        );
      } catch {
        // Preserve the compensation in the blocked journal for operator recovery.
      }
    }
    const status = committedServiceAdoptionIds.size > 0 || transaction.journal.pendingCompensations.length > 0
      ? "blocked"
      : "rolled_back";
    transaction.journal = await settleStartupTransaction(transaction.journal, status, {
      failureCode: startupFailureCode(error),
    }).catch(() => transaction.journal);
    throw error;
  }
}

interface StartupTransactionContext {
  journal: StartupTransactionJournal;
}

function nextStartupPhase(
  current: StartupTransactionPhase,
  requested: StartupTransactionPhase,
): StartupTransactionPhase {
  return STARTUP_TRANSACTION_PHASES.indexOf(requested) > STARTUP_TRANSACTION_PHASES.indexOf(current)
    ? requested
    : current;
}

function startupFailureCode(error: unknown): string {
  const candidate = error && typeof error === "object" && "code" in error
    ? String(error.code)
    : error instanceof Error
      ? error.name
      : "startup_failure";
  const normalized = candidate.toLowerCase().replace(/[^a-z0-9_-]+/g, "_").slice(0, 100);
  return normalized || "startup_failure";
}

async function runStartupTransactionPhaseHook(
  options: ApiServerOptions,
  journal: StartupTransactionJournal,
): Promise<void> {
  if (!options.startupTransactionTestHooks?.afterPhase) return;
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error("Startup transaction test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
  }
  await options.startupTransactionTestHooks.afterPhase({ phase: journal.phase, journal });
}

async function runStartupBaselineActionHook(
  options: ApiServerOptions,
  serviceId: string,
  action: LifecycleAction,
  journal: StartupTransactionJournal,
): Promise<void> {
  if (!options.startupTransactionTestHooks?.afterBaselineAction) return;
  if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
    throw new Error("Startup transaction test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
  }
  await options.startupTransactionTestHooks.afterBaselineAction({ serviceId, action, journal });
}

async function startApiServerGeneration(
  options: ApiServerOptions,
  config: RuntimeConfig,
  generation: Awaited<ReturnType<typeof beginRuntimeGeneration>>,
  transaction: StartupTransactionContext,
  recovery: {
    allocationPlan?: RuntimeEndpointAllocationPlan | null;
    adoptServiceIds?: ReadonlySet<string>;
    committedServiceAdoptionIds?: ReadonlySet<string>;
  } = {},
): Promise<RunningApiServer> {
  // A restarted runtime must observe auth policy changes persisted while the
  // prior listener was stopped, even when both generations share one process.
  clearLocalAuthMaterialCache();
  const bindHost = options.host ?? process.env.SERVICE_LASSO_HOST ?? "127.0.0.1";
  // The lower-level API server remains opt-in for embedded/test callers.
  // startRuntimeApp is the product entrypoint and applies the persisted default.
  const runtimeAutostart = options.noAutostart ? false : options.autostart === true;
  observeFixtureStartupPath("options", options.noAutostart ? "no_autostart" : runtimeAutostart ? "enabled" : "disabled");
  const publicHost = bindHost === "0.0.0.0" ? "127.0.0.1" : bindHost === "::" ? "::1" : bindHost;
  const bootModel = await loadRuntimeModel(config.servicesRoot);
  observeFixtureStartupDiscovery(serviceId => Boolean(bootModel.registry.getById(serviceId)));
  const runtimeInstanceId = generation.instanceId;
  const runtimeGenerationId = generation.generationId;
  await rehydrateDiscoveredServices(bootModel.discovered, {
    workspaceRoot: config.workspaceRoot,
    runtimeGenerationId,
    runtimeInstanceId,
    allocationRevision: recovery.allocationPlan?.allocationId,
    adoptServiceIds: recovery.adoptServiceIds,
    excludeAdoptServiceIds: recovery.committedServiceAdoptionIds,
  });
  const requestedPort = options.port ?? 18080;
  const apiPortPolicy = runtimeApiPortPolicy(options, requestedPort);
  const bindRetryLimit = runtimeBindRetryLimit();
  const automaticApiRange = requestedPort === 0 && apiPortPolicy === "automatic"
    ? getConfiguredPortRange()
    : null;
  const healthCheckSamples = new HttpCheckSampleRecorder();
  const monitor = options.monitor
    ? createRuntimeServiceMonitor({
        registry: bootModel.registry,
        healthCheckSamples,
        intervalMs: options.monitorIntervalMs,
        lifecycleOptions: () => ({
          workspaceRoot: config.workspaceRoot,
          runtimeGenerationId,
          runtimeInstanceId,
          allocationRevision: allocationPlan?.allocationId,
        }),
      })
    : null;
  const updateScheduler = options.updateScheduler
    ? createRuntimeUpdateScheduler({
        registry: bootModel.registry,
        intervalMs: options.updateSchedulerIntervalMs,
        workspaceRoot: config.workspaceRoot,
      })
    : null;
  const apiRequestTelemetryState: ApiRequestTelemetryState = { requests: [], droppedCount: 0 };
  const telemetryExportScheduler = createRuntimeTelemetryExportScheduler({
    collectTelemetry: (status) =>
      buildRuntimeTelemetrySnapshot(
        config,
        apiRequestTelemetryState.requests,
        () => apiRequestTelemetryState.droppedCount,
        status,
      ),
  });
  const runtimeShutdownSlot: RuntimeShutdownSlot = { invoke: null };
  let allocationPlan!: RuntimeEndpointAllocationPlan;
  let apiEndpoint!: ReturnType<typeof runtimeApiEndpointFromAllocation>;
  let server!: Server;
  // Services proven owned by the interrupted transaction remain transaction
  // resources after adoption. Include them in readiness and compensation so a
  // resumed attempt cannot strand an adopted process if a later phase fails.
  const transactionStartedServiceIds = new Set<string>(recovery.adoptServiceIds ?? []);
  const reboundCommittedServiceIds = new Set<string>();
  let baselineBootstrap: BootstrapBaselineResult | null = null;
  const priorRuntimeApiBaseUrl = process.env.SERVICE_LASSO_RUNTIME_API_BASE_URL;
  let baselineRuntimeApiPublished = false;
  const restorePriorRuntimeApiBaseUrl = () => {
    if (!baselineRuntimeApiPublished) return;
    if (priorRuntimeApiBaseUrl === undefined) delete process.env.SERVICE_LASSO_RUNTIME_API_BASE_URL;
    else process.env.SERVICE_LASSO_RUNTIME_API_BASE_URL = priorRuntimeApiBaseUrl;
    baselineRuntimeApiPublished = false;
  };
  for (let attempt = 1; attempt <= bindRetryLimit + 1; attempt += 1) {
    let attemptAllocationPlan: RuntimeEndpointAllocationPlan | null = null;
    let candidateServer: Server | null = null;
    let kernelBoundPort: number | undefined;
    let ownershipRecorded = false;
    try {
      if (requestedPort === 0 && apiPortPolicy === "automatic" && !recovery.allocationPlan) {
        candidateServer = createServer();
        // An unconstrained automatic API may ask the OS for an ephemeral port.
        // With a configured range, bind an in-range candidate first and retain
        // that listener through reservation, materialisation, and ownership
        // proof so the allocation cannot escape the configured contract.
        const candidatePort = automaticApiRange
          ? automaticApiRange.start + attempt - 1
          : 0;
        if (automaticApiRange && candidatePort > automaticApiRange.end) {
          throw new Error(`No automatic runtime API candidate remains in configured range ${automaticApiRange.start}-${automaticApiRange.end}.`);
        }
        await listenRuntimeApi(candidateServer, candidatePort, bindHost);
        const candidateAddress = candidateServer.address();
        if (!candidateAddress || typeof candidateAddress === "string" || candidateAddress.port <= 0) {
          throw new Error("Automatic runtime API candidate failed to expose a TCP port.");
        }
        kernelBoundPort = candidateAddress.port;
      }
      attemptAllocationPlan = attempt === 1 && recovery.allocationPlan
        ? await claimRuntimeEndpointAllocation(recovery.allocationPlan)
        : await planAndReserveRuntimeEndpoints({
          laneId: runtimeInstanceId,
          servicesRoot: config.servicesRoot,
          workspaceRoot: config.workspaceRoot,
          api: {
            host: bindHost,
            advertiseHost: publicHost,
            port: requestedPort,
            policy: apiPortPolicy,
            kernelBoundPort,
          },
          services: bootModel.discovered,
          generationId: runtimeGenerationId,
          attempt,
        });
      allocationPlan = attemptAllocationPlan;
      apiEndpoint = runtimeApiEndpointFromAllocation(allocationPlan);
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        nextStartupPhase(transaction.journal.phase, "allocation_reserved"),
        {
          allocationRevision: allocationPlan.allocationId,
          completedActions: [`allocation_reserved:${allocationPlan.allocationId}`],
          addCompensations: [`release_allocation:${allocationPlan.allocationId}`],
        },
      );
      await runStartupTransactionPhaseHook(options, transaction.journal);
      await materializeRuntimeEndpointAllocation(bootModel, config.workspaceRoot, allocationPlan, transaction);
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        nextStartupPhase(transaction.journal.phase, "configuration_materialized"),
        { completedActions: [`configuration_materialized:${allocationPlan.allocationId}`] },
      );
      await runStartupTransactionPhaseHook(options, transaction.journal);
      candidateServer = createApiServerOnCandidate({
        ...config,
        host: bindHost,
        autostart: runtimeAutostart,
        baselineBootstrap: options.baselineBootstrap,
        monitor: options.monitor,
        updateScheduler: options.updateScheduler,
        serviceCatalogUrl: options.serviceCatalogUrl,
        serviceCatalogGithubApiBaseUrl: options.serviceCatalogGithubApiBaseUrl,
        operatorReleaseRegistrationLoopbackOriginForTests: options.operatorReleaseRegistrationLoopbackOriginForTests,
        telemetryExportScheduler,
        apiRequestTelemetryState,
        workflowRunFacadeState: options.workflowRunFacadeState,
        endpointAllocationPlan: allocationPlan,
        runtimeGenerationId,
        mcpHttpIdentity: options.mcpHttpIdentity,
        mcpPolicyTestHooks: options.mcpPolicyTestHooks,
        secretRotationTestHooks: options.secretRotationTestHooks,
        stagedServiceTransfer: options.stagedServiceTransfer,
        stagedServiceTransferCatalogPath: options.stagedServiceTransferCatalogPath,
        runtimeShutdownSlot,
      }, candidateServer ?? undefined, healthCheckSamples);
      await waitForApiServerInitialization(candidateServer);
      await recordProcessOwnership(config.workspaceRoot, {
        ownerType: "runtime",
        ownerId: runtimeInstanceId,
        generationId: runtimeGenerationId,
        runtimeInstanceId,
        pid: process.pid,
        ownerRoot: config.servicesRoot,
        allocationRevision: allocationPlan.allocationId,
        ports: { api: apiEndpoint.port },
        endpoints: [{ name: "api", url: apiEndpoint.selectors.url }],
        lifecycleState: "launching",
        source: "runtime",
      });
      ownershipRecorded = true;
      if (options.endpointAllocationTestHooks?.beforeApiBind) {
        if (process.env.SERVICE_LASSO_ENABLE_TEST_HOOKS !== "1") {
          throw new Error("Endpoint allocation test hooks require SERVICE_LASSO_ENABLE_TEST_HOOKS=1.");
        }
        await options.endpointAllocationTestHooks.beforeApiBind({ attempt, allocationPlan, endpoint: apiEndpoint });
      }
      if (!candidateServer.listening) {
        await listenRuntimeApi(candidateServer, apiEndpoint.port, bindHost);
      }
      await proveRuntimeApiSelectorOwnership(candidateServer, apiEndpoint.selectors.url);
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        nextStartupPhase(transaction.journal.phase, "process_spawned"),
        {
          completedActions: ["runtime_api_bound"],
          addCompensations: ["close_runtime_api"],
        },
      );
      await runStartupTransactionPhaseHook(options, transaction.journal);
      transaction.journal = await advanceStartupTransaction(
        transaction.journal,
        nextStartupPhase(transaction.journal.phase, "ownership_persisted"),
        {
          completedActions: ["runtime_ownership_persisted"],
          addCompensations: ["clear_runtime_ownership"],
        },
      );
      await runStartupTransactionPhaseHook(options, transaction.journal);
      server = candidateServer;
      break;
    } catch (error) {
      if (candidateServer?.listening) {
        await closeApiServer(candidateServer);
        transaction.journal = await advanceStartupTransaction(
          transaction.journal,
          transaction.journal.phase,
          { completedActions: ["runtime_api_closed"], removeCompensations: ["close_runtime_api"] },
        );
      }
      if (ownershipRecorded) {
        await transitionProcessOwnership(
          config.workspaceRoot,
          "runtime",
          runtimeInstanceId,
          "stopped",
          "not_running",
          process.pid,
        );
        transaction.journal = await advanceStartupTransaction(
          transaction.journal,
          transaction.journal.phase,
          { completedActions: ["runtime_ownership_cleared"], removeCompensations: ["clear_runtime_ownership"] },
        );
      }
      if (attemptAllocationPlan) {
        await releaseRuntimeEndpointAllocation(attemptAllocationPlan);
        transaction.journal = await advanceStartupTransaction(
          transaction.journal,
          transaction.journal.phase,
          {
            completedActions: [`allocation_released:${attemptAllocationPlan.allocationId}`],
            removeCompensations: [`release_allocation:${attemptAllocationPlan.allocationId}`],
          },
        );
      }
      const materializationFailures = await compensateStartupMaterializations(transaction, bootModel.discovered);
      if (materializationFailures.length > 0) throw error;
      if (recovery.allocationPlan) throw error;
      const heldCandidateConflict = kernelBoundPort !== undefined
        && error instanceof RuntimeEndpointAllocationError
        && error.ownerId === "runtime-api";
      if ((!isAddressInUse(error) && !heldCandidateConflict) || apiPortPolicy === "fixed" || attempt > bindRetryLimit) throw error;
    }
  }
  try {
    const discoveredById = new Map(bootModel.discovered.map((service) => [service.manifest.id, service]));
    for (const serviceId of [...recovery.committedServiceAdoptionIds ?? []].sort()) {
      const service = discoveredById.get(serviceId);
      if (!service) {
        throw new Error(`Committed service "${serviceId}" is no longer discovered.`);
      }
      await rebindCommittedServiceAdoption(service, {
        workspaceRoot: config.workspaceRoot,
        runtimeGenerationId,
        runtimeInstanceId,
        allocationPlan,
      });
      reboundCommittedServiceIds.add(serviceId);
      transaction.journal = await advanceStartupTransaction(transaction.journal, transaction.journal.phase, {
        completedActions: [`${COMMITTED_SERVICE_ADOPTION_COMPLETE_PREFIX}${serviceId}`],
      });
    }
    if (options.baselineBootstrap) {
      process.env.SERVICE_LASSO_RUNTIME_API_BASE_URL = apiEndpoint.selectors.url.replace(/\/$/, "");
      baselineRuntimeApiPublished = true;
      baselineBootstrap = await bootstrapBaselineServices({
        servicesRoot: config.servicesRoot,
        workspaceRoot: config.workspaceRoot,
        version: config.version,
        serviceIds: requestedBaselineServiceIds(options) ?? undefined,
        endpointAllocationPlan: allocationPlan,
        transactionHooks: {
          runtimeGenerationId,
          runtimeInstanceId,
          materializationHooksFor: (service, kind) => createStartupMaterializationHooks({ transaction, service, kind }),
          artifactAcquisitionHooksFor: (service) => createStartupArtifactAcquisitionHooks({ transaction, service }),
          setupTransactionHooks: createStartupSetupTransactionHooks(transaction),
          beforeServiceStart: async (service) => {
            const serviceId = service.manifest.id;
            transactionStartedServiceIds.add(serviceId);
            transaction.journal = await advanceStartupTransaction(
              transaction.journal,
              transaction.journal.phase,
              {
                completedActions: [`service_start_intended:${serviceId}`],
                addCompensations: [`stop_service:${serviceId}`],
                startedServiceIds: [serviceId],
              },
            );
          },
          afterServiceStart: async (service) => {
            transaction.journal = await advanceStartupTransaction(
              transaction.journal,
              transaction.journal.phase,
              { completedActions: [`service_started:${service.manifest.id}`] },
            );
          },
          afterAction: async (service, action) => {
            const serviceId = service.manifest.id;
            transaction.journal = await advanceStartupTransaction(
              transaction.journal,
              transaction.journal.phase,
              { completedActions: [`baseline_action_completed:${serviceId}:${action}`] },
            );
            await runStartupBaselineActionHook(options, serviceId, action, transaction.journal);
          },
        },
      });
    } else if (runtimeAutostart) {
      await executeRuntimeOrchestrationAction(
        "startAll",
        bootModel,
        config.workspaceRoot,
        allocationPlan,
        runtimeGenerationId,
        runtimeInstanceId,
        async (service) => {
          transaction.journal = await advanceStartupTransaction(
            transaction.journal,
            transaction.journal.phase,
            {
              completedActions: [`service_started:${service.manifest.id}`],
            },
          );
        },
        async (service) => {
          const serviceId = service.manifest.id;
          transactionStartedServiceIds.add(serviceId);
          transaction.journal = await advanceStartupTransaction(
            transaction.journal,
            transaction.journal.phase,
            {
              completedActions: [`service_start_intended:${serviceId}`],
              addCompensations: [`stop_service:${serviceId}`],
              startedServiceIds: [serviceId],
            },
          );
        },
        (service, kind) => createStartupMaterializationHooks({ transaction, service, kind }),
        (service) => createStartupArtifactAcquisitionHooks({ transaction, service }),
        createStartupSetupTransactionHooks(transaction),
      );
    }
    const setupAfterStartup = await readRuntimeSetupStatus({
      workspaceRoot: config.workspaceRoot,
      bindHost,
    });
    observeFixtureStartupPath("setup", setupAfterStartup.setupMode ? "required" : "ready");
    // A listener without a startup orchestration pass must remain available to
    // start the Broker. Fail-closed onboarding belongs after that pass (or in
    // the setup bootstrap route), once its protected transport is reachable.
    if (!setupAfterStartup.setupMode && (options.baselineBootstrap || runtimeAutostart)) {
      await ensureLocalOperatorAuth({
        workspaceRoot: config.workspaceRoot,
        servicesRoot: config.servicesRoot,
      });
    }
  } catch (error) {
    restorePriorRuntimeApiBaseUrl();
    await compensateRuntimeStartupResources({
      config,
      runtimeModel: bootModel,
      generationId: runtimeGenerationId,
      instanceId: runtimeInstanceId,
      transaction,
      startedServiceIds: transactionStartedServiceIds,
      allocationPlan,
      server,
    });
    throw error;
  }
  let instance: Awaited<ReturnType<typeof registerRuntimeInstance>> | null = null;
  let leaseHeartbeat: ReturnType<typeof setInterval> | null = null;
  let resolvedPort = 0;
  try {
    transaction.journal = await advanceStartupTransaction(
      transaction.journal,
      transaction.journal.phase,
      {
        completedActions: ["runtime_schedulers_starting"],
        addCompensations: ["stop_schedulers"],
      },
    );
    monitor?.start();
    updateScheduler?.start();
    telemetryExportScheduler.start();
    transaction.journal = await advanceStartupTransaction(
      transaction.journal,
      transaction.journal.phase,
      {
        completedActions: ["runtime_schedulers_started"],
      },
    );

    const address = server.address();
    if (!address || typeof address === "string") {
      throw new Error("API server failed to expose a TCP address.");
    }
    resolvedPort = address.port;
    if (resolvedPort !== apiEndpoint.port) {
      throw new Error(`Runtime API bound unexpected port ${resolvedPort}; reserved ${apiEndpoint.port}.`);
    }
    if (allocationPlan.generationId !== runtimeGenerationId) {
      throw new Error("Runtime endpoint allocation does not belong to the selected generation.");
    }
    const resolvedApiUrl = apiEndpoint.selectors.url.replace(/\/$/, "");
    instance = await registerRuntimeInstance(config, {
      apiPort: resolvedPort,
      apiUrl: resolvedApiUrl,
      generationId: runtimeGenerationId,
      runtimeRoot: generation.runtimeRoot,
      source: generation.source,
      phase: "running",
    });
    transaction.journal = await advanceStartupTransaction(
      transaction.journal,
      transaction.journal.phase,
      {
        completedActions: ["runtime_instance_registered"],
        addCompensations: ["stop_runtime_instance"],
      },
    );
    leaseHeartbeat = setInterval(() => {
      void refreshRuntimeInstanceLease(config, { generationId: runtimeGenerationId }).catch(() => undefined);
    }, DEFAULT_RUNTIME_INSTANCE_HEARTBEAT_INTERVAL_MS);
    leaseHeartbeat.unref?.();
    await recordProcessOwnership(config.workspaceRoot, {
      ownerType: "runtime",
      ownerId: instance.instanceId,
      generationId: instance.generationId,
      runtimeInstanceId: instance.instanceId,
      pid: process.pid,
      ownerRoot: config.servicesRoot,
      allocationRevision: allocationPlan.allocationId,
      ports: { api: resolvedPort },
      endpoints: [{ name: "api", url: instance.apiUrl }],
      lifecycleState: "running",
      source: "runtime",
    });
    const runtimeOwnership = await findProcessOwnership(config.workspaceRoot, "runtime", instance.instanceId);
    const runtimeOwnershipStatus = runtimeOwnership ? await classifyRegisteredProcess(runtimeOwnership) : "not_running";
    if (
      runtimeOwnershipStatus !== "owned" ||
      runtimeOwnership?.generationId !== runtimeGenerationId ||
      runtimeOwnership.allocation.revision !== allocationPlan.allocationId
    ) {
      throw new Error(`Runtime owned readiness failed with ownership status ${runtimeOwnershipStatus}.`);
    }
    for (const serviceId of new Set([...transactionStartedServiceIds, ...reboundCommittedServiceIds])) {
      const state = getLifecycleState(serviceId);
      if (!state.running || state.runtime.generationId !== runtimeGenerationId) {
        throw new Error(`Service "${serviceId}" readiness does not belong to generation ${runtimeGenerationId}.`);
      }
    }
    transaction.journal = await advanceStartupTransaction(
      transaction.journal,
      "owned_readiness_proven",
      { completedActions: ["owned_readiness_proven"] },
    );
    observeFixtureStartupPath("readiness", "reached");
    await runStartupTransactionPhaseHook(options, transaction.journal);
    await publishRuntimeGeneration(config, runtimeGenerationId, {
      phase: "running",
      allocationRevision: allocationPlan.allocationId,
      endpoints: [{ name: "api", url: instance.apiUrl }],
    });
    transaction.journal = await advanceStartupTransaction(
      transaction.journal,
      "generation_committed",
      { completedActions: ["generation_committed"] },
    );
    observeFixtureStartupPath("generation", "committed");
    await runStartupTransactionPhaseHook(options, transaction.journal);
    transaction.journal = await completeCommittedStartupMaterializationCleanup(transaction.journal);
    transaction.journal = await settleStartupTransaction(transaction.journal, "committed", {
      removeCompensations: [...transaction.journal.pendingCompensations],
    });
    await emitOperatorInboxSystemEvent(config.workspaceRoot, {
      kind: "runtime.startup",
      status: "success",
      summary: `Runtime started on ${resolvedApiUrl} with ${bootModel.discovered.length} discovered service(s).`,
      route: "/api/dashboard",
      correlationKey: runtimeGenerationId,
    });
    const setupAfterCommit = await readRuntimeSetupStatus({
      workspaceRoot: config.workspaceRoot,
      bindHost,
    });
    await emitInboxRuntimeSetup(config.workspaceRoot, setupAfterCommit);
    await emitInboxBrokerAttentionFromKnownFacts(
      config.workspaceRoot,
      knownBrokerFactsFromRuntime(bootModel.registry, setupAfterCommit),
    );
  } catch (error) {
    const generationCommitted = transaction.journal.phase === "generation_committed" &&
      transaction.journal.completedActions.includes("generation_committed");
    if (generationCommitted) {
      transaction.journal = await settleStartupTransaction(transaction.journal, "blocked", {
        failureCode: "materialization_commit_cleanup_failed",
      }).catch(() => transaction.journal);
    } else {
      if (leaseHeartbeat) clearInterval(leaseHeartbeat);
      restorePriorRuntimeApiBaseUrl();
      await compensateRuntimeStartupResources({
        config,
        runtimeModel: bootModel,
        generationId: runtimeGenerationId,
        instanceId: runtimeInstanceId,
        transaction,
        startedServiceIds: transactionStartedServiceIds,
        allocationPlan,
        server,
        monitor,
        updateScheduler,
        telemetryExportScheduler,
      });
      throw error;
    }
  }

  if (!instance || !leaseHeartbeat) {
    throw new Error("Runtime startup committed without an instance lease.");
  }

  let mcpStdio: RunningServiceLassoMcpStdioAdapter | null = null;
  if (options.mcpStdio) {
    const authorization = resolveMcpStdioAuthorization(options.mcpStdio);
    const operatingMode = resolveMcpOperatingMode({ env: options.mcpStdio.env });
    await appendAuditEvent({
      workspaceRoot: config.workspaceRoot,
      source: "runtime-mcp-stdio",
      action: "mcp.auth.allowed",
      actor: authorization.actor.actorId,
      method: "STDIO",
      routeTemplate: "stdio",
      outcome: "success",
      statusCode: 200,
      summary: "Operator MCP stdio adapter accepted a locally configured process credential.",
      reason: "authorized",
      metadata: {
        actorKind: authorization.actor.kind,
        clientId: authorization.actor.clientId,
        permissionProfile: authorization.actor.permissionProfile,
        scopes: [...authorization.actor.scopes],
      },
    });
    mcpStdio = await startServiceLassoMcpStdioAdapter(
      {
        ...bootModel,
        version: config.version,
        workspaceRoot: config.workspaceRoot,
        sharedGlobalEnv: collectRuntimeGlobalEnv(bootModel.registry.list()),
        guardedActionFacade: createMcpGuardedActionFacade(bootModel, {
          ...config,
          endpointAllocationPlan: allocationPlan,
          runtimeGenerationId,
        }),
        mcpOperatingMode: operatingMode,
      },
      authorization,
      { ...options.mcpStdio, operatingMode },
    );
  }

  const localTui = await startLocalTuiSessionServer({
    workspaceRoot: path.resolve(config.workspaceRoot), servicesRoot: path.resolve(config.servicesRoot),
    generationId: runtimeGenerationId, origin: new URL(instance.apiUrl).origin,
  }, async () => {
    const setup = await readRuntimeSetupStatus({ workspaceRoot: config.workspaceRoot });
    const state = await readLocalOperatorAuthState(config.workspaceRoot);
    return setup.vault.ready && !setup.setupMode && state?.credentialsAcknowledged === true;
  }).catch(() => null);

  let stopOnce: Promise<void> | null = null;
  let stop: () => Promise<void> = async () => {};
  stop = async (): Promise<void> => {
    if (stopOnce) {
      await stopOnce;
      return;
    }
    runtimeShutdownSlot.stopping = true;
    stopOnce = (async () => {
      await localTui?.close();
      await publishRuntimeGeneration(config, runtimeGenerationId, { phase: "stopping" });
      clearInterval(leaseHeartbeat);
      await transitionProcessOwnership(
        config.workspaceRoot,
        "runtime",
        instance.instanceId,
        "stopping",
        "owned",
        process.pid,
      );
      await monitor?.stop();
      await updateScheduler?.stop();
      await telemetryExportScheduler?.stop();
      await mcpStdio?.close();
      await withRuntimeMutationCoordination(config.workspaceRoot, async () => {
        await stopAllManagedProcesses();
      });
      await markRuntimeInstanceStopped(config, runtimeGenerationId);
      await closeApiServer(server);
      await transitionProcessOwnership(
        config.workspaceRoot,
        "runtime",
        instance.instanceId,
        "stopped",
        "not_running",
        process.pid,
      );
      await publishRuntimeGeneration(config, runtimeGenerationId, { phase: "stopped" });
      await releaseRuntimeEndpointAllocation(allocationPlan);
    })().finally(() => {
      clearRuntimeShutdown(config.workspaceRoot, stop);
      notifyRuntimeStopped(config.workspaceRoot);
    });
    await stopOnce;
  };
  runtimeShutdownSlot.invoke = stop;
  registerRuntimeShutdown(config.workspaceRoot, stop);

  return {
    server,
    port: resolvedPort,
    url: instance.apiUrl,
    instanceId: instance.instanceId,
    generationId: instance.generationId,
    ownerPid: instance.pid,
    endpointAllocationPlan: allocationPlan,
    baselineBootstrap,
    monitor,
    updateScheduler,
    telemetryExportScheduler,
    mcpStdio,
    stop,
  };
}
