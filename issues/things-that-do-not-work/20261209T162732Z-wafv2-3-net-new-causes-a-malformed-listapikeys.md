Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-list-api-keys-unissued-next-marker-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-list-api-keys-unissued-next-marker-rejected wafv2-create-rule-group-tag-count-bound wafv2-managed-rule-group-capacity-in-web-acl
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListAPIKeys|4xx->2xx|$.ApplicationIntegrationURL
Issue-Key: wafv2|ListAPIKeys|4xx->2xx|$.Parameter
Issue-Key: wafv2|ListAPIKeys|4xx->2xx|$.Reason
Issue-Key: wafv2|ListAPIKeys|4xx->2xx|$.__type
Issue-Key: wafv2|ListAPIKeys|4xx->2xx|$.message
Issue-Key: wafv2|ListAPIKeys|4xx->2xx|status
Issue-Key: wafv2|CreateRuleGroup|4xx->4xx|$.Message
Issue-Key: wafv2|CreateRuleGroup|4xx->4xx|$.__type
Issue-Key: wafv2|DescribeManagedRuleGroup|2xx->2xx|$.Rules[Name="AWSManagedIPDDoSList"].Action.Count
Issue-Commit: d7ac3e4c8490310c3a783e922a3a987df411b0f7

# wafv2: 3 net-new causes — a malformed ListAPIKeys NextMarker is accepted instead of refused, the tag-count refusal carries the wrong error class, and DescribeManagedRuleGroup drops Count rule actions

