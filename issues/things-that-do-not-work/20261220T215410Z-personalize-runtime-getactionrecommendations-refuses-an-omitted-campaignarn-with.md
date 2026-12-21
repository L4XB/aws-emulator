Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize-runtime.get-action-recommendations-missing-campaign-rejected
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Key: personalize-runtime.get-action-recommendations-missing-campaign-rejected|run#5|AssertionError|assert err["Message"] == "The given campaign ARN is invalid: null", (
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 59b9494f869c7cc5021614b30a34b46bcdabd778

# personalize-runtime GetActionRecommendations refuses an omitted campaignArn with a required-member constraint clause instead of AWS's "The given campaign ARN is invalid: null"

> _Note: this issue was identified against the code base at commit `59b9494f869c7cc5021614b30a34b46bcdabd778`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetActionRecommendations

## Description
Cause 1 of 1: GetActionRecommendations answers a request that supplies no campaignArn with the generic missing-required-member constraint clause instead of the invalid-campaign-ARN sentence AWS states for that case. Failing check: personalize-runtime.get-action-recommendations-missing-campaign-rejected.

AWS: Smithy com.amazonaws.personalizeruntime#GetActionRecommendations — campaignArn (target Arn, @length 0..256, @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$) carries NO @required trait, so the client-side boundary never refuses its absence and the request reaches the service; the operation models InvalidInputException (HTTP 400, "Provide a valid value for the field or parameter.") and ResourceNotFoundException (HTTP 404), and campaignArn is documented as "The Amazon Resource Name (ARN) of the campaign to use for getting action recommendations". Unlike GetRecommendations, this operation models no recommenderArn alternative, so there is no other resource reference it could serve from. Recorded behavior: AWS refuses the omitted member through the SAME invalid-campaign-ARN sentence it uses for a value that is no complete campaign reference, with the absent value rendered as the literal `null`: HTTP 400, code InvalidInputException, message "The given campaign ARN is invalid: null". Fixed text of that message: "The given " + <resource kind of the member, here `campaign`> + " ARN is invalid: " + <the value the request sent>; the only variable part is that trailing value, which for an omitted member is the literal `null` (it is not a per-run value — no id, name or timestamp appears in it).

Emulator: HTTP 400 with the right code, InvalidInputException, but the message is "Value at 'campaignArn' failed to satisfy constraint: Member must not be null" — the framework's required-member constraint clause, keyed on the member path, i.e. the dialect the boundary uses for a member the model marks @required. The handler takes this branch deliberately: services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/ops/get_action_recommendations.rs resolves `registry::present(input.campaign_arn.as_deref())` and on None returns absent_campaign_arn(), which is defined as deny(Denied::absent(CAMPAIGN_ARN_PATH)) and routes to Denied::constraint / validation_message::requirement(ViolationKind::MissingRequiredMember) in src/state.rs. The sentence AWS actually states is already implemented one function away, as Denied::invalid_arn(kind, given) -> "The given {kind} ARN is invalid: {given}", and this operation already selects the kind-qualified wording (INVALID_ARN_WORDING = InvalidArnWording::KindQualified); only the absent-value case is routed past it.

