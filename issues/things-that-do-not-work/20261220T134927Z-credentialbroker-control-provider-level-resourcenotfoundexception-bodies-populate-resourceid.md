Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-api-key-provider-bounds-and-ready
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-api-key-provider-bounds-and-ready credentialbroker-control-api-key-provider-create-list-delete
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|DeleteCredentialProvider|4xx->4xx|$.resourceId
Issue-Key: credentialbroker-control|DeleteCredentialProvider|4xx->4xx|$.resourceType
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->4xx|$.resourceId
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->4xx|$.resourceType
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: e5c685ab603c485d5fb0f3c816f47ed2d6a6fac6

# credentialbroker-control: provider-level ResourceNotFoundException bodies populate resourceId and resourceType that AWS leaves unset

> _Note: this issue was identified against the code base at commit `e5c685ab603c485d5fb0f3c816f47ed2d6a6fac6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCredentialProvider, GetCredentialProvider

## Description
TWO net-new root causes in the CredentialBroker Control emulator (sdkId 'CredentialBroker Control', com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane, restJson1), found replaying wire trace set simparity-wire-aws-v1. Both are on the PROVIDER-level not-found path: the HTTP status (404), the error code (ResourceNotFoundException) and — unlike the pool path — the message text are all correct, but the emulator additionally fills in the two OPTIONAL members resourceId and resourceType that AWS leaves absent on this path. BOTH causes must be closed before this issue is submitted.

Relation to open issues: 20261217T142433Z-credentialbroker-control-refusal-bodies-diverge-validation-messages-echo.md covers the pool not-found/conflict MESSAGE wording and the extra members on the POOL and CONFLICT paths (its causes 8-10). It does NOT carry a replay key for either cluster below — the provider not-found clusters here diverge ONLY in resourceId/resourceType, with the message already matching — so these two causes are net-new and must be re-replayed against the fixture steps named below.

=== Cause 1 of 2: DeleteCredentialProvider's 404 body carries resourceId/resourceType ===
AWS: Smithy: DeleteCredentialProvider (POST /DeleteCredentialProvider, http code 202) errors ResourceNotFoundException (httpError 404). ResourceNotFoundException members: message (String, @required), resourceId (String, optional, documented "The identifier of the resource that could not be found, echoed from the request"), resourceType (String, optional, documented "The type of the resource named by resourceId, when present"). Recorded behavior: HTTP 404, code ResourceNotFoundException, the provider-not-found message as recorded, and resourceId and resourceType BOTH ABSENT from the JSON body — AWS does not attribute this not-found to a resource descriptor, it reports only the message.
Emulator: emits the same 404 and code but adds resourceId = the credentialProviderIdentifier echoed from the request and resourceType = 'credentialprovider'.
Why: both members are documented as present only "when present"/"echoed from the request", so a client branches on their presence to decide whether the service attributed the miss to a concrete resource. Against the emulator that branch is always taken, and a client that renders resourceType shows a resource-kind string AWS never sent for a provider delete.
Fix: the shared refusal module's provider-not-found refusal (the same component issue ...refusal-bodies-diverge... names for the pool path) — it must set message only and leave resourceId/resourceType unset, not the DeleteCredentialProvider handler.
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#10.

=== Cause 2 of 2: GetCredentialProvider's 404 body carries the same two members ===
AWS: Smithy: GetCredentialProvider (POST /GetCredentialProvider, @readonly, http code 200) errors ResourceNotFoundException (httpError 404); same shape as above. Recorded behavior: HTTP 404, code ResourceNotFoundException, message only, resourceId/resourceType ABSENT. GetCredentialProvider is the documented poll target for observing an asynchronous provider delete, so this body is on the hot path of every delete-and-wait client.
Emulator: adds resourceId = the provider id resolved from the request and resourceType = 'credentialprovider'.
Why: as cause 1, and because this is the poll path a client reaches it on every delete, so the divergent body is served repeatedly rather than once.
Fix: same shared provider-not-found refusal; the read path must produce the identical body to the delete path.
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#12 (cluster also covers credentialbroker-control-api-key-provider-create-list-delete#task#7).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 9 fixtures replayed, 131 steps, 43 passed, score 32.8%). Status and error code matched in both clusters; only the two optional members diverge.

Cause 1 — credentialbroker-control-api-key-provider-bounds-and-ready#task#10, DeleteCredentialProvider, expected 404 / actual 404:
  $.resourceId: type_mismatch (expected None i.e. member absent, got the credentialProviderIdentifier from the request)
  $.resourceType: type_mismatch (expected None i.e. member absent, got 'credentialprovider')

Cause 2 — credentialbroker-control-api-key-provider-bounds-and-ready#task#12, GetCredentialProvider, expected 404 / actual 404:
  $.resourceId: type_mismatch (expected None i.e. member absent, got the provider id)
  $.resourceType: type_mismatch (expected None i.e. member absent, got 'credentialprovider')
  affected also: credentialbroker-control-api-key-provider-create-list-delete#task#7

The recorded ids in these diffs are per-run values of the emulator's id allocator and are not the requirement; the requirement is that both members are ABSENT from a provider-level ResourceNotFoundException body.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect the 404 bodies:
1. Cause 1 — fixture credentialbroker-control-api-key-provider-bounds-and-ready, step task#10: POST /DeleteCredentialProvider naming a credentialProviderIdentifier that does not exist in the pool; read the 404 body and confirm resourceId and resourceType are present (they must be absent).
2. Cause 2 — same fixture, step task#12: delete a provider, then POST /GetCredentialProvider for it; read the 404 body and confirm the same two members are present (they must be absent). Re-replay credentialbroker-control-api-key-provider-create-list-delete#task#7 as well.
