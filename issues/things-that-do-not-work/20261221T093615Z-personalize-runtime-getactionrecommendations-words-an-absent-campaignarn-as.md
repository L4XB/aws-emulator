Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-runtime-action-recommendations-validation-errors
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-runtime-action-recommendations-validation-errors
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Key: personalize-runtime|GetActionRecommendations|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: c804ae4d2ee9048498ec187be2481963ee9af52b

# personalize-runtime GetActionRecommendations words an absent campaignArn as a required-member constraint violation instead of AWS's invalid-ARN sentence

> _Note: this issue was identified against the code base at commit `c804ae4d2ee9048498ec187be2481963ee9af52b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetActionRecommendations

## Description
Cause 1 of 1: GetActionRecommendations refuses a request that omits campaignArn with the framework's generic missing-required-member constraint clause instead of the kind-qualified invalid-ARN sentence AWS states for that case. The HTTP status (400) and the error code (InvalidInputException) are already correct; the message is the only observable that diverges.

AWS: Smithy com.amazonaws.personalizeruntime#GetActionRecommendations (services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json) — input members are campaignArn (target Arn, @length 0..256, @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$), userId, numResults, filterArn, filterValues; NONE of them carries @required, so the SDK/client boundary does not refuse an omitted campaignArn and the request reaches the service. The operation models exactly two errors: InvalidInputException (httpError 400) and ResourceNotFoundException (httpError 404). The model does not state the refusal text for an absent member, so for the wording this is recorded behavior only: the recorded response is HTTP 400, code InvalidInputException, message "The given campaign ARN is invalid: null" — i.e. AWS funnels the absent member through the SAME invalid-ARN sentence it uses for a value that is not a complete campaign reference. Fixed text of that message: "The given " + <resource kind of the ARN member, here `campaign`> + " ARN is invalid: " + <the value the request supplied>. The only variable part is that trailing value, taken from the request; when the member was omitted it renders as the literal `null`. No per-run value (id, name, timestamp, request id) appears anywhere in the message, so the whole template is a requirement.

Emulator: HTTP 400 with the correct code InvalidInputException, but message "Value at 'campaignArn' failed to satisfy constraint: Member must not be null" — the required-member constraint dialect keyed on the member path, which never appears for this member on real AWS because the model does not mark campaignArn @required. Replay reports $.message: value_mismatch (expected 'The given campaign ARN is invalid: null', got "Value at 'campaignArn' failed to satisfy constraint: Member must not be null").

Why: the message is the only thing separating the refusal classes on this data plane — an invalid/absent campaign reference, an unresolvable-but-well-formed campaign reference ("<arn> does not exist or is not active yet.") and the other input complaints all share HTTP 400 and InvalidInputException. A caller, integration test or log pipeline that matches AWS's "The given campaign ARN is invalid: ..." text to classify a bad campaign reference sees a constraint-violation sentence it will never see against AWS, and because the model marks nothing @required the SDK never told the caller the member was missing either, so it has no other signal to key on.

Fix: the absent-campaignArn branch of the GetActionRecommendations handler's input validation — route a campaignArn the request did not supply through the same kind-qualified invalid-ARN wording the handler already selects for a malformed campaign reference, rendering the absent value as `null`, instead of through the missing-required-member constraint path. The HTTP 400 / InvalidInputException channel must stay unchanged, and the unresolvable-reference branch ("<campaignArn> does not exist or is not active yet.") must remain a distinct message after the change.

Related but NOT covering this: the open issue 20261220T215410Z-personalize-runtime-getactionrecommendations-refuses-an-omitted-campaignarn-with.md describes the same defect from the BEHAVIORAL corpus (simparity-behavioral-aws-v1, check personalize-runtime.get-action-recommendations-missing-campaign-rejected). It does not carry this wire fixture's replay key, so replaying it would not exercise this step; this issue is filed to bind the wire fixture step to the fix.

Traces: personalize-runtime-action-recommendations-validation-errors#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (25 steps, 24 passed, 1 mismatched, score 96%).

[mismatch] fixture personalize-runtime-action-recommendations-validation-errors, step task#1
  service: personalize-runtime, operation: GetActionRecommendations
  divergence_key: service=personalize-runtime|GetActionRecommendations|status=400->400|keys=$.message
  expected_status: 400, actual_status: 400
  detail: $.message: value_mismatch (expected 'The given campaign ARN is invalid: null', got "Value at 'campaignArn' failed to satisfy constraint: Member must not be null")
  affected (1): personalize-runtime-action-recommendations-validation-errors#task#1
  stub_path: (none) — the operation is implemented; owned_by: (none) — no open issue carries this replay key.

Expected (recorded AWS): HTTP 400, code InvalidInputException, message "The given campaign ARN is invalid: null".
Actual (emulator): HTTP 400, code InvalidInputException, message "Value at 'campaignArn' failed to satisfy constraint: Member must not be null".

Message anatomy: fixed text "The given campaign ARN is invalid: " (with `campaign` being the resource kind of the ARN member); variable part is the value the request supplied for campaignArn, rendered as the literal `null` when the member is omitted. Nothing in the message is per-run.

Model check (smithy_query, query=operation, model_path=services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json): GetActionRecommendations input {campaignArn: Arn @length 0..256 @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$, userId, numResults, filterArn, filterValues} — no @required on any member; errors InvalidInputException (400), ResourceNotFoundException (404); http POST /action-recommendations, success code 200.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay the wire fixture personalize-runtime-action-recommendations-validation-errors, step task#1 — or, equivalently, POST to the personalize-runtime endpoint /action-recommendations with a body supplying userId only and NO campaignArn (boto3: rt.get_action_recommendations(userId="user-<anything>"); botocore sends the request because campaignArn carries no @required trait).
3. Observe the response: HTTP 400 with Error.Code "InvalidInputException" (correct) and Error.Message "Value at 'campaignArn' failed to satisfy constraint: Member must not be null".
   Expected: HTTP 400, Error.Code "InvalidInputException", Error.Message "The given campaign ARN is invalid: null".
4. Regression control that must keep working after the fix: call GetActionRecommendations with a well-formed campaignArn naming no existing campaign and confirm it still answers HTTP 400 / InvalidInputException with the distinct message "<that campaignArn> does not exist or is not active yet." — the absent-member refusal and the unresolvable-reference refusal must remain different messages.
5. Re-replay personalize-runtime-action-recommendations-validation-errors#task#1 to confirm the fix.
