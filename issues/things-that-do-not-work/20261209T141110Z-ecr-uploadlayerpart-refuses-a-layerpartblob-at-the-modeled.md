Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.a-20-mib-layer-part-completes-to-an-available-layer-of-that-size ecr.layer-parts-of-20-and-5-mib-join-in-order-and-a-noncontiguous-part-is-rejected
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|UploadLayerPart|413
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ecr: UploadLayerPart refuses a layerPartBlob at the modeled 20971520-byte maximum with a bare HTTP 413, so a full-size layer part can never be uploaded

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadLayerPart

## Description
REOPENS 20261022T234922Z-ecr-uploadlayerpart-stub.md: its fix left the call refused.

Cause 1 of 1: a maximum-size layer part is rejected at the transport instead of being accepted.
Failing checks: ecr.a-20-mib-layer-part-completes-to-an-available-layer-of-that-size, ecr.layer-parts-of-20-and-5-mib-join-in-order-and-a-noncontiguous-part-is-rejected.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) models UploadLayerPart.layerPartBlob as a blob with @length min 0, max 20971520 — a part of exactly 20971520 bytes (20 MiB) is INSIDE the modeled maximum, so AWS accepts it and answers 200 with registryId, repositoryName, uploadId and lastByteReceived = partLastByte. UploadLayerPart's only modeled failures are InvalidLayerPartException, InvalidParameterException, KmsException, LimitExceededException, RepositoryNotFoundException, UploadNotFoundException (all client errors, HTTP 400) and ServerException (HTTP 500); no 413 and no non-modeled transport status is part of the operation's contract. A part at or below the modeled maximum travels base64-encoded inside the JSON body (≈1.34x the blob, ≈28 MB for a 20 MiB part), and AWS ingests that body.

Emulator: UploadLayerPart with a 20971520-byte layerPartBlob answers HTTP 413 with an EMPTY body — botocore surfaces it as `An error occurred (413) when calling the UploadLayerPart operation:` with no error code and no message, i.e. not an ECR error shape at all. Smaller parts in the same group succeed, so the refusal tracks the encoded request-body size, not the request's contents. Because the refusal carries no `__type`/`message`, it is produced before (or instead of) the operation's own validation.

Why: a client cannot push any real container layer whose part reaches the documented ceiling. Every image-push path that chunks at AWS's maximum part size (the Docker/containerd clients and the AWS CLI do) dies on the first part, and the failure is unclassifiable: botocore raises a ClientError with code "413" instead of one of the modeled exceptions, so retry/backoff logic keyed on InvalidLayerPartException or LimitExceededException never engages. The second check also shows the follow-on effect: the contiguity rule (a non-contiguous partFirstByte must be refused InvalidLayerPartException) can never be exercised because the first full-size part never lands.

Fix: the shared HTTP request-body ingest limit in front of the service handlers (the component that answers 413 with an empty body) must admit at least the base64/JSON expansion of a 20971520-byte blob; the size rule itself belongs in UploadLayerPart's input validation in the ecr crate, which must answer a modeled 400 error — never an un-modeled 413 — when layerPartBlob exceeds @length max, and must accept it at exactly the maximum. CompleteLayerUpload/BatchCheckLayerAvailability must then report the assembled layer AVAILABLE at that byte size.

Traces: ecr.a-20-mib-layer-part-completes-to-an-available-layer-of-that-size (single 20 MiB part, expects 200 then layerAvailability AVAILABLE with layerSize 20971520); ecr.layer-parts-of-20-and-5-mib-join-in-order-and-a-noncontiguous-part-is-rejected (20 MiB + 5 MiB parts joined in order).

## Evidence
Expected (AWS): UploadLayerPart(repositoryName=<repo>, uploadId=<uuid>, partFirstByte=0, partLastByte=20971519, layerPartBlob=<20971520 bytes>) -> HTTP 200, body {registryId:<account>, repositoryName:<repo>, uploadId:<uuid>, lastByteReceived:20971519}; CompleteLayerUpload then returns layerDigest sha256:<hex of those bytes> and BatchCheckLayerAvailability reports (layerDigest, AVAILABLE, 20971520) with no failures.

Actual (emulator): HTTP 413 with an empty body. botocore: `botocore.exceptions.ClientError: An error occurred (413) when calling the UploadLayerPart operation:` (error code is the bare status "413"; no error code and no message are serialized). The check fails before CompleteLayerUpload is ever called. Identical failure in the 20 MiB + 5 MiB multi-part check. Fixed-text vs variable parts: AWS's success response has no message; the diverging artifact here is the status (413 where 200 is required) plus the absence of any modeled error code/message — the variable parts of the expected body (account id, repository name, uploadId, lastByteReceived) all come from the request and the emulator's state.

## Steps to Reproduce
1. ecr.create_repository(repositoryName=<unique>).
2. started = ecr.initiate_layer_upload(repositoryName=<repo>); uploadId = started['uploadId'].
3. blob = 20 * 1024 * 1024 random bytes (20971520 bytes).
4. ecr.upload_layer_part(repositoryName=<repo>, uploadId=uploadId, partFirstByte=0, partLastByte=20971519, layerPartBlob=blob) with a long read timeout.
   -> emulator answers HTTP 413 with an empty body; AWS answers 200 with lastByteReceived=20971519.
5. (unreachable) ecr.complete_layer_upload(... layerDigests=['sha256:'+sha256(blob)]) and ecr.batch_check_layer_availability(... ) -> expect AVAILABLE, layerSize 20971520.
Re-replay: ecr.a-20-mib-layer-part-completes-to-an-available-layer-of-that-size, ecr.layer-parts-of-20-and-5-mib-join-in-order-and-a-noncontiguous-part-is-rejected.
