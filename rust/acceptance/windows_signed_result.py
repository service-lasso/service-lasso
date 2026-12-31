"""Construct the closed result only after the caller completes every proof gate."""
STAGES = ["ready", "available", "activated", "available", "rolled_back", "available", "activated",
          "recovered", "recovered", "rolled_back"]


def completed(host, pin, staged, keyboard_sha, layout, stages):
    return dict(qualified=False, scope=host + "-packaged-gateway-signed-update", source=pin["revision"],
                coreArchive=pin["sha256"], testPath="signed-fixture/" + staged["test"].name,
                testSha256=staged["testSha256"], fixture=keyboard_sha, signedFixture=staged["fixtureSha256"],
                releaseProof=dict(builderJobEmpty=True, buildJobsEmpty=True, compilerInvocation=True,
                                  gatewayObserved=True, apiObserved=True, archiveBytesEqual=True,
                                  loadedImageSectionIdentity=False),
                cargoLayout=layout, recoveryFixture=staged["recoverySha256"], stages=stages,
                remaining=["signed-channel-operator-continuity", "interrupted-upgrade", "worker-handle-custody"])