> _Note: this issue was identified against the code base at commit `d7ac3e4c8490310c3a783e922a3a987df411b0f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAPIKeys

## Description
Three independent wafv2 fidelity defects found by the wire replay. They share one shape of fault: the emulator's wafv2 handlers do not reproduce AWS's modelled refusal/response detail — one input is not validated at all, one refusal is classified under the wrong modelled error, and one response member is dropped. Each cause below is separate and must be fixed and re-replayed on its own; CLOSE ALL THREE before submitting.

=== Cause 1 of 3: ListAPIKeys accepts a NextMarker that WAF never issued and returns 200 instead of WAFInvalidParameterException (fixture wafv2-list-api-keys-unissued-next-marker-rejected, step task#3) ===
AWS: Smithy: ListAPIKeys input member NextMarker targets NextMarker, @length min 1 max 256, pattern "\\S"; ListAPIKeys errors include WAFInvalidParameterException (errorKind client, httpError 400), whose members are `message`, `Field` (ParameterExceptionField enum), `Parameter` (ParameterExceptionParameter, @length min 1) and `Reason`. Smithy doc for WAFInvalidParameterException: "The operation failed because WAF didn't recognize a parameter in the request... You specified a parameter name or value that isn't valid." The recording shows a NextMarker that is not a continuation token WAF issued being refused with HTTP 400, `__type` = "WAFInvalidParameterException", `Reason` = "The parameter contains formatting that is not valid.", `Parameter` = the rejected marker exactly as supplied in the request, and `message` = "Error reason: <Reason>, field: <Field>, parameter: <Parameter>". In that message the fixed text is "Error reason: ", ", field: ", ", parameter: " plus the reason sentence "The parameter contains formatting that is not valid."; the variable parts are the Reason text, the Field name (absent for this error, rendered as the literal "null") and Parameter, which is the request's own NextMarker value. The recorded run happens to carry the marker bm90LWEtcmVhbC1tYXJrZXI — that is one run's request value filling the template, not part of the requirement.
Emulator: returns HTTP 200 with an ordinary ListAPIKeys body; `__type`, `Parameter`, `Reason` and `message` are all absent. The malformed marker is silently ignored and a first-page listing is served.
Why: a client paginating ListAPIKeys cannot distinguish a corrupt or foreign continuation token from a valid one. Against AWS it gets a 400 it can surface or reset on; against the emulator it gets a success page, so a paging loop that carries a stale or truncated marker restarts at page one and either re-processes keys forever or silently reports a complete listing that is not one. SDK retry/paginator logic keyed on WAFInvalidParameterException never fires.
Fix: ListAPIKeys' input validation — the NextMarker must be checked against the markers this emulator issues before the listing is produced, and an unrecognised/ill-formed one must raise the modelled WAFInvalidParameterException (400) with Reason/Parameter/message populated as above. (The same step also reports $.ApplicationIntegrationURL being published on a host nothing serves; that part of the diff is NOT this cause — it is already owned by open issue 20261208T133833Z-wafv2-4-net-new-causes-createapikey-key-payload.md.)
Traces: wafv2-list-api-keys-unissued-next-marker-rejected#task#3.

=== Cause 2 of 3: CreateRuleGroup past the per-resource tag limit is refused as WAFLimitsExceededException instead of WAFTagOperationException (fixture wafv2-create-rule-group-tag-count-bound, step task#1) ===
AWS: Smithy: CreateRuleGroup input member Tags targets TagList (@length min 1); CreateRuleGroup models BOTH WAFTagOperationException and WAFLimitsExceededException, each errorKind client / httpError 400, so the status alone does not distinguish them. Smithy doc for WAFTagOperationException: "An error occurred during the tagging operation. Retry your request." The recording shows a create whose Tags exceed the maximum tag count allowed per resource being refused with HTTP 400, `__type` = "WAFTagOperationException" and `Message` = "An error occurred during the tagging operation. Retry your request.\nError message returned by the tagging operation: The request exceeds the maximum allowed number of tags allowed per resource." That message is entirely fixed text for this error class — a tag-count overflow interpolates no request value — so it must be reproduced verbatim, including the newline that separates WAF's own sentence from the sentence the tagging subsystem returned.
Emulator: HTTP 400 but `__type` = "WAFLimitsExceededException" with the generic resource-limit sentence "WAF couldn\u2019t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide." — i.e. a too-many-tags failure is reported as an entity-count quota failure.
Why: the two errors mean different things and are handled differently. A client that catches WAFTagOperationException to retry or to strip tags and re-create sees WAFLimitsExceededException instead and concludes it has run out of rule groups in the account, so it backs off or fails the deployment rather than correcting the tag set. The message also tells an operator to go read WAF entity quotas instead of naming the tag limit that was actually hit.
Fix: CreateRuleGroup's tag validation — the per-resource tag-count bound must raise WAFTagOperationException with the two-sentence tagging message, not be folded into the generic WAFLimitsExceededException path used for entity quotas.
Traces: wafv2-create-rule-group-tag-count-bound#task#1.

=== Cause 3 of 3: DescribeManagedRuleGroup omits a rule's Count action, so RuleSummary.Action comes back without Count (fixture wafv2-managed-rule-group-capacity-in-web-acl, step task#1) ===
AWS: Smithy: DescribeManagedRuleGroup output member Rules targets RuleSummaries, whose member shape RuleSummary has members Name (EntityName) and Action (RuleAction); RuleAction has members Block, Allow, Count (CountAction), Captcha, Challenge and Monetize, and the Count doc reads "Instructs WAF to count the web request and then continue evaluating the request using the remaining rules in the web ACL." CountAction has no required members, so a count-action rule is serialised as Action: {"Count": {}} — an empty structure, which is meaningful and must be emitted, not elided. The recording shows the managed rule named AWSManagedIPDDoSList carrying exactly that Action.Count = {}.
Emulator: that rule's Action is present but Action.Count is missing (null), so the rule reads as having no action at all.
Why: Action is how a caller learns the vendor's default action for each rule in a managed group. A client reading DescribeManagedRuleGroup to decide which rules to override (RuleActionOverrides / ExcludedRules) or to report which rules are count-only sees no Count and treats the rule as unknown or as terminating, inverting the decision: rules that AWS only counts get overridden or reported as blocking. Code that dereferences Action.Count also NPEs where AWS always supplies the empty struct.
Fix: DescribeManagedRuleGroup's serializer / managed-rule-group catalog state — the per-rule RuleAction must round-trip the Count variant and emit the empty CountAction structure rather than dropping an all-default member.
Traces: wafv2-managed-rule-group-capacity-in-web-acl#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (67 fixtures, 400 steps, 384 passed, score 96.0%, emulator_up=true, bootstrap_signal=false). Three net-new divergence clusters, all service=wafv2:

Cause 1 — ListAPIKeys, wafv2-list-api-keys-unissued-next-marker-rejected#task#3, verdict mismatch, expected_status 400, actual_status 200:
  status: expected 400, got 200
  $.__type: missing (expected 'WAFInvalidParameterException', got None)
  $.Parameter: missing (expected '<the NextMarker sent in the request>', got None)
  $.Reason: missing (expected 'The parameter contains formatting that is not valid.', got None)
  $.message: missing (expected 'Error reason: The parameter contains formatting that is not valid., field: null, parameter: <the NextMarker sent in the request>', got None)
  (the same diff line's $.ApplicationIntegrationURL host_not_own is excluded: owned by 20261208T133833Z-wafv2-4-net-new-causes-createapikey-key-payload.md)

Cause 2 — CreateRuleGroup, wafv2-create-rule-group-tag-count-bound#task#1, verdict mismatch, expected_status 400, actual_status 400:
  $.__type: value_mismatch (expected 'WAFTagOperationException', got 'WAFLimitsExceededException')
  $.Message: value_mismatch (expected 'An error occurred during the tagging operation. Retry your request.\nError message returned by the tagging operation: The request exceeds the maximum allowed number of tags allowed per resource.', got 'WAF couldn\u2019t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide.')

Cause 3 — DescribeManagedRuleGroup, wafv2-managed-rule-group-capacity-in-web-acl#task#1, verdict mismatch, expected_status 200, actual_status 200:
  $.Rules[Name="AWSManagedIPDDoSList"].Action.Count: missing (expected {}, got None)

Model grounding (services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model/com-amazonaws-wafv2-awswaf-20190729.json):
  ListAPIKeys.NextMarker @length 1..256 pattern "\\S"; errors include WAFInvalidParameterException (client, 400) with members message/Field/Parameter/Reason.
  CreateRuleGroup errors include BOTH WAFTagOperationException (client, 400, doc "An error occurred during the tagging operation. Retry your request.") and WAFLimitsExceededException (client, 400).
  DescribeManagedRuleGroup.Rules -> RuleSummaries -> RuleSummary{Name, Action: RuleAction}; RuleAction.Count -> CountAction (no required members, hence {}).

## Steps to Reproduce
Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1, or drive the three steps directly:

Cause 1: POST to the wafv2 endpoint with X-Amz-Target AWSWAF_20190729.ListAPIKeys and a body {"Scope":"REGIONAL","NextMarker":"<a marker this emulator never issued, e.g. an arbitrary base64-looking string>"}. AWS answers HTTP 400 with __type WAFInvalidParameterException, Reason "The parameter contains formatting that is not valid.", Parameter echoing the supplied marker and message "Error reason: <Reason>, field: null, parameter: <Parameter>"; the emulator answers HTTP 200 with a listing. Replay fixture wafv2-list-api-keys-unissued-next-marker-rejected, step task#3.

Cause 2: POST AWSWAF_20190729.CreateRuleGroup with a valid Name/Scope/Capacity/VisibilityConfig and a Tags list longer than the per-resource tag limit. AWS answers HTTP 400 __type WAFTagOperationException with the two-sentence tagging message; the emulator answers HTTP 400 __type WAFLimitsExceededException with the generic resource-limit sentence. Replay fixture wafv2-create-rule-group-tag-count-bound, step task#1.

Cause 3: POST AWSWAF_20190729.DescribeManagedRuleGroup for the AWS-vendored managed group that contains the rule AWSManagedIPDDoSList (as the fixture does) and inspect Rules[?Name=='AWSManagedIPDDoSList'].Action. AWS returns {"Count":{}}; the emulator returns an Action with no Count member. Replay fixture wafv2-managed-rule-group-capacity-in-web-acl, step task#1.
