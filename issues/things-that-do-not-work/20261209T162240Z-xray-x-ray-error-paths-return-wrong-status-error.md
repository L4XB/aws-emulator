Issue-Source: trace-sweep-divergence
Issue-Trace: xray-tag-resource-arn-length
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: xray-tag-resource-arn-length xray-start-trace-retrieval-trace-id-count-bounds xray-get-groups-next-token-length-bounds xray-create-group-tag-count-bounds xray-update-sampling-rule-attributes-count-bound xray-trace-graph-of-two-linked-services xray-cancel-trace-retrieval-token-length
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|TagResource|4xx->4xx|$.Message
Issue-Key: xray|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: xray|TagResource|4xx->4xx|status
Issue-Key: xray|StartTraceRetrieval|4xx->2xx|$.Message
Issue-Key: xray|StartTraceRetrieval|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: xray|StartTraceRetrieval|4xx->2xx|status
Issue-Key: xray|GetGroups|4xx->4xx|$.Message
Issue-Key: xray|CreateGroup|4xx->4xx|$.Message
Issue-Key: xray|CreateGroup|4xx->4xx|$.message
Issue-Key: xray|UpdateSamplingRule|4xx->4xx|$.message
Issue-Key: xray|GetTraceGraph|4xx->4xx|$.Message
Issue-Key: xray|CancelTraceRetrieval|4xx->4xx|$.Message
Issue-Commit: d7ac3e4c8490310c3a783e922a3a987df411b0f7

# X-Ray error paths return wrong status, error type and message wording across validation and ARN checks

