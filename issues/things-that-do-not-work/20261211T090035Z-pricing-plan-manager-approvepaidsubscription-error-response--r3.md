Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 6d3d0e4ee7a7fa1477516a9bd616c15e7fb8596b

# An If-Match that is not the subscription's current ETag is answered 400 ValidationException, the one trigger the modelled 409 ConflictException documents

_Filed: 2026-12-11T09:00:35Z_
_Operation: ApprovePaidSubscription | Class: error-response_

> _Note: this issue was identified against the code base at commit `6d3d0e4ee7a7fa1477516a9bd616c15e7fb8596b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every mutating operation of this service carries a `@required` `ifMatch` header and resolves its subscription through the one shared mapping `ComAmazonawsPricingplanmanagerAwspricingplanmanagerState::resolve_for_mutation` + `PreconditionFailure::into_operation_error` (src/state.rs). That mapping answers an `If-Match` that does not equal the record's current eTag with the modelled `ValidationException` (HTTP 400) and reserves the modelled `ConflictException` (HTTP 409) for a request refused by a change already pending on the record.

The model says the opposite about which class an ETag mismatch is: `ConflictException`'s own documentation names that exact trigger — "This typically occurs when the `ETag` value in the `If-Match` header does not match the current version of the subscription. Retrieve the latest version and retry." That sentence IS the documented error trigger, and the handler path does the reverse of it.

The divergence is not cosmetic wording: the status code changes (400 vs 409), the error code a client branches on changes (`ValidationException` vs `ConflictException`), and the response SHAPE changes — `ConflictException$resourceId` is `@required` and would name the subscription, while the answer the crate gives deliberately sets `resource_id: None` (src/state.rs:618). A client written against the model retries on 409/`ConflictException` after re-reading the ETag, and this emulator never sends it that signal for the one case the model documents it for.

All six `If-Match`-bearing operations are affected through the single shared mapping: ApprovePaidSubscription, AssociateResourcesToSubscription, CancelSubscription, CancelSubscriptionChange, DisassociateResourcesFromSubscription and UpdateSubscription. (Note that the two operations that take no `If-Match`, GetSubscription and ListSubscriptions, are also the only two whose `errors` list omits `ConflictException` — see OPERATIONS.md:73 and :81 against :30, :37, :44, :51, :65, :88.)

## Evidence

MODEL (the documented trigger), `smithy_query(query="shape", shape="ConflictException")`:
  "httpError": 409, doc: "<p>The request conflicts with the current state of the resource. This typically occurs when the <code>ETag</code> value in the <code>If-Match</code> header does not match the current version of the subscription. Retrieve the latest version and retry.</p>"

CODE (does the opposite):
- services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state.rs:746-748 —
      `if record.etag() != if_match {`
      `    return Err(PreconditionFailure::ETagMismatch);`
      `}`
- services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state.rs:547 —
      `Self::ETagMismatch => validation(stale_etag(if_match)),`
- services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state.rs:615-619 —
      `pub fn stale_etag(if_match: &str) -> ValidationException {`
      `    ValidationException {`
      `        message: format!("Invalid or outdated ETag '{if_match}': retrieve current ETag and retry."),`
      `        resource_id: None,`
  and `ValidationException` carries `"httpError": 400` (`smithy_query(query="shape", shape="ValidationException")`).
- The handlers that reach it name only their own two constructors, e.g. src/ops/approve_paid_subscription.rs:198-207 (`store.resolve_for_mutation(&arn, &if_match).map_err(|failure| failure.into_operation_error(&arn, &if_match, ApprovePaidSubscriptionErrorModeled::ResourceNotFoundException, ApprovePaidSubscriptionErrorModeled::ValidationException))?`), and identically src/ops/cancel_subscription.rs:205-214, src/ops/cancel_subscription_change.rs:204-213, src/ops/update_subscription.rs:211-220, src/ops/disassociate_resources_from_subscription.rs:233-242, src/ops/associate_resources_to_subscription.rs:324-339.

THE CRATE'S OWN STATED REASON, which the model sentence contradicts — src/state.rs:603-614:
      "/// An `If-Match` value the service issued for no current version of the record is a value
       /// the caller must correct, so it is the modelled `ValidationException` (HTTP 400 …),
       /// not the conflict class: the conflict is reserved for a request that carries the record's
       /// current version and is refused by the record's own state"

TEST COVERAGE that pins today's 400 (so the fix has to move these expectations):
- tests/all/subscription_refusal_surface.rs:20-24 — rule 3: "An `If-Match` that is not the subscription's current entity tag is a value the caller must correct: HTTP 400 `ValidationException` with `Invalid or outdated ETag '<tag>': retrieve current ETag and retry.`"
- tests/all/precondition_failure_is_one_mapping.rs:12-15 — "a tag that is not the record's current version is HTTP 400 `ValidationException`"
- tests/all/a_lost_version_is_the_validation_class.rs:118-130 and :279-291 — assert `(400, Some("ValidationException"))` for a rejected tag; tests/all/a_lost_version_is_the_conflict_class.rs:3-7 is the tombstone of the suite that previously pinned the conflict class.

The already-FIXED bootstrap issue for this service asked for the modelled class, so this is a regression away from it, not a reversal of it — 20261021T212814Z-bootstrap-service-com-amazonaws-pricingplanmanager-awspricingplanmanager.md: "Must verify `ifMatch` against the stored eTag and return `ConflictException` (HTTP 409) on mismatch" and "`ifMatch` not equal to the current eTag → `ConflictException` (409)".

(The sibling arm of the same mapping is correct and is not part of this finding: `Self::NotFound => not_found(subscription_not_found(arn))` at src/state.rs:546 matches `ResourceNotFoundException`'s own doc.)

## Steps to Reproduce

1. POST /v1/CreateSubscription with {"planFamily":"CloudFront","planTier":"BUSINESS","resourceArns":[<one cloudfront distribution ARN>,<one wafv2 webacl ARN>],"approvalMode":"MANUAL"} — note the returned subscription `arn` and the `ETag` response header (e.g. "1").
2. POST /v1/ApprovePaidSubscription with {"arn":"<arn>"} and `If-Match: 0` (a tag this service issued for no version of the record).
3. Observe the answer: HTTP 400, error code `ValidationException`, message "Invalid or outdated ETag '0': retrieve current ETag and retry.", no `resourceId`.
4. Expected per the model's documented trigger: HTTP 409 `ConflictException` ("This typically occurs when the ETag value in the If-Match header does not match the current version of the subscription") with its `@required` `resourceId` naming the subscription.
5. Repeat with any other If-Match-bearing operation — UpdateSubscription ({"arn":"<arn>","planTier":"PRO"}), CancelSubscription, CancelSubscriptionChange, AssociateResourcesToSubscription, DisassociateResourcesFromSubscription — and a stale/unissued If-Match: every one answers 400 ValidationException through the same shared mapping.
