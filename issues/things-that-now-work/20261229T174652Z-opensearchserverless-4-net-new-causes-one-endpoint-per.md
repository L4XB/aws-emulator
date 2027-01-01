Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchserverless.create-vpc-endpoint-reused-client-token-returns-same-endpoint opensearchserverless.delete-ingestion-stream-replayed-client-token-returns-same-deletion opensearchserverless.create-ingestion-stream-duplicate-name-conflict-rejected opensearchserverless.delete-vpc-endpoint-replayed-client-token-returns-same-deletion
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: opensearchserverless.create-vpc-endpoint-reused-client-token-returns-same-endpoint|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {answer!r}")
Issue-Key: opensearchserverless|DeleteIngestionStream|ConflictException
Issue-Key: opensearchserverless.create-ingestion-stream-duplicate-name-conflict-rejected|run#42|AssertionError|assert (code, message) == ("ConflictException", held), (
Issue-Key: opensearchserverless.delete-vpc-endpoint-replayed-client-token-returns-same-deletion|run#16|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: 996e06bdeeb5eff337d081d8de0a25baaf3742d8

# opensearchserverless: 4 net-new causes — one-endpoint-per-VPC not enforced, DELETING stream delete refused instead of replayed, and two wrong ConflictException messages

> _Note: this issue was identified against the code base at commit `996e06bdeeb5eff337d081d8de0a25baaf3742d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcEndpoint

## Description
Four net-new root causes found in the OpenSearch Serverless emulator by the behavioral suite. All four are in the opensearchserverless service (bootstrapped), none is marked ALREADY FILED or OWNED. The three open opensearchserverless-related issues (20261029T175047Z-opensearchserverless-updateindex-validation.md, and the two 20261109T154357Z-cloudformation* CloudFormation issues) cover other operations and do not cover any cause below.

=== Cause 1 of 4: CreateVpcEndpoint accepts a second VPC endpoint in a VPC that already has one ===
AWS: OpenSearch Serverless allows at most one VPC endpoint per VPC per account. A CreateVpcEndpoint naming a different endpoint name but the same vpcId, sent under a FRESH clientToken (so it is not an idempotent replay), is refused with HTTP 409 ConflictException (Smithy: CreateVpcEndpoint errors include ConflictException, httpError 409; clientToken carries @idempotencyToken and the operation is @idempotent). Recorded message template: "Failed to create a VpcEndpoint <name> for AccountId <accountId> :: There is already a VpcEndpoint exist under VpcId <vpcId>" — fixed text is "Failed to create a VpcEndpoint ", " for AccountId ", " :: There is already a VpcEndpoint exist under VpcId "; the variable parts are the requested endpoint name, the caller's account id, and the vpcId from the request. No endpoint is created and the refused name never appears in ListVpcEndpoints.
Emulator: the second create is ACCEPTED with HTTP 200 and a createVpcEndpointDetail for a brand-new endpoint (status PENDING, a second vpce- id in the same VPC). No ConflictException at all.
Why: a client that relies on AWS's one-endpoint-per-VPC invariant sees two endpoints in one VPC, so error handling for the duplicate case is never exercised and account state diverges (ListVpcEndpoints/BatchGetVpcEndpoint report an endpoint AWS would never have created).
Fix: the CreateVpcEndpoint handler's validation/state — before minting an endpoint, check the stored endpoints for one already bound to the request's vpcId (after the clientToken replay lookup, so a true replay still returns the first endpoint) and refuse with ConflictException.
Traces: opensearchserverless.create-vpc-endpoint-reused-client-token-returns-same-endpoint

=== Cause 2 of 4: DeleteIngestionStream on a stream already DELETING is refused instead of answering the in-flight deletion ===
AWS: DeleteIngestionStream is @idempotent with an @idempotencyToken clientToken. A delete of a stream that is already in DELETING status — whether the original clientToken is replayed or a brand-new clientToken is sent — succeeds with HTTP 200 and returns the SAME deletion payload as the first call: {collectionId, ingestionStreamId, ingestionStreamName, status: "DELETING"}. Once the stream reads DELETED the same call still succeeds and returns that payload with status "DELETED". ConflictException is reserved for states that genuinely conflict, not for a delete of something already deleting. (Smithy: DeleteIngestionStream @idempotent; output members collectionId/ingestionStreamId/ingestionStreamName/status; ConflictException httpError 409.)
Emulator: the delete of the DELETING stream is refused with HTTP 409 ConflictException "Ingestion stream with ID <id> cannot be deleted because it is in DELETING status, not ACTIVE, CREATE_FAILED, or DELETE_FAILED" (<id> is the stream id from the request; the rest is the emulator's own fixed text and has no AWS counterpart for this case).
Why: a client retrying a delete after a timeout, or a cleanup path that deletes unconditionally, gets a hard 409 where AWS returns success, so retries and teardown break.
Fix: the DeleteIngestionStream handler's state transition — treat DELETING (and DELETED) as already-satisfied and return the stored deletion detail, instead of restricting the delete to ACTIVE/CREATE_FAILED/DELETE_FAILED.
Traces: opensearchserverless.delete-ingestion-stream-replayed-client-token-returns-same-deletion

=== Cause 3 of 4: CreateIngestionStream duplicate-name ConflictException carries the wrong message ===
AWS: a CreateIngestionStream under a name an existing stream in the account already holds (including a stream that has been deleted but still reads DELETED) is refused with HTTP 409 ConflictException (Smithy: CreateIngestionStream errors include ConflictException, httpError 409) and the message "An ingestion named '<ingestionStreamName>' already exists in account '<accountId>'." Fixed text: "An ingestion named '", "' already exists in account '", "'."; the variable parts are the requested ingestionStreamName and the caller's account id.
Emulator: the status and code are right (409 ConflictException) but the message is "An ingestion stream with name '<name>' already exists." — different fixed text ("An ingestion stream with name '" / "' already exists.") and it omits the account id entirely.
Why: clients and tooling that match on the error message (or surface it to users) see text AWS never emits, and the account id AWS includes is missing.
Fix: the CreateIngestionStream handler's duplicate-name validation — emit AWS's message template, filling in the requested stream name and the caller's account id.
Traces: opensearchserverless.create-ingestion-stream-duplicate-name-conflict-rejected

=== Cause 4 of 4: DeleteVpcEndpoint not-deletable ConflictException names the resource as "VPC endpoint" instead of "VpcEndpoint" ===
AWS: a DeleteVpcEndpoint for an endpoint that is not ACTIVE or FAILED, sent under a clientToken other than the one that started the in-flight deletion, is refused with HTTP 409 ConflictException (Smithy: DeleteVpcEndpoint errors include ConflictException, httpError 409) and the message "VpcEndpoint cannot be deleted because it is not in 'ACTIVE' or 'FAILED' status." — entirely fixed text, no variable parts.
Emulator: status and code are right but the message reads "VPC endpoint cannot be deleted because it is not in 'ACTIVE' or 'FAILED' status." — the resource is spelled "VPC endpoint" where AWS writes "VpcEndpoint".
Why: message-matching clients and assertions fail on a one-token wording difference in otherwise fixed text that AWS treats as a requirement.
Fix: the DeleteVpcEndpoint handler's status-guard error construction — use AWS's exact wording "VpcEndpoint". (Note the sibling ResourceNotFoundException for a gone endpoint uses "VpcEndpoint with ID '<id>' cannot be found.", same vocabulary.)
Traces: opensearchserverless.delete-vpc-endpoint-replayed-client-token-returns-same-deletion

## Evidence
Cause 1 — CreateVpcEndpoint, second endpoint in the same VPC under a fresh clientToken:
  Expected: HTTP 409 ConflictException, message "Failed to create a VpcEndpoint <name> for AccountId <accountId> :: There is already a VpcEndpoint exist under VpcId <vpcId>", and the refused name absent from ListVpcEndpoints.
  Actual:   HTTP 200 with {'createVpcEndpointDetail': {'id': 'vpce-...', 'name': '<name>', 'status': 'PENDING'}} — a second endpoint created in the same VPC.
  Check assertion: _refusal(...) raised "expected a refusal, the call succeeded with {...'status': 'PENDING'...}".

Cause 2 — DeleteIngestionStream against a stream in DELETING status:
  Expected: HTTP 200, body {collectionId, ingestionStreamId, ingestionStreamName, status: "DELETING"} identical to the first delete's body (and status "DELETED" once the stream reads DELETED).
  Actual:   HTTP 409 ConflictException "Ingestion stream with ID <streamId> cannot be deleted because it is in DELETING status, not ACTIVE, CREATE_FAILED, or DELETE_FAILED".

Cause 3 — CreateIngestionStream with a name already held:
  Expected: ("ConflictException", "An ingestion named '<streamName>' already exists in account '<accountId>'.")
  Actual:   ("ConflictException", "An ingestion stream with name '<streamName>' already exists.")
  Check assertion: "a second stream named like the first gave 'ConflictException': \"An ingestion stream with name '...' already exists.\""

Cause 4 — DeleteVpcEndpoint on a DELETING endpoint under a new clientToken:
  Expected: ("ConflictException", "VpcEndpoint cannot be deleted because it is not in 'ACTIVE' or 'FAILED' status.")
  Actual:   ("ConflictException", "VPC endpoint cannot be deleted because it is not in 'ACTIVE' or 'FAILED' status.")

## Steps to Reproduce
Cause 1 (CreateVpcEndpoint): create a VPC with DNS support and hostnames enabled, one subnet and one security group. CreateVpcEndpoint(name=A, vpcId, subnetIds, securityGroupIds, clientToken=T1) -> succeeds. CreateVpcEndpoint with the same request and clientToken=T1 again -> must return the same endpoint id/name. Now CreateVpcEndpoint(name=B, same vpcId/subnetIds/securityGroupIds, clientToken=T2) -> AWS refuses with 409 ConflictException; the emulator returns 200 and a second endpoint. Confirm with ListVpcEndpoints that only one name is present.

Cause 2 (DeleteIngestionStream): create an encryption security policy, a collection group, a SEARCH collection, an SQS queue, an IAM role trusted by aoss.amazonaws.com, and a data access policy; wait for the collection to be ACTIVE. CreateIngestionStream(collectionId, ingestionStreamName, indexName, source={s3:{sqsArn}}, roleArn) and wait for ACTIVE. DeleteIngestionStream(collectionId, ingestionStreamId, clientToken=T) -> status DELETING. Repeat with clientToken=T (replay) and then with a fresh clientToken while the stream is still DELETING -> both must answer the same DELETING body; the emulator raises 409 ConflictException. After the stream reads DELETED, replay with T -> must answer the same body with status DELETED.

Cause 3 (CreateIngestionStream): with the same setup, create a stream named N and wait for ACTIVE. CreateIngestionStream again with ingestionStreamName=N (any indexName) -> inspect the ConflictException message. Repeat after deleting the first stream and waiting until it reads DELETED: the name is still held and the same message must come back.

Cause 4 (DeleteVpcEndpoint): create the VPC/subnet/security group, CreateVpcEndpoint and wait for ACTIVE. DeleteVpcEndpoint(id, clientToken=T) -> DELETING; replay with T -> same body; then DeleteVpcEndpoint(id, clientToken=<fresh uuid>) while it is DELETING -> inspect the ConflictException message.
