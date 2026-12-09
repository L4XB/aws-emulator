Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-anycast-ip-list-update-address-type-enum-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-anycast-ip-list-update-address-type-enum-edge cloudfront-connection-function-publish-id-length-edge cloudfront-update-distribution-tenant-on-domain-takeover-outside-enum kvs-update-if-match-empty-and-absent-refused cloudfront-staging-copy-and-realtime-log-listing cloudfront-traffic-policy-weight-to-header-round-trip
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|UpdateAnycastIpList|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|UpdateAnycastIpList|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|UpdateAnycastIpList|4xx->4xx|status
Issue-Key: cloudfront|PublishConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|PublishConnectionFunction|4xx->4xx|status
Issue-Key: cloudfront|UpdateDistributionTenant|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|UpdateDistributionTenant|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|UpdateDistributionTenant|4xx->4xx|status
Issue-Key: cloudfront|CopyDistribution|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CopyDistribution|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CopyDistribution|4xx->4xx|status
Issue-Key: cloudfront|DeleteContinuousDeploymentPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|DeleteContinuousDeploymentPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|DeleteContinuousDeploymentPolicy|4xx->4xx|status
Issue-Related: 20261209T101102Z-cloudfront-constraint-violations-answer-validationexception-with-an-anchored.md
Issue-Related: 20261209T101102Z-cloudfront-path-parameter-refusals-answer-the-wrong-error.md
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront If-Match preconditions map to the wrong status and error code

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAnycastIpList

## Description
CloudFront's conditional-write contract has a fixed order and a fixed split: an If-Match header that is absent or not a well-formed version is refused FIRST, as 400 `InvalidIfMatchVersion`; an If-Match that is well-formed but stale is refused as 412 `PreconditionFailed`. The emulator gets both halves wrong in different operations — it checks resource existence before the If-Match (answering 404), it swaps the two codes, and on one operation it loses the header check entirely. 6 net-new causes.

AWS message templates: `InvalidIfMatchVersion` -> 400, fixed text `The If-Match version is missing or not valid for the resource.` `PreconditionFailed` -> 412, fixed text `The request failed because it didn't meet the preconditions in one or more request-header fields.` for the resource-level form, and `The request failed because it didn't meet the preconditions for this operation.` for the operation-level form AWS uses on DeleteContinuousDeploymentPolicy. Neither carries a variable part.

Cause 1 of 6: UpdateAnycastIpList with a missing/invalid If-Match.
AWS: 400 `InvalidIfMatchVersion`, `The If-Match version is missing or not valid for the resource.` Smithy: `UpdateAnycastIpList.IfMatch` is a required httpHeader; the op models `InvalidIfMatchVersion` (400), `PreconditionFailed` (412) and `EntityNotFound` (404), and the recording shows the header check runs before the lookup.
Emulator: 404 `EntityNotFound`, `The specified Anycast IP list does not exist`.
Why: a client that must distinguish "re-read the ETag and retry" from "the resource is gone" takes the wrong branch and abandons a live resource.
Fix: the operation's precondition handling — validate `If-Match` before the state lookup.
Traces: cloudfront-anycast-ip-list-update-address-type-enum-edge#task#1.

Cause 2 of 6: PublishConnectionFunction with a missing/invalid If-Match.
AWS: 400 `InvalidIfMatchVersion`, same fixed sentence.
Emulator: 404 `EntityNotFound`, `The specified connection function does not exist.`
Fix/Why: as Cause 1.
Traces: cloudfront-connection-function-publish-id-length-edge#task#2.

Cause 3 of 6: UpdateDistributionTenant with a missing/invalid If-Match.
AWS: 400 `InvalidIfMatchVersion`, same fixed sentence. Smithy: `IfMatch` required httpHeader; `InvalidIfMatchVersion` (400) modeled.
Emulator: 404 `EntityNotFound`, `The specified distribution tenant doesn't exist.`
Traces: cloudfront-update-distribution-tenant-on-domain-takeover-outside-enum#task#3.

