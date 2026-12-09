Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.delete-connection-function-in-use-by-distribution-rejected cloudfront.realtime-log-config-list-deleted-marker-rejected cloudfront.update-continuous-deployment-policy-invalid-updates-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.delete-connection-function-in-use-by-distribution-rejected|run#18|AssertionError|assert message == _IN_USE_MESSAGE, f"in-use refusal message was {message!r}"
Issue-Key: cloudfront.realtime-log-config-list-deleted-marker-rejected|run#30|AssertionError|assert code == "InvalidArgument", (
Issue-Key: cloudfront.update-continuous-deployment-policy-invalid-updates-rejected|run#38|AssertionError|assert got["weight"] == (
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# cloudfront: 4 net-new refusal-fidelity causes — the in-use connection-function delete, a dead ListRealtimeLogConfigs Marker, and two UpdateContinuousDeploymentPolicy refusal messages

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnectionFunction

## Description
Four net-new root causes in the CloudFront control plane's refusal path, all surfaced by the behavioral replay. Each is listed with its own failing check ids; a fixer must close ALL FOUR before submitting.

Failing checks clustered here: cloudfront.delete-connection-function-in-use-by-distribution-rejected, cloudfront.realtime-log-config-list-deleted-marker-rejected, cloudfront.update-continuous-deployment-policy-invalid-updates-rejected. None of these was marked ALREADY FILED or OWNED by the replay. Related but NOT covering: open issue 20261209T101102Z-cloudfront-continuous-deployment-policy-loses-its-traffic-configuration.md is a WIRE issue about the policy's traffic configuration not round-tripping (Causes 3-4 below are about the refusal MESSAGES of UpdateContinuousDeploymentPolicy, and this emulator does enforce the weight ceiling); open issue 20261209T101102Z-cloudfront-connection-function-size-refusal-test-output-and.md covers connection-function SIZE/test refusals, not the in-use delete refusal of Cause 1.

Cause 1 of 4: DeleteConnectionFunction's in-use refusal carries the generic CannotDeleteEntityWhileInUse sentence instead of the connection-function wording.
AWS:      Smithy: DeleteConnectionFunction = DELETE /2020-05-31/connection-function/{Id} (success 204), Id @httpLabel @required @length(1,64), IfMatch @httpHeader('If-Match') @required; modeled errors include CannotDeleteEntityWhileInUse @errorKind client @httpError 409. The message text is recorded behavior only: when the function is still referenced by a distribution's ConnectionFunctionAssociation, AWS answers 409 CannotDeleteEntityWhileInUse with "The specified connection function is currently associated with a distribution. You must disassociate the connection function before you can delete it." — that string is entirely FIXED text naming the entity class and the remedy; it carries no value from the request or from state.
Emulator: the status and code are right (409 CannotDeleteEntityWhileInUse) but the message is 'The entity cannot be deleted while it is in use.' — i.e. the Smithy shape's own documentation sentence for the error CLASS reused verbatim as the per-operation message, with no mention of the connection function or of disassociating it.
Why:      a client (or console/CLI surface) that relays the refusal to an operator is told only that "the entity" is in use, with no indication that the blocker is a distribution association and no instruction to disassociate first; automation that matches CloudFront's documented message text to decide whether to go disassociate-then-retry never matches and treats the 409 as unknown.
Fix:      DeleteConnectionFunction's handler/validation in the CloudFront service — the in-use precondition must construct the connection-function-specific CannotDeleteEntityWhileInUse message rather than defaulting to the error class's generic text.
Traces:   cloudfront.delete-connection-function-in-use-by-distribution-rejected.

