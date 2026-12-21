Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-image-version-alias-listing
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-image-version-alias-listing sagemaker-image-version-create-list-delete sagemaker-image-version-listing-order-and-pages sagemaker-image-version-update-metadata-and-aliases
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ContainerImage
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: bdc1831546fb2127d852e8c77597c137e6048dd9

# DescribeImageVersion returns a ContainerImage registry path on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `bdc1831546fb2127d852e8c77597c137e6048dd9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImageVersion

## Description
Cause 1 of 1: DescribeImageVersion hands back a ContainerImage registry path whose host is a real AWS ECR registry endpoint rather than the address the emulator is actually reached on, so the value it announces is not resolvable or servable in the emulated environment.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model) models DescribeImageVersionResponse.ContainerImage as target ImageContainerImage, @length min 1 max 255, documented as "The registry path of the container image that contains this image version." It is a *registry path* — an address a client is expected to resolve and pull from — derived from the BaseImage supplied to CreateImageVersion (CreateImageVersionRequest.BaseImage, ImageBaseImage, @length 1..255, pattern ".*"). Real SageMaker returns a path on a registry host that genuinely serves that image for the caller. The modeled shape puts no constraint on the host portion, so the requirement here is reachability, not syntax: recorded behavior plus the replay harness's host-ownership check are the ground truth.

Emulator: for every read of an image version the emulator echoes a ContainerImage of the general form <account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest> — i.e. the public AWS ECR registry host for the account and region taken from the request — instead of rewriting the registry host (and port) to the endpoint the emulator itself is served on. HTTP status is 200 on both sides and every other member of the response matches; the single diverging member is $.ContainerImage, and the replay harness classifies it `host_not_own`: the emulator announced an address other than the one it is reached on. The fixed part of the value (the repository name and the @sha256: digest form) is correct; the part that is wrong is the host authority, which must come from the emulator's own serving endpoint, not from a template built out of the account id and region.

Why: a client that does what the field exists for — take the registry path and pull the container image, or feed it to a downstream SageMaker resource that pulls it — is pointed off-box at real AWS ECR. Against a sandboxed or offline emulator that is a name-resolution or egress failure; against a network with real AWS reachable it is an unintended live call to a registry that does not hold the emulated image, and it will 404 or deny on authentication. Either way the image version the emulator reports as created cannot be consumed, so any workflow that threads a custom SageMaker image through to an app or endpoint breaks at the pull. The breakage is silent at the API layer: the describe call returns 200, so the client only discovers it later, far from the operation that produced the bad address.

Fix: belongs in the SageMaker image-version response path — the DescribeImageVersion handler's serializer, and the shared endpoint/URI-rendering helper it uses to build registry paths, which must substitute the emulator's own advertised host and port for the ECR registry authority rather than formatting <account>.dkr.ecr.<region>.amazonaws.com. Because the stored image-version record is read by several operations, the rewrite belongs where the registry path is rendered for the wire, so ListImageVersions/UpdateImageVersion read paths pick it up for free rather than being patched one by one.

Traces: 9 steps across 4 fixtures, all one cluster — sagemaker-image-version-alias-listing#task#14 (representative), #task#16, #task#23; sagemaker-image-version-create-list-delete#task#16; sagemaker-image-version-listing-order-and-pages#task#14, #task#16; sagemaker-image-version-update-metadata-and-aliases#task#14, #task#16, #task#19. Divergence key: service=sagemaker|DescribeImageVersion|status=200->200|keys=$.ContainerImage.

No open issue covers this. The only issues naming image versions are 20261217T061416Z-lambda-microvms-over-long-imageversion-path-label-answered-404-instead.md and 20261220T123602Z-lambda-microvms-createmicrovmimage-does-not-persist-the-requested-baseimageversion-so.md, both of which are lambda-microvms, a different service and a different field.

## Evidence
Replay cluster (verdict: mismatch, host_not_own), DescribeImageVersion, expected_status 200 / actual_status 200, affected_count 9.

Detail as reported by the replay:
  $.ContainerImage: host_not_own (expected '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-smimg-1ab74b2c-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713', got '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-smimg-1ab74b2c-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713')

Expected: a ContainerImage registry path whose authority is a host that actually serves the image version to the caller — under the emulator, the host and port the emulator is reached on.

Actual: a registry path whose authority is the public AWS ECR endpoint for the account and region in the request (<account-id>.dkr.ecr.<region>.amazonaws.com), a host the emulator does not serve. The repository segment and the @sha256:<digest> reference are well formed; only the host authority diverges. The account id, region, repository name and digest shown above are this run's values filling the template, not requirements.

Status and shape are otherwise correct: 200 with every other modeled member of DescribeImageVersionResponse matching, which is why the defect is invisible to a status-only check.

Smithy consulted: DescribeImageVersion input {ImageName required, Version, Alias} / output member ContainerImage -> ImageContainerImage @length(1,255), doc "The registry path of the container image that contains this image version."; CreateImageVersion input member BaseImage -> ImageBaseImage @length(1,255) required.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a SageMaker client at its data listener.
2. CreateImage with an image name, then CreateImageVersion for it, supplying a BaseImage ECR registry path and a ClientToken.
3. Call DescribeImageVersion with that ImageName (by Version or by Alias).
4. Read $.ContainerImage in the 200 response: its host authority is <account-id>.dkr.ecr.<region>.amazonaws.com, not the host:port the emulator is being reached on.
5. Attempt to resolve or pull from that registry path from the same place the client runs — it leaves the emulator entirely instead of reaching the emulator that reported the image version.
6. Equivalent reproduction by replay: replay fixture sagemaker-image-version-alias-listing and inspect step task#14; the same cluster also reproduces at sagemaker-image-version-alias-listing#task#16 and #task#23, sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14 and #task#16, and sagemaker-image-version-update-metadata-and-aliases#task#14, #task#16 and #task#19.