Why: the status and error code match, so a client that only switches on InvalidInputException is unaffected, but the message is the sole observable that separates the refusal classes on this plane (the crate's own state.rs documents that invalid-reference and "does not exist or is not active yet" carry the same code and status and differ only in the message). A caller, test or log pipeline that matches AWS's "The given campaign ARN is invalid: ..." text to distinguish a bad/absent campaign reference from a quota, filter or recipe-type complaint sees a constraint-violation sentence that never appears for this member on real AWS — and, because the model does not mark campaignArn @required, a caller cannot have been told by the SDK that the member was missing either, so it has nothing else to key on.

Fix: the GetActionRecommendations handler's absent-campaignArn branch — word the refusal of a campaignArn the request did not supply with the same kind-qualified invalid-ARN sentence the handler already selects for a value that is no complete campaign reference, rendering the absent value as `null`, rather than through the handler-required-member constraint clause. Keep the HTTP 400 / InvalidInputException channel unchanged. Note that the check's second, unreached assertion expects a complete-but-unknown campaign ARN to keep that code and change the message to "<campaignArn> does not exist or is not active yet." (Denied::unresolvable), so the unresolvable branch must stay distinct from the invalid-reference branch after the change.

This is net-new: no open issue names GetActionRecommendations. It is unrelated to the open issue 20261217T043504Z-personalize-runtime-personalize-deletecampaign-is-an-unimplemented-501-scaffold-so.md, which covers the Personalize control plane's DeleteCampaign scaffold, and to 20261217T103745Z-personalize-not-found-reporting-generic-missing-resource-text.md, which covers the sibling Personalize control plane's not-found text, not this data-plane handler's absent-member wording.

Traces: personalize-runtime.get-action-recommendations-missing-campaign-rejected.

## Evidence
Suite report: personalize-runtime 11/14 (79%), 3 failed.

[mismatch] personalize-runtime.get-action-recommendations-missing-campaign-rejected
  AssertionError: unexpected missing-campaignArn message "Value at 'campaignArn' failed to satisfy constraint: Member must not be null"
  raised at check_personalize_runtime_get_action_recommendations_missing_campaign_rejected.py line 23:
    assert err["Message"] == "The given campaign ARN is invalid: null"

Request replayed: personalize-runtime.GetActionRecommendations(userId=<generated user id>) — campaignArn omitted entirely.

Expected (real AWS): HTTP 400, Error.Code == "InvalidInputException", Error.Message == "The given campaign ARN is invalid: null". The preceding assertion on Error.Code PASSED, so the status and code are already right; the message is the only divergence.

Actual (emulator): HTTP 400, Error.Code == "InvalidInputException", Error.Message == "Value at 'campaignArn' failed to satisfy constraint: Member must not be null".

Source state (commit as cloned):
- services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/ops/get_action_recommendations.rs line 231: `let Some(campaign_arn) = registry::present(input.campaign_arn.as_deref()) else { return Err(absent_campaign_arn()); };`
- same file line 377-379: `fn absent_campaign_arn() -> GetActionRecommendationsError { deny(Denied::absent(CAMPAIGN_ARN_PATH)) }`, with CAMPAIGN_ARN_PATH = "campaignArn" at line 356 and the doc comment at lines 358-376 stating the choice to use the constraint clause rather than the invalid-reference sentence.
- services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs lines 849-856: `Denied::absent` -> `Denied::constraint(member_path, validation_message::requirement(ViolationKind::MissingRequiredMember))` — the source of the observed text.
- same file lines 884-886: `Denied::invalid_arn(kind, given)` -> `format!("The given {} ARN is invalid: {given}", kind.as_str())` — the sentence AWS states, already present and already selected by this operation (INVALID_ARN_WORDING = InvalidArnWording::KindQualified, get_action_recommendations.rs line 109).
- same file lines 867-869: `Denied::unresolvable(arn)` -> `"{arn} does not exist or is not active yet."` — the branch the check's second assertion exercises, which must remain distinct.

Model check (smithy_query, services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json): GetActionRecommendations input members are campaignArn, userId, numResults, filterArn, filterValues — none of the ARN members is @required, and the operation's only errors are InvalidInputException (400) and ResourceNotFoundException (404). The generated user id in the request is a per-run value and no part of the requirement; the required message text contains no per-run value at all.

## Steps to Reproduce
1. Boot the emulator.
2. Call personalize-runtime GetActionRecommendations with a userId only and NO campaignArn, e.g. boto3: `rt.get_action_recommendations(userId="user-<anything>")` (botocore sends the request because campaignArn carries no @required trait).
3. Observe the ClientError: Error.Code is "InvalidInputException" (correct) and Error.Message is "Value at 'campaignArn' failed to satisfy constraint: Member must not be null".
   Expected: Error.Message == "The given campaign ARN is invalid: null", HTTP 400, code InvalidInputException.
4. Positive control that must keep working after the fix: call `rt.get_action_recommendations(campaignArn="arn:aws:personalize:<region>:<account>:campaign/<name-of-no-campaign>", userId="user-<anything>")` and observe Error.Code "InvalidInputException" with Error.Message "<that campaignArn> does not exist or is not active yet." — the absent-member refusal of step 3 and this unresolvable-reference refusal must stay different messages.
5. Replay personalize-runtime.get-action-recommendations-missing-campaign-rejected.
