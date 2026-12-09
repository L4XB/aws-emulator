Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length|run#12|AssertionError|assert opened.status_code == 202, (
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ecr registry: POST /v2/<repo>/blobs/uploads/ answers 405 UNSUPPORTED, so no chunked blob upload session can be opened against the registry endpoint

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateLayerUpload

## Description
Cause 1 of 1: the Docker/OCI registry front door does not open an upload session for a chunked blob push.
Failing check: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length.

AWS: recorded behavior only for the registry wire (the ECR Smithy model covers the control-plane/JSON API, not the /v2/ registry protocol; see the ECR registry-authentication documentation the check cites). The recording shows the ECR registry authority accepting an authenticated `POST /v2/<repositoryName>/blobs/uploads/` with no `digest` query parameter and answering HTTP 202 Accepted with: a `Location` header naming the opened session as `/v2/<repositoryName>/blobs/uploads/<lowercase uuid>`, a `Docker-Upload-UUID` equal to that uuid, and an `OCI-Chunk-Min-Length` header carrying a byte count (the smallest non-final chunk the session accepts). The session then accepts `PATCH <session>` with `Content-Range: 0-<n-1>` -> 201 with `Range: 0-<n-1>`, `Docker-Upload-UUID: <uuid>` and a `Location` naming the same session, and `PUT <session>?digest=sha256:<hex>` -> 201 with `Docker-Content-Digest: sha256:<hex>`; afterwards `HEAD /v2/<repo>/blobs/sha256:<hex>` -> 200 with `Content-Length: <n>` and the same `Docker-Content-Digest`, and the control-plane BatchCheckLayerAvailability reports that digest AVAILABLE at <n> bytes.

Emulator: the first request of that sequence is refused. `POST /v2/<repo>/blobs/uploads/` answers HTTP 405 with the OCI error body `{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}`. 405 Method Not Allowed plus code UNSUPPORTED is the emulator's own wording for "this route is not served": no session is created, so no Location, Docker-Upload-UUID or OCI-Chunk-Min-Length is emitted and the PATCH/PUT/HEAD legs are never reachable. The fixed text here is the emulator-authored sentence `the operation is unsupported`; AWS emits no error at all for this request, it emits a 202 whose variable parts (repository name, session uuid, chunk minimum) come from the request and the registry's state.

Why: a client pushing an image with the standard Docker/containerd/OCI chunked flow — which always starts by POSTing to `/v2/<name>/blobs/uploads/` to open a session and then PATCHes chunks — cannot upload a blob at all, and sees a hard 405 that no registry client retries or falls back from (405/UNSUPPORTED is not a resumable-upload signal). Any workflow that pushes layers through the registry authority rather than the JSON layer-upload API is dead at step one, and blobs pushed that way are therefore never visible to BatchCheckLayerAvailability.

Fix: the ECR registry (/v2/) request router and its blob-upload handler in the ecr crate — add the POST-to-open-session route (202 + Location + Docker-Upload-UUID + OCI-Chunk-Min-Length), the PATCH chunk-append leg (201 + Range + Location + Docker-Upload-UUID) and the PUT ?digest= finalize leg (201 + Docker-Content-Digest), backed by the same layer state BatchCheckLayerAvailability and HEAD /v2/<repo>/blobs/<digest> read, so a registry-pushed blob is indistinguishable from one pushed through InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload.

Traces: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length.

## Evidence
Expected (AWS, from the recording): `POST /v2/<repo>/blobs/uploads/` with `Authorization: Basic <GetAuthorizationToken token>` -> 202, `Location: /v2/<repo>/blobs/uploads/<uuid>`, `Docker-Upload-UUID: <uuid>`, `OCI-Chunk-Min-Length: <bytes>`; then PATCH of the chunk -> 201 with `Range: 0-20971519`; then `PUT ?digest=sha256:<hex>` -> 201 with `Docker-Content-Digest: sha256:<hex>`; then `HEAD /v2/<repo>/blobs/sha256:<hex>` -> 200 with `Content-Length: 20971520`.

Actual (emulator): `AssertionError: POST /v2/<repo>/blobs/uploads/ answered 405, expected 202: b'{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}'`. No upload session is created and the remaining legs are never exercised.

## Steps to Reproduce
1. ecr.create_repository(repositoryName=<unique>).
2. auth = ecr.get_authorization_token()['authorizationData'][0]; registry = auth['proxyEndpoint']; token = auth['authorizationToken'].
3. POST {registry}/v2/<repo>/blobs/uploads/ with header `Authorization: Basic {token}` and no body, redirects not followed.
   -> emulator: 405 with {"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}; AWS: 202 with Location, Docker-Upload-UUID and OCI-Chunk-Min-Length.
4. (unreachable) PATCH the returned session with 20971520 bytes and `Content-Range: 0-20971519` -> expect 201 with `Range: 0-20971519`; PUT <session>?digest=sha256:<hex> -> expect 201 with Docker-Content-Digest; HEAD /v2/<repo>/blobs/<digest> -> expect 200 and Content-Length 20971520; batch_check_layer_availability -> expect AVAILABLE at 20971520.
Re-replay: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length.