> _Note: this issue was identified against the code base at commit `d7ac3e4c8490310c3a783e922a3a987df411b0f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
EIGHT distinct root causes on the X-Ray client-error surface of services/service-com-amazonaws-xray-awsxray, all from wire fixture replay of simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false). None of the eight clusters is marked with a stub_path or an owned_by in the replay report, so none is already filed; the open issue 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers group *success* response fields and the trace-segment-destination singleton, not any of these error paths. A fixer must close all EIGHT before submitting.

Cause 1 of 8: TagResource does not validate the ARN's region before looking the resource up, so a malformed/cross-region ARN is answered as a missing resource.
AWS: an ARN whose region segment does not match the endpoint's region is rejected by ARN validation, BEFORE any resource lookup, with HTTP 400 and x-amzn-errortype InvalidRequestException; message is entirely fixed text with no variable part: "Invalid ARN. Cross-region calls are not supported". Smithy: TagResource models InvalidRequestException (client, httpError 400, defaulted) and ResourceNotFoundException (client, 404); ResourceARN -> AmazonResourceName @length 1..1011. The 400-before-404 ordering is recorded behavior.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "Resource <arn> not found" (the request ARN echoed), i.e. it skipped ARN validation and fell through to a group lookup.
Why: a client that distinguishes "you addressed the wrong region" (retry against the right endpoint) from "this group does not exist" (create it) takes the wrong branch, and SDK retry/error classification sees a 404 where AWS returns a 400.
Fix: ARN validation in the TagResource handler (shared ARN parsing for the tagging operations) must run before the resource lookup and raise InvalidRequestException with AWS's fixed message.
Traces: xray-tag-resource-arn-length#task#1.

Cause 2 of 8: StartTraceRetrieval does not enforce the per-call trace-id limit at all.
AWS: more trace ids than the service allows per retrieval is refused with HTTP 400 and an x-amzn-errortype header, message fixed text plus the service limit: "Exceeding maximum limit for retrieving traces: 5". Smithy: TraceIds -> TraceIdListForRetrieval @length 0..100 (member TraceId @length 1..35) and StartTraceRetrieval models InvalidRequestException (client, 400) — the tighter runtime cap of 5 is recorded behavior only.
Emulator: answers HTTP 200 with a RetrievalToken, no Message and no x-amzn-errortype — the oversized request is accepted.
Why: a client batching trace ids gets a token for a retrieval AWS would never have started, so it polls a retrieval that cannot exist in the real service and never sees the quota error it must back off on.
Fix: input validation in the StartTraceRetrieval handler — reject TraceIds longer than the service cap with InvalidRequestException before allocating a token.
Traces: xray-start-trace-retrieval-trace-id-count-bounds#task#1 (and #task#2 in the same cluster).

Cause 3 of 8: GetGroups reports a pagination-token *parse* failure instead of refusing NextToken outright.
AWS: GetGroups does not support continuation at all; any NextToken value is refused with HTTP 400 and the fixed message "Next Token not supported" — no part of it is taken from the request. Smithy: GetGroups input NextToken -> GetGroupsNextToken @length 1..100, @paginated(inputToken: NextToken, outputToken: NextToken, items: Groups), errors InvalidRequestException (400)/ThrottledException (429).
Emulator: answers HTTP 400 with message "Invalid token q" — it tried to decode the token and echoed it, implying a token *could* be valid.
Why: the message is the only signal distinguishing "this API has no pagination" from "your token expired/was corrupted"; a client reading the emulator's wording retries GetGroups with a fresh token forever instead of treating the group list as single-page.
Fix: the GetGroups handler's NextToken handling — reject any present NextToken with AWS's fixed message rather than validating its contents.
Traces: xray-get-groups-next-token-length-bounds#task#1 (and #task#2 in the same cluster).

Cause 4 of 8: the tag-count ceiling on CreateGroup is reported with the emulator's own wording.
AWS: creating a group with more than the 50 user tags a resource may carry is refused at HTTP 400 with the fixed message "The resultant tag set must not have more than 50 user tags." — the whole string is fixed text; the supplied count does not appear in it. Smithy: CreateGroup Tags -> TagList @length 0..200 and the service models TooManyTagsException (client, httpError 400); the effective 50-user-tag ceiling is recorded behavior.
Emulator: answers HTTP 400 (status matches) with message "51 tags were supplied, past the maximum of 50 per resource" — a different sentence that additionally interpolates the request's tag count.
Why: callers and SDK/CLI error handling match on this message to tell a tag-quota rejection from other 400s, and the emulator's message is also not stable across requests because it embeds the count.
Fix: the CreateGroup handler's tag validation — emit AWS's fixed TooManyTags message.
Traces: xray-create-group-tag-count-bounds#task#3 (and #task#4 in the same cluster).

Cause 5 of 8: the framework constraint-violation message for an over-long tag list is rendered differently.
AWS: exceeding the modeled TagList bound produces the standard validation body on key `message`, of the form "1 validation error detected: Value '<rendered value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <bound>", where the fixed text is the framework sentence and the member path and bound come from the model (Smithy: CreateGroup Tags -> TagList @length 0..200), and the variable part is the rendered collection — rendered in REQUEST order with each element as `Tag(key=<key>, value=<value>)`, as the recording shows (team-000, team-001, team-002, ... in the order sent).
Emulator: answers HTTP 400 (status matches) but `$.message` does not equal that string; the replay detail is truncated before the emulator's value, so the divergence is in the rendered list/tail wording rather than in the status or the error class.
Why: this is the body AWS SDKs surface verbatim for a constraint violation; a client or test asserting on it (or on the member path it names) cannot identify which member failed.
Fix: the shared constraint-violation serializer used by the X-Ray input validation — render list members in request order using the modeled member path and bound.
Traces: xray-create-group-tag-count-bounds#task#5.

Cause 6 of 8: the constraint-violation message renders a map in the wrong order.
AWS: for an over-long attribute map the rendered value preserves the request's key order — "1 validation error detected: Value '{k1=v1, k2=v2, k3=v3, k4=v4, k5=v5, k6=v6}' at 'samplingRuleUpdate.attributes' failed to satisfy constraint: Member must have length less than or equal to 5". The fixed text is the framework sentence, the member path 'samplingRuleUpdate.attributes' and the bound 5 (Smithy: SamplingRuleUpdate.Attributes -> AttributeMap @length 0..5, key/value @length 1..32); the only variable part is the rendered map, in the order the keys were sent.
Emulator: answers HTTP 400 with the same sentence but the map reversed — "Value '{k6=v6, k5=v5, k4=v4, k3=v3, k2=v2, k1=v1}' at 'samplingRuleUpdate.attributes' ..." — i.e. it iterates the parsed map in an order unrelated to the request.
Why: the rendered value is how a caller identifies which attributes it sent; a nondeterministically ordered rendering breaks message-equality assertions and makes the emulator's validation output unreproducible.
Fix: the input-validation path for UpdateSamplingRule must keep the wire order of map members when rendering them into the constraint message (order-preserving map in the deserializer).
Traces: xray-update-sampling-rule-attributes-count-bound#task#3.

Cause 7 of 8: GetTraceGraph accepts a multi-trace-id request and fails it as a lookup miss instead of refusing it.
AWS: GetTraceGraph serves exactly one trace id per call; more than one is refused at HTTP 400 with the fixed message "Currently only one trace Id is supported" — no request value appears in it, and the refusal happens before any trace lookup, so it is returned even when the ids exist. Smithy: TraceIds -> TraceIdList (required, no modeled length bound) and GetTraceGraph models InvalidRequestException (client, 400); the one-id rule is recorded behavior.
Emulator: answers HTTP 400 (status matches) with message "Trace id not found" — it took the request as valid, looked the ids up and reported a miss.
Why: the two messages demand opposite client actions — split the batch into one call per trace vs. wait for the trace to be indexed — so a client retries indefinitely for a trace graph it will never get.
Fix: an arity precondition in the GetTraceGraph handler, evaluated before the trace-store lookup.
Traces: xray-trace-graph-of-two-linked-services#task#3.

Cause 8 of 8: CancelTraceRetrieval's invalid-token message is not AWS's.
AWS: an unparseable/unknown retrieval token is refused at HTTP 400 with a message that wraps the underlying execution-id error and echoes the token twice: "Invalid retrieval token <RetrievalToken> passed: Invalid execution id provided: <RetrievalToken>". The fixed text is "Invalid retrieval token " and " passed: Invalid execution id provided: "; the variable part is the request's RetrievalToken, reproduced verbatim (the recording's value is a long run of 'a' characters supplied by the request, not a service-generated id). Smithy: CancelTraceRetrieval RetrievalToken -> @length 0..1020 required, errors InvalidRequestException (400)/ResourceNotFoundException (404).
Emulator: answers HTTP 400 (status matches) but `$.Message` is not that string; the replay detail is truncated before the emulator's value, so the divergence is confined to the message text.
Why: the token is opaque to clients, and this message is the only place AWS tells them which token was rejected and why; a differing body breaks error-path assertions and the token echo callers log for support.
Fix: the CancelTraceRetrieval handler's token validation — emit AWS's wrapped wording with the request token interpolated.
Traces: xray-cancel-trace-retrieval-token-length#task#1.

## Evidence
Replay of simparity-wire-aws-v1 (score 78.7%, 207/263 steps passed, 52 mismatched, bootstrap_signal false, emulator_up true). Per cause, expected (AWS recording) vs actual (emulator):
Cause 1 — xray-tag-resource-arn-length#task#1 TagResource: `status: expected 400, got 404`; `$.Message: value_mismatch (expected 'Invalid ARN. Cross-region calls are not supported', got 'Resource arn:aws:xray::000000000000:group/ggg...ggg not found')`; `$headers.x-amzn-errortype: shape_mismatch (expected <shaped-not-asserted>, got 'ResourceNotFoundException')`.
Cause 2 — xray-start-trace-retrieval-trace-id-count-bounds#task#1 StartTraceRetrieval: `status: expected 400, got 200`; `$.Message: missing (expected 'Exceeding maximum limit for retrieving traces: 5', got None)`; `$headers.x-amzn-errortype: missing`. Cluster also covers #task#2.
Cause 3 — xray-get-groups-next-token-length-bounds#task#1 GetGroups 400 vs 400: `$.Message: value_mismatch (expected 'Next Token not supported', got 'Invalid token q')`. Cluster also covers #task#2.
Cause 4 — xray-create-group-tag-count-bounds#task#3 CreateGroup 400 vs 400: `$.Message: value_mismatch (expected 'The resultant tag set must not have more than 50 user tags.', got '51 tags were supplied, past the maximum of 50 per resource')`. Cluster also covers #task#4.
Cause 5 — xray-create-group-tag-count-bounds#task#5 CreateGroup 400 vs 400: `$.message: value_mismatch` — expected "1 validation error detected: Value '[Tag(key=team-000, value=value-000), Tag(key=team-001, value=value-001), ... ]' ..." (list in request order, Tag(key=,value=) rendering); the emulator's value is truncated out of the replay detail, only that it differs.
Cause 6 — xray-update-sampling-rule-attributes-count-bound#task#3 UpdateSamplingRule 400 vs 400: `$.message: value_mismatch (expected "1 validation error detected: Value '{k1=v1, k2=v2, k3=v3, k4=v4, k5=v5, k6=v6}' at 'samplingRuleUpdate.attributes' failed to satisfy constraint: Member must have length less than or equal to 5", got the same sentence with '{k6=v6, k5=v5, k4=v4, k3=v3, k2=v2, k1=v1}')`.
Cause 7 — xray-trace-graph-of-two-linked-services#task#3 GetTraceGraph 400 vs 400: `$.Message: value_mismatch (expected 'Currently only one trace Id is supported', got 'Trace id not found')`.
Cause 8 — xray-cancel-trace-retrieval-token-length#task#1 CancelTraceRetrieval 400 vs 400: `$.Message: value_mismatch` — expected 'Invalid retrieval token <token> passed: Invalid execution id provided: <token>' with the request's RetrievalToken in both slots; emulator value differs (truncated in the replay detail).

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() against simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false).
2. Cause 1: TagResource(ResourceARN='arn:aws:xray::<account>:group/<name>' — ARN with a region that is not the endpoint's, Tags=[...]). Expect 400 InvalidRequestException 'Invalid ARN. Cross-region calls are not supported'; observe 404 ResourceNotFoundException. Fixture xray-tag-resource-arn-length step task#1.
3. Cause 2: StartTraceRetrieval(TraceIds=[6 ids], StartTime, EndTime). Expect 400 with 'Exceeding maximum limit for retrieving traces: 5'; observe 200 with a RetrievalToken. Fixture xray-start-trace-retrieval-trace-id-count-bounds steps task#1, task#2.
4. Cause 3: GetGroups(NextToken='q'). Expect 400 'Next Token not supported'; observe 400 'Invalid token q'. Fixture xray-get-groups-next-token-length-bounds steps task#1, task#2.
5. Cause 4: CreateGroup(GroupName=<n>, Tags=[51 tags]). Expect 400 'The resultant tag set must not have more than 50 user tags.'; observe the emulator's count-interpolated sentence. Fixture xray-create-group-tag-count-bounds steps task#3, task#4.
6. Cause 5: CreateGroup(GroupName=<n>, Tags=[more than the modeled TagList maximum]). Compare `$.message` to AWS's '1 validation error detected: ...' body, checking the rendered list order and the member path/bound in the tail. Fixture xray-create-group-tag-count-bounds step task#5.
7. Cause 6: UpdateSamplingRule(SamplingRuleUpdate={RuleName=<r>, Attributes={k1..k6 in that order}}). Expect the rendered map in request order; observe it reversed. Fixture xray-update-sampling-rule-attributes-count-bound step task#3.
8. Cause 7: GetTraceGraph(TraceIds=[two ids]). Expect 400 'Currently only one trace Id is supported'; observe 400 'Trace id not found'. Fixture xray-trace-graph-of-two-linked-services step task#3.
9. Cause 8: CancelTraceRetrieval(RetrievalToken=<long invalid token>). Expect 400 'Invalid retrieval token <token> passed: Invalid execution id provided: <token>'; observe a different message. Fixture xray-cancel-trace-retrieval-token-length step task#1.
10. Re-replay the fixture/step in Issue-Trace/Issue-Step plus every fixture#step in Issue-Trace-Ids to confirm all eight causes are closed.
