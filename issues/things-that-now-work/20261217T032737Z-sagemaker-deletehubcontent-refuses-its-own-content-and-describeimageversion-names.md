Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-leaderboard-candidate-lifecycle
Issue-Step: teardown#21
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-leaderboard-candidate-lifecycle sagemaker-image-version-alias-listing sagemaker-image-version-create-list-delete sagemaker-image-version-listing-order-and-pages sagemaker-image-version-update-metadata-and-aliases
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DeleteHubContent|2xx->4xx|status
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ContainerImage
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a

# DeleteHubContent refuses its own content and DescribeImageVersion names an unserved registry

> _Note: this issue was identified against the code base at commit `e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteHubContent

## Description
2 net-new causes on sagemaker that no open issue's replay key covers.

Cause 1 of 2: DeleteHubContent refuses hub content the fixture imported.
AWS: Smithy: DeleteHubContent takes required HubName, HubContentType, HubContentName and HubContentVersion and has output Unit - a successful delete is HTTP 200 with an empty body; its modeled errors are ResourceInUse and ResourceNotFound (both httpError 400). The recording for this fixture's teardown is a 200.
Emulator: HTTP 400.
Why: hub content imported by a client can never be deleted, so teardown of any hub-using workflow leaves the hub populated and a subsequent re-import of the same name/version hits a conflict.
Fix: DeleteHubContent's handler and the hub-content state it resolves HubName/HubContentType/HubContentName/HubContentVersion against. Note the same fixture's ImportHubContent at setup#3 also diverges and IS owned by 20261213T161158Z-sagemaker-hub-content-import-update-version-resolution-and.md; this delete step is reported as its own unowned cluster, so re-replay this step explicitly rather than assuming the import fix closes it.
Traces: sagemaker-leaderboard-candidate-lifecycle#teardown#21.

Cause 2 of 2: DescribeImageVersion's ContainerImage names a container registry host the emulator does not serve.
AWS: Smithy: DescribeImageVersion output ContainerImage targets ImageContainerImage (@length 1..255) and carries the resolved container image reference for the version. The replay comparator classifies the emulator's value as host_not_own: the emulator announces a <account>.dkr.ecr.<region>.amazonaws.com registry host rather than the ECR endpoint it is actually reachable on.
Emulator: 200 with ContainerImage pointing at an ECR host that is not the emulator's own address, so a client that pulls or resolves that reference leaves the emulator entirely.
Why: any client that takes DescribeImageVersion's ContainerImage and resolves/pulls it egresses to an address the emulator does not serve, and the pull fails or hits the real internet; the value is not usable against the emulator.
Fix: DescribeImageVersion's response projection (and the image-version state that records the resolved image) must announce the registry host the emulator serves, the same way the owned endpoint-side finding 20261216T175754Z-sagemaker-describe-projections-diverge-tuning-launched-training-job.md describes for DescribeEndpoint's DeployedImages.ResolvedImage - that issue does not carry this operation's replay key.
Traces: sagemaker-image-version-alias-listing#task#14 (same cluster, 9 steps: sagemaker-image-version-alias-listing#task#16 and #task#23, sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14 and #task#16, sagemaker-image-version-update-metadata-and-aliases#task#14, #task#16 and #task#19).

## Evidence
Cause 1 sagemaker-leaderboard-candidate-lifecycle#teardown#21 (DeleteHubContent): status expected 200, got 400 (divergence_key service=sagemaker|DeleteHubContent|status=200->400|keys=status).
Cause 2 sagemaker-image-version-alias-listing#task#14 (DescribeImageVersion, 200 -> 200): $.ContainerImage verdict host_not_own - the emulator serves '<account>.dkr.ecr.us-west-2.amazonaws.com/<repo>@sha256:<digest>', a registry host it is not reached on; affected_count 9 across five image-version fixtures.

## Steps to Reproduce
1. Replay sagemaker-leaderboard-candidate-lifecycle through teardown#21: DeleteHubContent for the hub content the fixture imported must answer 200 with an empty body; the emulator answers 400.
2. Replay sagemaker-image-version-alias-listing step task#14: DescribeImageVersion returns ContainerImage naming a <account>.dkr.ecr.<region>.amazonaws.com host rather than the registry endpoint the emulator serves; the same divergence recurs on the other eight steps in the cluster.
