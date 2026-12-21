Issue-Source: trace-sweep-divergence
Issue-Trace: create-sampling-rule-resource-arn-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-sampling-rule-resource-arn-length-bound xray-create-sampling-rule-host-length xray-sampling-rule-http-method-length-bound sampling-rule-service-type-length-bound update-sampling-rule-resource-arn-length-bound
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|CreateSamplingRule|4xx->2xx|$.message
Issue-Key: xray|CreateSamplingRule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: xray|CreateSamplingRule|4xx->2xx|status
Issue-Key: xray|DeleteSamplingRule|4xx->2xx|$.Message
Issue-Key: xray|DeleteSamplingRule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: xray|DeleteSamplingRule|4xx->2xx|status
Issue-Key: xray|UpdateSamplingRule|4xx->2xx|$.message
Issue-Key: xray|UpdateSamplingRule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: xray|UpdateSamplingRule|4xx->2xx|status
Issue-Key: xray|UpdateSamplingRule|2xx->2xx|$.SamplingRuleRecord.SamplingRule.ServiceType
Issue-Key: xray|DeleteSamplingRule|2xx->2xx|$.SamplingRuleRecord.SamplingRule.ResourceARN
Issue-Key: xray|DeleteSamplingRule|2xx->2xx|$.SamplingRuleRecord.SamplingRule.HTTPMethod
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: afc4e1d8c5ff04e9529ff106d10a596e43d0a30f

# X-Ray sampling rule string length constraints unenforced on Create/UpdateSamplingRule, over-long values persisted

