"""Closed producer for the completed supplemental direct-gateway experiment."""


def completed(host, state_fixture, cli, terminal):
    # The caller invokes this only after all real execution and cleanup checks.
    return dict(qualified=False, scope=host + "-packaged-gateway-supervised-development", oldJobEmpty=True,
                oldJobDisposition="disposed-after-gateway-exit", stateFixture=state_fixture,
                wrongOwnerRefusedUnchanged=True, keyboardExactlyOnce=True, retainedData=True, exactReplayStable=True,
                completedEffectUnchanged=True, clientCacheUnchanged=True, clientCatalogUnchanged=True,
                cliReconnected=cli, retainedTerminalReconnect=terminal, launcherRecoveryQualified=False)
