Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-queue-member-association-refused-for-an-unknown-identity-store
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-queue-member-association-refused-for-an-unknown-identity-store deadline-queue-allowed-storage-profile-reads
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|AssociateMemberToQueue|4xx->2xx|$
Issue-Key: deadline|AssociateMemberToQueue|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: deadline|AssociateMemberToQueue|4xx->2xx|status
Issue-Key: deadline|ListQueueMembers|2xx->2xx|$.members[*]
Issue-Key: deadline|GetStorageProfileForQueue|4xx->4xx|$.message
Issue-Key: deadline|GetStorageProfileForQueue|4xx->4xx|$.reason
Issue-Key: deadline|GetStorageProfileForQueue|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: deadline|GetStorageProfileForQueue|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636

# deadline queue membership and storage-profile checks accept invalid requests

> _Note: this issue was identified against the code base at commit `ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateMemberToQueue

## Description
Three causes, all in deadline's queue-scoped precondition checks: a membership write that must be refused is accepted, the accepted phantom member is then served by the read path, and a queue/storage-profile association check reports the wrong error class. This bundle has 3 causes and all 3 must be closed.

Cause 1 of 3: AssociateMemberToQueue accepts a principal from an identity store that does not exist.
AWS: Smithy: AssociateMemberToQueue (PUT /2023-10-12/farms/{farmId}/queues/{queueId}/members/{principalId}) requires identityStoreId (@pattern ^d-[0-9a-f]{10}$|^[0-9a-f]{8}-...$), principalId, principalType, membershipLevel, and models ResourceNotFoundException (httpError 404) with required members message, resourceId and resourceType. The recorded response for an identity store / principal that cannot be resolved is 404 ResourceNotFoundException with the fixed message text "Principal ID or Identity Store ID not found." (no variable parts), resourceType set to the principal kind named by the request (recorded: "USER"), and resourceId set to the principalId taken from the request URI. x-amzn-errortype is present and names the exception.
Emulator: returns 200 with an empty JSON body ({}) and records the association — expected 404, got 200; the body is empty_body against the expected error document and x-amzn-errortype is missing entirely.
Why: a client that provisions queue permissions believes an authorization grant for a principal/identity store that does not exist succeeded. On AWS the call fails and the client retries or reports a configuration error; against the emulator it proceeds, so permission-provisioning code is never exercised on its error path and the queue's member list silently disagrees with the real service.
Fix: the AssociateMemberToQueue handler's validation — resolve identityStoreId and principalId against stored identity-store state before mutating queue membership, and serialize ResourceNotFoundException (404, x-amzn-errortype, message/resourceType/resourceId) when resolution fails.
Traces: deadline-queue-member-association-refused-for-an-unknown-identity-store#task#4 (representative), and #task#5 in the same cluster.

Cause 2 of 3: ListQueueMembers serves the member that the refused association should never have created.
AWS: recorded behavior only — because the association in cause 1 fails with 404, the subsequent ListQueueMembers for that queue returns an empty members list.
Emulator: returns 200 with members[0] present (extra): a member carrying the request's farmId, queueId, principalId, principalType and identityStoreId with the requested membershipLevel, where AWS returns no member at all.
Why: this is the observable consequence of cause 1 on the read path — a client enumerating who may use a queue sees a grant AWS does not have, so least-privilege assertions and membership reconciliation both pass against state that cannot exist on AWS. Closing cause 1 without re-running this step leaves the possibility that the member is persisted before validation runs.
Fix: the AssociateMemberToQueue handler's state mutation must happen only after validation succeeds, so ListQueueMembers' queue-membership state holds nothing for a refused association.
Traces: deadline-queue-member-association-refused-for-an-unknown-identity-store#task#8.

Cause 3 of 3: GetStorageProfileForQueue reports ResourceNotFoundException instead of a validation failure for a storage profile that is not in the queue's allowed list.
AWS: Smithy: GetStorageProfileForQueue (GET /2023-10-12/farms/{farmId}/queues/{queueId}/storage-profiles/{storageProfileId}) models both ValidationException (httpError 400, required members message and reason of type ValidationExceptionReason) and ResourceNotFoundException (httpError 404). The recorded response for a storage profile that exists in the farm but is not among the queue's allowed storage profiles is 400 ValidationException with reason "FIELD_VALIDATION_FAILED" and a message whose fixed text is "Storage profile <storageProfileId> not in allowed list of storage profiles for <queueId> " — the fixed words plus a trailing space, with the storage-profile id and the queue id taken from the request path. The distinction is the requirement: a profile that is absent from the queue's allowed list is a field-validation failure, not a missing resource.
Emulator: returns 404 with x-amzn-errortype "ResourceNotFoundException" and message "Resource of type storage-profile with id <storageProfileId> does not exist.", and omits reason entirely — expected 400, got 404.
Why: a client distinguishes "this profile is not allowed on this queue" (fix the queue's allowed list) from "this profile does not exist" (create it) by status, error code and the reason member. The emulator collapses the first case into the second, so retry/recovery logic keyed on ValidationException with reason FIELD_VALIDATION_FAILED never runs, and a 404 is treated as a retriable/ignorable missing resource.
Fix: the GetStorageProfileForQueue handler's lookup — check the queue's allowed-storage-profile association separately from storage-profile existence and raise ValidationException (400, reason FIELD_VALIDATION_FAILED) for the not-allowed case.
Traces: deadline-queue-allowed-storage-profile-reads#task#7.

Not covered by the open issue "deadline request validation gaps: schema messages, unchecked limits and budget schedules" (20261209T202154Z): that issue carries CreateLimit/UpdateBudget/SearchWorkers/UpdateWorker schema-message gaps and owns their replay keys, not the three causes above, which the replay reports with no owning issue.

## Evidence
Cause 1 — deadline-queue-member-association-refused-for-an-unknown-identity-store#task#4 (AssociateMemberToQueue): expected status 400->no, expected 404 with body {'message': 'Principal ID or Identity Store ID not found.', 'resourceType': 'USER', 'resourceId': '<principalId from request>'} and x-amzn-errortype present; actual status 200, body {} (empty_body), x-amzn-errortype missing. Same cluster: #task#5.
Cause 2 — #task#8 (ListQueueMembers): expected members == [] ; actual members[0] extra = {farmId, queueId, principalId, principalType: GROUP, identityStoreId, membershipLevel: OWNER} echoing the refused request.
Cause 3 — deadline-queue-allowed-storage-profile-reads#task#7 (GetStorageProfileForQueue): expected status 400, message 'Storage profile <spId> not in allowed list of storage profiles for <queueId> ', reason 'FIELD_VALIDATION_FAILED'; actual status 404, x-amzn-errortype 'ResourceNotFoundException', message 'Resource of type storage-profile with id <spId> does not exist.', reason missing.

## Steps to Reproduce
1. Replay fixture deadline-queue-member-association-refused-for-an-unknown-identity-store: at task#4/task#5 call AssociateMemberToQueue on an existing farm/queue with an identityStoreId and principalId that no identity store resolves; observe 200 + {} instead of 404 ResourceNotFoundException. At task#8 call ListQueueMembers on that queue and observe the phantom member instead of an empty list.
2. Replay fixture deadline-queue-allowed-storage-profile-reads: at task#7 call GetStorageProfileForQueue for a storage profile that is not in the queue's allowed storage-profile list; observe 404 ResourceNotFoundException instead of 400 ValidationException with reason FIELD_VALIDATION_FAILED.