> _Note: this issue was identified against the code base at commit `afc4e1d8c5ff04e9529ff106d10a596e43d0a30f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSamplingRule

## Description
The X-Ray emulator does not apply the @length constraints modelled on the SamplingRule / SamplingRuleUpdate string members. Over-long values are accepted with HTTP 200 where AWS rejects the request with a 400 constraint-validation error, and the rejected value is then written into the emulator's rule state, so every later read of the rule returns a value AWS would never have stored and a rule AWS would never have created can be deleted successfully. Six causes, all on the xray service.

Cause 1 of 6: CreateSamplingRule does not enforce the @length maxima on the SamplingRule members.
AWS: Smithy com.amazonaws.xray#SamplingRule — ResourceARN (target ResourceARN) @length max 500, Host @length max 64, HTTPMethod @length max 10, ServiceName/ServiceType @length max 64, URLPath @length max 128, RuleName @length min 1 max 32. A request whose member exceeds its maximum is refused by the protocol's constraint validation before the operation runs: HTTP 400, header x-amzn-errortype set to the validation error shape, body member `message` reading "<n> validation error(s) detected: Value '<the rejected value>' at '<input member path, e.g. samplingRule.resourceARN>' failed to satisfy constraint: Member must have length less than or equal to <the member's modelled maximum>". In that message the fixed text is "validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to "; the value, the member path and the limit are taken from the request and the model, never hardcoded. CreateSamplingRule's modelled errors are InvalidRequestException (400), RuleLimitExceededException (400), ThrottledException (429).
Emulator: returns HTTP 200 and a SamplingRuleRecord, with no `message` member and no x-amzn-errortype header. Observed for ResourceARN at 501 characters (create-sampling-rule-resource-arn-length-bound#task#1), for Host over 64 (xray-create-sampling-rule-host-length#task#2) and for HTTPMethod over 10 (xray-sampling-rule-http-method-length-bound#task#2) — the same cluster, so the gap is the whole member set, not one member.
Why: a client that relies on AWS refusing an out-of-bounds rule field silently gets a rule created. Code that catches the validation error to surface a user-facing field error never runs, and the account ends up holding a sampling rule whose fields real X-Ray cannot represent, so the same program against real AWS fails at the point it believed it had succeeded.
Fix: input validation for CreateSamplingRule in the xray service crate — the modelled @length bounds on the SamplingRule input shape must be checked and rendered as the protocol's 400 constraint-validation response before the handler mutates state.
Traces: create-sampling-rule-resource-arn-length-bound#task#1 (representative); cluster members xray-create-sampling-rule-host-length#task#2, xray-sampling-rule-http-method-length-bound#task#2.

Cause 2 of 6: DeleteSamplingRule succeeds for a rule that was never created.
AWS: Smithy DeleteSamplingRule — input RuleName/RuleARN, errors InvalidRequestException (400), ThrottledException (429). Deleting a name that does not exist returns HTTP 400 with body member `Message` (capital M, per InvalidRequestException.Message) reading "Sampling rule does not exist" and the x-amzn-errortype header naming the error shape. That message is entirely fixed text for this error class.
Emulator: returns HTTP 200 with a SamplingRuleRecord and no `Message`/x-amzn-errortype, because the preceding CreateSamplingRule the real service rejected (Cause 1) did create the rule here.
Why: a client cannot distinguish "I deleted a rule" from "there was nothing to delete"; cleanup and idempotency logic that keys off the 400 takes the wrong branch, and the emulator reports a successful delete of a rule that on AWS never existed.
Fix: the DeleteSamplingRule handler must raise InvalidRequestException with the "Sampling rule does not exist" message when the named rule is absent from state; this cause is also downstream of Cause 1, so it must be re-replayed after Cause 1 is fixed rather than assumed closed.
Traces: create-sampling-rule-resource-arn-length-bound#task#3; cluster members xray-create-sampling-rule-host-length#task#3, xray-sampling-rule-http-method-length-bound#task#4.

Cause 3 of 6: UpdateSamplingRule does not enforce the @length maxima on the SamplingRuleUpdate members.
AWS: Smithy com.amazonaws.xray#SamplingRuleUpdate — ServiceType @length max 64, ResourceARN @length max 500, HTTPMethod @length max 10, Host/ServiceName @length max 64, URLPath @length max 128, RuleName @length min 1 max 32. An over-long member is refused with HTTP 400, x-amzn-errortype set, and `message` in the same template as Cause 1, with the member path rooted at the update shape (e.g. 'samplingRuleUpdate.serviceType') and the limit taken from the model.
Emulator: returns HTTP 200 and the updated SamplingRuleRecord, with no `message` and no x-amzn-errortype. Observed for a 65-character ServiceType (sampling-rule-service-type-length-bound#task#3) and in the same cluster for an over-long ResourceARN (update-sampling-rule-resource-arn-length-bound#task#3) and an over-long HTTPMethod (xray-sampling-rule-http-method-length-bound#task#3).
Why: the same as Cause 1 on the update path — the caller is told the edit was applied, so it stops retrying with a corrected value, while real X-Ray would have rejected it and left the rule as it was.
Fix: input validation for UpdateSamplingRule in the xray service crate, over the SamplingRuleUpdate input shape, raised before the rule in state is mutated.
Traces: sampling-rule-service-type-length-bound#task#3; cluster members update-sampling-rule-resource-arn-length-bound#task#3, xray-sampling-rule-http-method-length-bound#task#3.

Cause 4 of 6: a rejected over-long ServiceType is persisted and returned by the following read.
AWS: because the update of Cause 3 is refused, the rule retains its previous ServiceType, and the next UpdateSamplingRule/read returns SamplingRuleRecord.SamplingRule.ServiceType with that previous value — i.e. the last value AWS actually accepted (recorded behavior, consistent with SamplingRuleUpdate ServiceType @length max 64).
Emulator: returns SamplingRuleRecord.SamplingRule.ServiceType carrying the over-long value from the refused update, one character past the 64-character maximum.
Why: state the API said it would not accept becomes readable, so a client that re-reads the rule to confirm its configuration sees a field that violates the service's own constraint and that no real X-Ray rule can hold.
Fix: the SamplingRule state for the xray service must not be written on a request that fails validation — fixing Cause 3 ahead of the mutation covers this, but the read-back must be re-replayed to confirm it.
Traces: sampling-rule-service-type-length-bound#task#4.

Cause 5 of 6: a rejected over-long ResourceARN is persisted and returned by DeleteSamplingRule.
AWS: the refused update leaves ResourceARN at its previously accepted value, and DeleteSamplingRule's returned SamplingRuleRecord carries that value (recorded behavior; ResourceARN @length max 500).
Emulator: DeleteSamplingRule returns SamplingRuleRecord.SamplingRule.ResourceARN holding the 501-character value from the refused update.
Why: the delete response is the client's last view of the rule; an over-long ARN there is a field no AWS rule could carry, so anything that archives or re-creates from that record produces a request AWS rejects.
Fix: same state-write guard as Cause 4, on the UpdateSamplingRule path in the xray service crate.
Traces: update-sampling-rule-resource-arn-length-bound#task#4.

Cause 6 of 6: a rejected over-long HTTPMethod is persisted and returned by DeleteSamplingRule.
AWS: HTTPMethod is @length max 10, so an 11-character method is refused and the rule keeps the last accepted method; DeleteSamplingRule's SamplingRuleRecord returns that accepted value (recorded behavior).
Emulator: DeleteSamplingRule returns SamplingRuleRecord.SamplingRule.HTTPMethod holding the 11-character value from the refused update instead of the 10-character value last accepted.
Why: identical to Cause 5 for the HTTPMethod member; a client reading the rule back sees a matcher value the service's constraint forbids.
Fix: same state-write guard as Cause 4/5 on the UpdateSamplingRule path.
Traces: xray-sampling-rule-http-method-length-bound#task#5.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (83 fixtures, 430 steps, 401 passed, 29 mismatched). The six net-new clusters, none carrying stub_path or owned_by:

Cause 1 — create-sampling-rule-resource-arn-length-bound#task#1, CreateSamplingRule, verdict mismatch, status: expected 400, got 200. $.message missing (expected "1 validation error detected: Value '<501-char arn:aws:s3:::.../k...>' at 'samplingRule.resourceARN' failed to satisfy constraint: Member must have length less than or equal to 500", got None); $headers.x-amzn-errortype missing (expected shaped, got None). Affected: xray-create-sampling-rule-host-length#task#2, xray-sampling-rule-http-method-length-bound#task#2.

Cause 2 — create-sampling-rule-resource-arn-length-bound#task#3, DeleteSamplingRule, status: expected 400, got 200. $.Message missing (expected 'Sampling rule does not exist', got None); $headers.x-amzn-errortype missing. Affected: xray-create-sampling-rule-host-length#task#3, xray-sampling-rule-http-method-length-bound#task#4.

Cause 3 — sampling-rule-service-type-length-bound#task#3, UpdateSamplingRule, status: expected 400, got 200. $.message missing (expected "1 validation error detected: Value 'Custom::Checkout::W…WQ' (65 chars) at 'samplingRuleUpdate.serviceType' failed to satisfy constraint: Member must have length less than or equal to 64", got None); $headers.x-amzn-errortype missing. Affected: update-sampling-rule-resource-arn-length-bound#task#3, xray-sampling-rule-http-method-length-bound#task#3.

Cause 4 — sampling-rule-service-type-length-bound#task#4, UpdateSamplingRule, status 200 both sides. $.SamplingRuleRecord.SamplingRule.ServiceType value_mismatch: expected the 64-char value last accepted ('Custom::Checkout::W…W'), got the 65-char value from the refused update ('Custom::Checkout::W…WQ').

Cause 5 — update-sampling-rule-resource-arn-length-bound#task#4, DeleteSamplingRule, status 200 both sides. $.SamplingRuleRecord.SamplingRule.ResourceARN value_mismatch: expected the 500-char ARN last accepted, got the 501-char ARN from the refused update.

Cause 6 — xray-sampling-rule-http-method-length-bound#task#5, DeleteSamplingRule, status 200 both sides. $.SamplingRuleRecord.SamplingRule.HTTPMethod value_mismatch: expected 'MKACTIVITY' (10 chars, the limit), got 'MKWORKSPACE' (11 chars, from the refused update).

Model evidence (Smithy com-amazonaws-xray-awsxray.json): SamplingRule.ResourceARN @length 0..500 required, SamplingRule.Host/ServiceName/ServiceType @length 0..64 required, SamplingRule.HTTPMethod @length 0..10 required, SamplingRule.URLPath @length 0..128, SamplingRule.RuleName @length 1..32; SamplingRuleUpdate carries the same bounds on its optional counterparts. CreateSamplingRule errors: InvalidRequestException (400), RuleLimitExceededException (400), ThrottledException (429). UpdateSamplingRule and DeleteSamplingRule errors: InvalidRequestException (400), ThrottledException (429). InvalidRequestException carries a single `Message` member and defaults to HTTP 400.

No open issue covers these: the open xray sampling-related issue 20261217T092056Z-xray-x-ray-getsamplingtargets-drops-statistics-documents-synthesizes-quota.md owns GetSamplingTargets only (and owns the four GetSamplingTargets clusters in this same replay), and no open issue mentions Create/Update/DeleteSamplingRule length validation.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus. The six clusters above reproduce deterministically.
3. By hand, against the emulator's xray endpoint:
   a. POST /CreateSamplingRule with a SamplingRule whose ResourceARN is 501 characters (or Host 65 chars, or HTTPMethod 11 chars) and otherwise valid required members. Emulator answers 200 with a SamplingRuleRecord; AWS answers 400 with x-amzn-errortype and `message` = "1 validation error detected: Value '<value>' at 'samplingRule.resourceARN' failed to satisfy constraint: Member must have length less than or equal to 500".
   b. POST /DeleteSamplingRule with that RuleName. Emulator answers 200; AWS answers 400 with `Message` = "Sampling rule does not exist" because step (a) was refused.
   c. Create a rule with all members inside their bounds, then POST /UpdateSamplingRule with SamplingRuleUpdate.ServiceType at 65 characters (or ResourceARN at 501, or HTTPMethod at 11). Emulator answers 200; AWS answers 400 with `message` = "1 validation error detected: Value '<value>' at 'samplingRuleUpdate.serviceType' failed to satisfy constraint: Member must have length less than or equal to 64".
   d. Read the rule back (another UpdateSamplingRule, or DeleteSamplingRule) and inspect SamplingRuleRecord.SamplingRule. Emulator returns the over-long value written by the refused update in (c); AWS returns the last value it accepted.
4. After fixing, re-replay the representative fixture create-sampling-race-rule... i.e. create-sampling-rule-resource-arn-length-bound#task#1 AND every fixture#step listed in trace_ids, since causes 2, 4, 5 and 6 are read-backs that only a replay of their own step exercises.