Cause 4 of 6: UpdateKeyValueStore with the If-Match header absent altogether.
AWS: 400 with `Error.Code` = `MalformedXML` and message `1 validation error detected: Value null at 'ifMatch' failed to satisfy constraint: Member must not be null` — fixed text with the member name (`ifMatch`) as its only variable part. Smithy: `UpdateKeyValueStore.IfMatch` is a REQUIRED httpHeader, so the missing-required-member refusal is what AWS reports.
Emulator: 404 with `Error.Code` = `InvalidAction` and NO `Error.Message` element at all.
Why: the request is rejected as an unknown action, so an SDK sees neither the missing-header diagnosis nor any message to log.
Fix: UpdateKeyValueStore's routing/required-member validation — a request missing `If-Match` must still route to the operation and be refused as a missing required member.
Traces: kvs-update-if-match-empty-and-absent-refused#task#4.

Cause 5 of 6: CopyDistribution with an invalid If-Match.
AWS: 400 `InvalidIfMatchVersion`, `The If-Match version is missing or not valid for the resource.` Smithy: CopyDistribution models `InvalidIfMatchVersion` (400) and `PreconditionFailed` (412); its `IfMatch` is an optional httpHeader.
Emulator: 412 `PreconditionFailed`, `The request failed because it didn't meet the preconditions in one or more request-header fields.`
Why: the emulator reports a stale-version conflict for a malformed version, so a client loops re-reading an ETag that was never the problem.
Fix: CopyDistribution's precondition handling — separate "not a valid version" (400) from "valid but stale" (412).
Traces: cloudfront-staging-copy-and-realtime-log-listing#task#10.

Cause 6 of 6: DeleteContinuousDeploymentPolicy with a stale If-Match.
AWS: 412 `PreconditionFailed`, `The request failed because it didn't meet the preconditions for this operation.` Smithy: DeleteContinuousDeploymentPolicy models `PreconditionFailed` (412) and `InvalidIfMatchVersion` (400).
Emulator: 400 `InvalidIfMatchVersion`, `The If-Match version is missing or not valid for the resource.` — the mirror image of Cause 5.
Why: a stale-ETag delete is reported as a client-format error, so the retry-after-re-read path is never taken.
Fix: DeleteContinuousDeploymentPolicy's precondition handling, including the operation-level wording of the 412 message.
Traces: cloudfront-traffic-policy-weight-to-header-round-trip#task#11.

Related but distinct open issues (they do not cover these steps): 20261202T020006Z-cloudfront-reopens-deletepublickey-refuses-a-current-etag-delete.md and 20261208T123625Z-cloudfront-pricing-plan-manager-wafv2-cancelsubscription-with-a-stale-if-match-is-refused.md.

## Evidence
Replay of simparity-wire-aws-v1 (expected -> actual):
- cloudfront-anycast-ip-list-update-address-type-enum-edge#task#1: 400 -> 404; 'InvalidIfMatchVersion' -> 'EntityNotFound'; 'The If-Match version is missing or not valid for the resource.' -> 'The specified Anycast IP list does not exist'.
- cloudfront-connection-function-publish-id-length-edge#task#2: 400 -> 404; 'InvalidIfMatchVersion' -> 'EntityNotFound'.
- cloudfront-update-distribution-tenant-on-domain-takeover-outside-enum#task#3: 400 -> 404; 'InvalidIfMatchVersion' -> 'EntityNotFound'.
- kvs-update-if-match-empty-and-absent-refused#task#4: 400 -> 404; 'MalformedXML' -> 'InvalidAction'; Error.Message "1 validation error detected: Value null at 'ifMatch' failed to satisfy constraint: Member must not be null" -> absent.
- cloudfront-staging-copy-and-realtime-log-listing#task#10: 400 -> 412; 'InvalidIfMatchVersion' -> 'PreconditionFailed'.
- cloudfront-traffic-policy-weight-to-header-round-trip#task#11: 412 -> 400; 'PreconditionFailed' -> 'InvalidIfMatchVersion'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. PUT /2020-05-31/anycast-ip-list/{Id} with an invalid If-Match against an existing list: emulator 404 EntityNotFound, AWS 400 InvalidIfMatchVersion.
3. PUT /2020-05-31/key-value-store/{Name} with no If-Match header: emulator 404 InvalidAction with no message, AWS 400 MalformedXML naming 'ifMatch'.
4. POST /2020-05-31/distribution/{Id}/copy with a malformed If-Match: emulator 412, AWS 400.
5. DELETE /2020-05-31/continuous-deployment-policy/{Id} with a stale (but well-formed) If-Match: emulator 400, AWS 412.
6. Re-replay the fixture steps under Traces.