Cause 2 of 4: ListRealtimeLogConfigs answers a Marker naming a just-deleted configuration with 404 NoSuchRealtimeLogConfig instead of 400 InvalidArgument.
AWS:      Smithy: ListRealtimeLogConfigs = GET /2020-05-31/realtime-log-config with MaxItems and Marker as @httpQuery; its modeled errors are AccessDenied (403), InvalidArgument (400) and NoSuchRealtimeLogConfig (404). A Marker is a pagination ARGUMENT, not a resource lookup: a Marker that no longer names a live configuration is refused as an invalid argument — HTTP 400, code InvalidArgument, message "The request contains an invalid real-time log marker." (recorded behavior for the wording; the whole sentence is fixed text, with no name or id interpolated). A Marker naming a LIVE configuration is accepted and echoed, continuing the listing after it.
Emulator: the same call is refused with code 'NoSuchRealtimeLogConfig' (the replay's assertion reports "a Marker naming the deleted configuration gave 'NoSuchRealtimeLogConfig', expected InvalidArgument"), i.e. it resolves the marker as a resource and reports the 404 resource-missing class instead of the 400 argument class.
Why:      a client cannot distinguish "my page token is stale, restart the listing" (a 400 argument fault) from "the configuration I asked about is gone" (a 404). Paginators and retry policies branch on exactly that distinction: a 404 NoSuchRealtimeLogConfig propagates as a missing-resource error out of a list call that was never about one resource, aborting inventory walks that would otherwise restart from the first page.
Fix:      the ListRealtimeLogConfigs handler's Marker resolution/validation — an unresolvable marker must raise InvalidArgument (400) with CloudFront's invalid-real-time-log-marker message, not the resource-not-found error of the realtime-log-config state lookup.
Traces:   cloudfront.realtime-log-config-list-deleted-marker-rejected.

Cause 3 of 4: UpdateContinuousDeploymentPolicy's refusal of a Weight above the ceiling is emulator-authored instead of AWS's parameter-maximum sentence.
AWS:      Smithy: UpdateContinuousDeploymentPolicy = PUT /2020-05-31/continuous-deployment-policy/{Id} (200), modeled errors InconsistentQuantities (400), InvalidArgument (400), InvalidIfMatchVersion (400), NoSuchContinuousDeploymentPolicy (404), PreconditionFailed (412), StagingDistributionInUse (409). ContinuousDeploymentSingleWeightConfig.Weight is documented as "The percentage of traffic to send to a staging distribution, expressed as a decimal number between 0 and 0.15." A weight above that ceiling is refused 400 InvalidArgument with the message "The parameter Weight is higher than the maximum allowed value." (recorded behavior for the wording): the sentence is fixed text whose only variable part is the parameter name (Weight); it does NOT echo the submitted value or the limit.
Emulator: 400 InvalidArgument (correct class) with 'An argument is invalid: TrafficConfig.SingleWeightConfig.Weight (0.16) must be a decimal number between 0 and 0.15.' — a generic emulator argument-validation template that prefixes "An argument is invalid: ", interpolates the member path and the submitted value, and restates the documented range. The value 0.16 and the 0.15 limit shown here are this request's/model's numbers filling that template, not part of any AWS message.
Why:      the policy ceiling is the one number a caller tunes on this API, so clients and deployment tools match CloudFront's documented refusal to recognise "weight too high" and clamp or surface it; an emulator-authored sentence is never recognised, so the rollout tooling reports an opaque validation error instead of the actionable one. The 400/InvalidArgument pair being right makes the divergence invisible to status-code-only tests.
Fix:      UpdateContinuousDeploymentPolicy's input validation (shared with CreateContinuousDeploymentPolicy) — the weight-ceiling check must emit CloudFront's parameter-maximum message instead of the generic argument-invalid template.
Traces:   cloudfront.update-continuous-deployment-policy-invalid-updates-rejected.

Cause 4 of 4: the PreconditionFailed message for a stale If-Match on a continuous-deployment policy is worded by this emulator.
AWS:      Smithy: UpdateContinuousDeploymentPolicy models PreconditionFailed @errorKind client @httpError 412 (shape doc: "The precondition in one or more of the request fields evaluated to false."). When IfMatch carries an ETag that is no longer the policy's current version, AWS refuses 412 PreconditionFailed with "The request failed because it didn't meet the preconditions for this operation." (recorded behavior for the wording; fixed text, no ETag or id interpolated).
Emulator: 412 PreconditionFailed (correct class) with "The request failed because it didn't meet the preconditions in one or more request-header fields." — the same opening clause but a different, emulator-authored tail naming request-header fields.
Why:      optimistic-concurrency clients retry on this exact refusal; tooling and tests that assert CloudFront's sentence (or log/diff it) see a message AWS never sends, so a real stale-ETag loop cannot be validated against the emulator.
Fix:      the PreconditionFailed construction behind the If-Match comparison in the continuous-deployment-policy handlers (and wherever that message is shared across CloudFront's If-Match paths).
Traces:   cloudfront.update-continuous-deployment-policy-invalid-updates-rejected — the check collects every refusal into one map and prints it, so this divergence is visible in that map even though the assertion aborted at Cause 3 before reaching the If-Match assertion.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 681/722 passed (94.3%), bootstrap_signal false. Under '### cloudfront': 464/482 (96%), 18 failed — 15 of those are OWNED by open issues; the three below are not, and none is marked ALREADY FILED.

Cause 1 — [mismatch] cloudfront.delete-connection-function-in-use-by-distribution-rejected
  AssertionError: in-use refusal message was 'The entity cannot be deleted while it is in use.'
  The check first asserts (status, code) == (409, 'CannotDeleteEntityWhileInUse') and that assertion PASSES; it then fails on the message.
  Expected: 'The specified connection function is currently associated with a distribution. You must disassociate the connection function before you can delete it.'
  Actual:   'The entity cannot be deleted while it is in use.'  (= the Smithy doc of com.amazonaws.cloudfront#CannotDeleteEntityWhileInUse)

Cause 2 — [mismatch] cloudfront.realtime-log-config-list-deleted-marker-rejected
  AssertionError: a Marker naming the deleted configuration gave 'NoSuchRealtimeLogConfig', expected InvalidArgument
  Positive control in the same check PASSES: ListRealtimeLogConfigs(MaxItems='1', Marker=<live name>) echoes the Marker and returns the next configuration. GetRealtimeLogConfig on the deleted name correctly answers 404 NoSuchRealtimeLogConfig 'The specified real-time log configuration does not exist.'
  Expected for the dead Marker: HTTP 400, code InvalidArgument, message 'The request contains an invalid real-time log marker.'
  Actual: code 'NoSuchRealtimeLogConfig' (the 404 resource class).

Causes 3 and 4 — [mismatch] cloudfront.update-continuous-deployment-policy-invalid-updates-rejected
  AssertionError at the weight assertion; the check's collected refusal map (printed verbatim in the failure detail) is:
    quantity      -> ('InconsistentQuantities', 'The specified quantity of StagingDistributionDnsNames (2) does not match the actual quantity supplied (1).')   [matches AWS]
    weight        -> ('InvalidArgument', 'An argument is invalid: TrafficConfig.SingleWeightConfig.Weight (0.16) must be a decimal number between 0 and 0.15.')
                     expected ('InvalidArgument', 'The parameter Weight is higher than the maximum allowed value.')            <-- Cause 3
    no_if_match   -> ('InvalidIfMatchVersion', 'The If-Match version is missing or not valid for the resource.')                [matches AWS]
    stale_if_match-> ('PreconditionFailed', "The request failed because it didn't meet the preconditions in one or more request-header fields.")
                     expected ('PreconditionFailed', "The request failed because it didn't meet the preconditions for this operation.")   <-- Cause 4
    held_staging  -> ('StagingDistributionInUse', 'One or more staging distributions are associated with another continuous deployment policy in your account.') [matches AWS]
    deleted       -> ('NoSuchContinuousDeploymentPolicy', 'The specified continuous deployment policy does not exist.')         [matches AWS]
  The positive control (an update at the documented ceiling Weight=0.15) is ACCEPTED, and the refused updates correctly leave the stored policy and its ETag unchanged — only the two messages above diverge.

Model facts used: Smithy com-amazonaws-cloudfront-cloudfront2020-05-31 — DeleteConnectionFunction (DELETE /2020-05-31/connection-function/{Id}, 204; CannotDeleteEntityWhileInUse httpError 409); ListRealtimeLogConfigs (GET /2020-05-31/realtime-log-config; errors InvalidArgument 400, NoSuchRealtimeLogConfig 404); UpdateContinuousDeploymentPolicy (PUT /2020-05-31/continuous-deployment-policy/{Id}, 200; errors InconsistentQuantities/InvalidArgument/InvalidIfMatchVersion 400, NoSuchContinuousDeploymentPolicy 404, PreconditionFailed 412, StagingDistributionInUse 409); ContinuousDeploymentSingleWeightConfig.Weight doc 'expressed as a decimal number between 0 and 0.15'.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.

Cause 1:
2. CreateConnectionFunction(Name=<name>, ConnectionFunctionConfig={Comment, Runtime='cloudfront-js-2.0'}, ConnectionFunctionCode=<handler>), PublishConnectionFunction, then read its ETag with DescribeConnectionFunction.
3. CreateDistributionWithTags for a disabled custom-origin distribution whose DistributionConfig carries ConnectionFunctionAssociation={'Id': <function id>}.
4. DELETE /2020-05-31/connection-function/<function id> with that If-Match. Observed: 409 CannotDeleteEntityWhileInUse with 'The entity cannot be deleted while it is in use.'. Expected: the same status/code with 'The specified connection function is currently associated with a distribution. You must disassociate the connection function before you can delete it.'

Cause 2:
5. Create an IAM role trusted by cloudfront.amazonaws.com, an ACTIVE Kinesis stream, and TWO real-time log configurations (<base>-a-kept, <base>-b-dropped) pointing at them.
6. GET /2020-05-31/realtime-log-config?MaxItems=1&Marker=<base>-a-kept — accepted, echoes the Marker and lists <base>-b-dropped (control).
7. DeleteRealtimeLogConfig(Name=<base>-b-dropped), then GET /2020-05-31/realtime-log-config?MaxItems=1&Marker=<base>-b-dropped. Observed: NoSuchRealtimeLogConfig. Expected: HTTP 400 InvalidArgument 'The request contains an invalid real-time log marker.'

Causes 3 and 4:
8. Create two distributions (so two staging DNS names exist), a holding continuous-deployment policy over one of them, and a policy under test over the other with TrafficConfig={'Type':'SingleWeight','SingleWeightConfig':{'Weight':0.1}}.
9. UpdateContinuousDeploymentPolicy with Weight=0.15 (accepted, note the new ETag), then with Weight=0.16 and that current ETag. Observed: 400 InvalidArgument 'An argument is invalid: TrafficConfig.SingleWeightConfig.Weight (0.16) must be a decimal number between 0 and 0.15.'. Expected: 400 InvalidArgument 'The parameter Weight is higher than the maximum allowed value.'
10. UpdateContinuousDeploymentPolicy again with IfMatch set to the SUPERSEDED (create-time) ETag. Observed: 412 PreconditionFailed "...didn't meet the preconditions in one or more request-header fields.". Expected: 412 PreconditionFailed "The request failed because it didn't meet the preconditions for this operation."
11. Re-replay cloudfront.delete-connection-function-in-use-by-distribution-rejected, cloudfront.realtime-log-config-list-deleted-marker-rejected and cloudfront.update-continuous-deployment-policy-invalid-updates-rejected to confirm all four causes are closed.
