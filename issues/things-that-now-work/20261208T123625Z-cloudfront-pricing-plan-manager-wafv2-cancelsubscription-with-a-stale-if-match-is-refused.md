Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active
Issue-Key: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active|run#10|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code}: {message!r}"
Issue-Commit: 998b08cce78e1b5dc0230333f2630e546a06dd13

# CancelSubscription with a stale If-Match is refused as ConflictException instead of ValidationException, with a different message

> _Note: this issue was identified against the code base at commit `998b08cce78e1b5dc0230333f2630e546a06dd13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSubscription

## Description
Cause 1 of 1: the stale-ETag refusal of pricing-plan-manager CancelSubscription uses the wrong error class and the wrong message. Failing check: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active.

AWS: Smithy (com.amazonaws.pricingplanmanager) models CancelSubscription with a required `ifMatch` bound to the If-Match header and models BOTH ValidationException (httpError 400) and ConflictException (httpError 409) among its errors, so the model alone does not pick one. The recording resolves it: an If-Match value that is not the subscription's current ETag is refused as ValidationException (HTTP 400) with the message `Invalid or outdated ETag '<ifMatch>': retrieve current ETag and retry.` Fixed text: "Invalid or outdated ETag '" ... "': retrieve current ETag and retry."; the only variable part is the rejected If-Match value taken verbatim from the request (the recording's `2-stale` is one request's value, not part of the template). The refusal leaves state untouched: GetSubscription still reports status ACTIVE, carries no scheduledChange, and returns the same eTag; the current ETag then cancels normally.

Emulator: the same call is refused as ConflictException (409 per the model's httpError) with the message "The ETag value '2-stale' in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry." The check fails on `assert code == "ValidationException"` -> "AssertionError: expected ValidationException, got ConflictException". Both the error code and the message text diverge; the run stops at the code assertion, so the subsequent state assertions (status stays ACTIVE, no scheduledChange, eTag unchanged, then a successful cancel with the current ETag) were never graded here.

Why: ConflictException and ValidationException are different classes to every SDK. Code that branches on ValidationException to re-read the subscription and retry the cancel with a fresh ETag never takes that branch against the emulator; retry middleware and error-handling policies keyed on ConflictException (often treated as retryable/transient) will loop or surface the wrong failure. Clients that match the documented message text to distinguish a stale ETag from a genuine state conflict also break.

Fix: the CancelSubscription handler's If-Match/ETag precondition validation in the pricing-plan-manager crate — the stale-ETag branch must raise ValidationException (400) with AWS's wording, and ConflictException must be reserved for an actual conflicting subscription state. Sibling mutators that take ifMatch (UpdateSubscription, CancelSubscriptionChange, ApprovePaidSubscription, resource association/disassociation) should be checked for the same mapping; the open issues 20261208T010120Z-pricing-plan-manager-cancelsubscriptionchange-wrong-behavior.md and 20261208T010120Z-pricing-plan-manager-approvepaidsubscription-validation.md concern other defects in those mutators and do not cover this error-class mapping.

Traces: cloudfront__pricing-plan-manager__wafv2.stale-etag-cancel-rejected-subscription-stays-active (an ACTIVE FREE CloudFront subscription cancelled with its ETag plus a suffix).

## Evidence
Expected (AWS, recorded): CancelSubscription(arn=<subscription arn>, ifMatch=<not the current ETag>) -> HTTP 400, Error.Code "ValidationException", Error.Message "Invalid or outdated ETag '<the rejected ifMatch value>': retrieve current ETag and retry." and the subscription unchanged (GetSubscription: status ACTIVE, no scheduledChange, same eTag).
Actual (emulator): Error.Code "ConflictException" (modelled httpError 409), Error.Message "The ETag value '2-stale' in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."
Check output: File "check_cloudfront__pricing_plan_manager__wafv2_stale_etag_cancel_rejected_subscription_stays_active.py", line 266, in run / assert code == "ValidationException" / AssertionError: expected ValidationException, got ConflictException: "The ETag value '2-stale' in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."

## Steps to Reproduce
1. CreateDistribution (disabled, one custom origin, Managed-CachingDisabled cache policy) and wait for Deployed; CreateWebAcl in wafv2 with Scope=CLOUDFRONT in us-east-1; attach the web ACL via UpdateDistribution and wait for Deployed.
2. pricing-plan-manager (us-east-1): CreateSubscription(planFamily="CloudFront", planTier="FREE", resourceArns=[distribution arn, web ACL arn]) and poll GetSubscription until status ACTIVE; note its eTag E.
3. Call CancelSubscription(arn=<subscription arn>, ifMatch=E + "-stale").
4. Observe the error: AWS returns 400 ValidationException with "Invalid or outdated ETag '<that value>': retrieve current ETag and retry."; the emulator returns ConflictException with its own "does not match the current version of the subscription" message.
5. Then GetSubscription must still report status ACTIVE, no scheduledChange and eTag E, and CancelSubscription(arn, ifMatch=E) must succeed.
