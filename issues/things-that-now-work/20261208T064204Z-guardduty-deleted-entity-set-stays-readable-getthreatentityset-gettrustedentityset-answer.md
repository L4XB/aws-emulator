Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-all-set-types-coexist-on-detector
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-all-set-types-coexist-on-detector guardduty-threatentityset-lifecycle-with-metadata guardduty-trusted-entity-set-lifecycle guardduty-trustedentityset-lifecycle-with-metadata
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|status
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|status
Issue-Commit: 46c717889156735fa181dcc9f566bb6e823204f4

# Deleted entity set stays readable: GetThreatEntitySet/GetTrustedEntitySet answer 200 instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `46c717889156735fa181dcc9f566bb6e823204f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetThreatEntitySet

## Description
Both of a GuardDuty detector's entity-set families keep a DELETED set readable on its own id, so a read of an entity set whose Delete* already succeeded answers HTTP 200 with a record instead of refusing the id as a missing resource. Two causes, one per family.

Cause 1 of 2 - GetThreatEntitySet (fixture guardduty-all-set-types-coexist-on-detector, step task#19; also guardduty-threatentityset-lifecycle-with-metadata#task#6).
AWS: recorded behavior only for the error binding - Smithy (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json) binds GetThreatEntitySet to GET /detector/{DetectorId}/threatentityset/{ThreatEntitySetId} with success 200 and lists only BadRequestException (400) and InternalServerErrorException (500); the service models ResourceNotFoundException with httpError 404 and members message/type, and the operation's own handler doc-comment already states that an id resolving to no set is refused with it. The recording shows that once DeleteThreatEntitySet has been accepted for an id, a subsequent GetThreatEntitySet on that id is refused: HTTP 404, error code ResourceNotFoundException (on the awsJson/restJson error channel: body $.__type and $.type = "ResourceNotFoundException" and header x-amzn-errortype: ResourceNotFoundException), message "The specified entity set does not exist." That message is entirely FIXED text for this error class - it names neither the member, the detector nor the id, so nothing in it comes from the request or from state.
Emulator: answers HTTP 200 and serializes a full GetThreatEntitySet response for the deleted id; no error body at all ($.message, $.__type, $.type and x-amzn-errortype are all absent). The handler is correct for an id the detector holds no record for, but the state layer deliberately RETAINS the record after a delete: src/state/entity_sets.rs documents a delete as asynchronous - the record is retained at acceptance, stamped DELETE_PENDING, moved to DELETED after ENTITY_SET_TRANSITION_MILLIS and only removed ENTITY_SET_DELETE_RETENTION_MILLIS (10s) later - so the id keeps resolving and the read keeps succeeding for the whole retention window.
Why: a client that deletes a set and then confirms the deletion by reading the id gets a successful response and concludes the set still exists. Deletion waiters built on the not-found branch (SDK waiters, Terraform/CloudFormation delete-confirmation loops, idempotent teardown scripts) never see their terminal condition and either loop until timeout or report the resource as still present; a caller's not-found error branch never fires.
Fix: the entity-set state layer that models the delete lifecycle - the delete-acceptance/settlement rules for threat entity sets (accept_entity_set_delete / settle_entity_sets and the retention constants in state/entity_sets.rs), not the operation's serializer. A delete must make the id stop resolving for the read, so GetThreatEntitySet reaches its existing ResourceNotFoundException branch in ops/get_threat_entity_set.rs.
Traces: guardduty-all-set-types-coexist-on-detector#task#19, guardduty-threatentityset-lifecycle-with-metadata#task#6.

Cause 2 of 2 - GetTrustedEntitySet (fixture guardduty-all-set-types-coexist-on-detector, step task#21; also guardduty-trusted-entity-set-lifecycle#task#6 and guardduty-trustedentityset-lifecycle-with-metadata#task#6).
AWS: recorded behavior only for the error binding - Smithy binds GetTrustedEntitySet to GET /detector/{DetectorId}/trustedentityset/{TrustedEntitySetId}, success 200, modeled errors BadRequestException (400) and InternalServerErrorException (500); ResourceNotFoundException (404) is the service-modeled missing-resource shape. The recording shows the same refusal after DeleteTrustedEntitySet: HTTP 404, code ResourceNotFoundException ($.__type, $.type and x-amzn-errortype), message "The specified entity set does not exist." - the identical fixed text, with no variable part.
Emulator: answers HTTP 200 with a full GetTrustedEntitySet response for the deleted id and emits no error fields.
Why: same as Cause 1, for the trusted-entity-set family: a deleted trusted entity set reads back as live, so teardown and re-create flows that key on the not-found refusal mis-sequence.
Fix: the same entity-set delete lifecycle in the state layer, for the trusted-set map, so ops/get_trusted_entity_set.rs reaches its ResourceNotFoundException branch.
Traces: guardduty-all-set-types-coexist-on-detector#task#21, guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6.

Note: the only other open guardduty issue (20261201T043114Z-guardduty-getinvestigation-serves-an-emulator-authored-investigation-summary--r2.md) is about GetInvestigation summary text and does not cover these reads.

## Evidence
Cause 1 - GetThreatEntitySet, step guardduty-all-set-types-coexist-on-detector#task#19 (cluster also covers guardduty-threatentityset-lifecycle-with-metadata#task#6):
  Expected: HTTP 404; $.message = "The specified entity set does not exist."; $.__type = "ResourceNotFoundException"; $.type = "ResourceNotFoundException"; header x-amzn-errortype = "ResourceNotFoundException".
  Actual:   HTTP 200; $.message missing; $.__type missing; $.type missing; header x-amzn-errortype missing (a normal GetThreatEntitySet success payload is served instead).

Cause 2 - GetTrustedEntitySet, step guardduty-all-set-types-coexist-on-detector#task#21 (cluster also covers guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6):
  Expected: HTTP 404; $.message = "The specified entity set does not exist."; $.__type = "ResourceNotFoundException"; $.type = "ResourceNotFoundException"; header x-amzn-errortype = "ResourceNotFoundException".
  Actual:   HTTP 200; $.message missing; $.__type missing; $.type missing; header x-amzn-errortype missing.

Source of the retention that keeps the id resolving: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/entity_sets.rs lines 11-27 (delete accepted then carried out by the clock; record RETAINED at acceptance) and lines 77-90 (ENTITY_SET_DELETE_RETENTION_MILLIS = 10_000). The read handlers themselves already have the correct branch: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_threat_entity_set.rs lines 225-235.

## Steps to Reproduce
1. CreateDetector in the request's Region to get a DetectorId.
2. CreateThreatEntitySet (and CreateTrustedEntitySet) under that detector; note the returned ThreatEntitySetId / TrustedEntitySetId.
3. Call DeleteThreatEntitySet (resp. DeleteTrustedEntitySet) for that id and let it succeed.
4. Call GetThreatEntitySet (resp. GetTrustedEntitySet) with the same DetectorId and the deleted id.
   Expected: HTTP 404 with error code ResourceNotFoundException and message "The specified entity set does not exist."
   Actual: HTTP 200 with a full entity-set response and no error fields.
5. Replay the bound fixtures to confirm: guardduty-all-set-types-coexist-on-detector steps task#19 and task#21, guardduty-threatentityset-lifecycle-with-metadata#task#6, guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6.
