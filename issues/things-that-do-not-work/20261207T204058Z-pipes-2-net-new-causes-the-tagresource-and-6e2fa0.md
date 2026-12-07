Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.tag-resource-invalid-key-validation-rejected pipes.untag-resource-malformed-key-validation-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.tag-resource-invalid-key-validation-rejected|run#7|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Key: pipes.untag-resource-malformed-key-validation-rejected|run#8|AssertionError|assert message == expected_message, f"unexpected UntagResource message {message!r}"
Issue-Commit: 2a6ec4c1df63dd04705ab9e1bedf9e1f8848bfae

# pipes: 2 net-new causes — the TagResource and UntagResource tag-key-length BadRequestException messages are served as the bare validation sentence instead of AWS's {"message": ...} document

> _Note: this issue was identified against the code base at commit `2a6ec4c1df63dd04705ab9e1bedf9e1f8848bfae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
This issue has 2 causes; BOTH must be closed before submitting. Both are grounded in failing checks listed under the `pipes` heading of this replay (`pipes 92/96 (96%) 4 failed`). Neither is marked ALREADY FILED and neither is marked OWNED by an open issue, so both are filed here.

Related open issues, named because a reader will find them and neither carries these replay keys in this run: 20261207T094636Z-pipes-2-net-new-causes-the-tagresource-and.md describes the SAME two checks and the SAME framing divergence (it is the nearest match and should be read with this one — if it is closed by the same change, close both); 20261207T002323Z-pipes-tagresource-the-tag-key-length-badrequestexception-message.md argues the OPPOSITE framing for the same refusal and is the change whose landing turned these two checks red. The fixed issue 20261201T210032Z-pipes-3-net-new-causes-the-tagresource-and.md had previously made these two checks green via a shared message helper, and the fixed issues 20261026T024031Z and 20261118T212031Z record earlier swings of the same decision in both directions. This is therefore a REGRESSION of a previously-shipped behavior, not a never-implemented one; the call itself is NOT refused when it should succeed, so this is not a reopened refusal — only the message text diverges.

=== Cause 1 of 2: TagResource's tag-key-length refusal drops AWS's JSON message document ===
Failing check: pipes.tag-resource-invalid-key-validation-rejected.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#TagResource, POST /tags/{resourceArn}, success 200 (codeDefaulted), idempotent; input `resourceArn` (PipeArn, httpLabel, required, @length 1..1600) and `tags` (required, TagMap @length 1..50, key TagKey @length 1..128, value TagValue @length 0..256); modeled client errors are NotFoundException 404 and ValidationException 400 only. The model does not model this refusal at all, so it is recorded behavior only: a tag key longer than TagKey's 128-character maximum is refused with error code `BadRequestException`, and `Error.Message` is itself a JSON document:
  {"message": "1 validation error detected: Value \'{<TAGS>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
FIXED text (the requirement): the `{"message": "` … `"}` framing, the backslash-escaped apostrophes around the echoed value and around the member name, `1 validation error detected: Value `, `at `, `failed to satisfy constraint: Map keys must satisfy constraint:` (the MAP-KEY clause) and the bracketed pair of bound clauses. VARIABLE parts, taken from the request and from the model: `<TAGS>` is the submitted tags map rendered `{k=v}` in key order (request values); `addedTags` is the member name; the violation count is one clause per offending key; 128 and 1 are TagKey's @length max and min. The oversized key and the value used in any one run are filler for `<TAGS>` and are not part of the requirement.

Emulator: the HTTP status and `Error.Code` ("BadRequestException") are correct, and every clause inside the framing matches, but `Error.Message` is the bare sentence with plain apostrophes and no document around it: `1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`. The effect assertions pass — the oversized key never lands in ListTagsForResource and a well-formed tag on the same pipe still succeeds.

Why: a client consuming a Pipes front-door constraint failure the way the recording serves it — `json.loads(Error.Message)["message"]`, which IaC error matchers and retry/classification wrappers key off — gets a JSONDecodeError instead of the diagnosis, so an oversized tag key is indistinguishable from a corrupt or truncated response body.

Fix: the pipes crate's wording of a request-validation report on the tag-WRITE path — the helper the TagResource tag-key refusal is worded through and the framing decision that helper encodes (citations under Traces). CAUTION before changing it unconditionally: a sibling TagResource tag-key-length check, pipes.tag-resource-invalid-key-rejected, is GREEN in this run, and open issue 20261207T094636Z records that it asserts the BARE sentence for the same operation and constraint. One unconditional branch cannot satisfy both, and swapping which check is red is not a fix. Determine which request/layer property selects the framing in the recordings (e.g. whether the handler's own tag check or the front-door constraint seam catches the tag) and make the choice follow that property; then require BOTH check ids green together.

=== Cause 2 of 2: UntagResource's tag-key-length refusal drops the same document ===
Failing check: pipes.untag-resource-malformed-key-validation-rejected.

AWS: Smithy — com.amazonaws.pipes#UntagResource, DELETE /tags/{resourceArn}, success 200 (codeDefaulted), idempotent; input `resourceArn` (PipeArn, httpLabel, required, @length 1..1600) and `tagKeys` (httpQuery `tagKeys`, required, TagKeyList @length 0..50 whose member is TagKey @length 1..128); modeled client errors NotFoundException 404 and ValidationException 400 only. Recorded behavior only for this refusal: a tag key past 128 characters is refused with code `BadRequestException` and `Error.Message` is the document
  {"message": "1 validation error detected: Value \'[<KEYS>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
FIXED text: the `{"message": "` … `"}` framing, the backslash-escaped apostrophes, `1 validation error detected: Value `, `failed to satisfy constraint: Member must satisfy constraint:` (the LIST-MEMBER clause, not Cause 1's map-key clause) and the bracketed bound pair. VARIABLE: `<KEYS>` is the submitted key list rendered `[k1, k2]` exactly as submitted, `removedTagKeys` is the member name, the violation count is one clause per offending key, and 128/1 come from TagKey's @length.

Emulator: status and `Error.Code` agree; `Error.Message` is the bare sentence with plain apostrophes and no framing: `1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`. The effect assertions pass — a pre-existing tag survives the rejected call and untagging with the real key removes it.

Why: identical client impact to Cause 1 on the tag-removal half of the pair: tag-cleanup automation that reads the diagnosis out of the JSON document cannot tell a malformed tag key from a transport failure.

Fix: the pipes crate's wording of a request-validation report on the tag-REMOVAL path. Unlike Cause 1 this one is unambiguous — this replay carries exactly one UntagResource tag-key-length check and it demands the document — but note that today both operations route through ONE shared helper, so a change made for either cause moves both.

Traces: pipes.tag-resource-invalid-key-validation-rejected (Cause 1); pipes.untag-resource-malformed-key-validation-rejected (Cause 2); the green sibling pipes.tag-resource-invalid-key-rejected must be re-replayed alongside them. Code corroboration: services/service-com-amazonaws-pipes-pipes/src/state.rs lines 326-336 (`fn one_validation_error`, whose doc comment states that the `{"message": "…"}` document belongs to the wire protocol's error document and must not be rendered here — this is the branch that drops the framing), lines 363-378 (`pub fn tag_refusal` → `TagViolation::KeyLength`, the `addedTags` Map-keys clause, Cause 1) and lines 387-393 (`pub fn tag_key_refusal`, the `removedTagKeys` Member clause, Cause 2).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 181/189 passed (95.8%); Mismatched 8, Errored 0, Skipped 0, Unloadable 0; bootstrap_signal false — the emulator was serving. Per-service line: `pipes 92/96 (96%) 4 failed`. Both checks below drove SQS CreateQueue/GetQueueAttributes/DeleteQueue, IAM CreateRole/PutRolePolicy and pipes CreatePipe/DescribePipe/TagResource/UntagResource/ListTagsForResource to real answers, so this is a wording divergence on a served refusal, not an outage.

--- Cause 1: [mismatch] pipes.tag-resource-invalid-key-validation-rejected ---
File "check_pipes_tag_resource_invalid_key_validation_rejected.py", line 31, in run
  assert message == expected_message, f"unexpected TagResource message {message!r}"
AssertionError: unexpected TagResource message "1 validation error detected: Value '{kkkk…(200 k's)…kkkk=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"

Sequence: two SQS queues + an IAM role trusting pipes.amazonaws.com (sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/SendMessage); CreatePipe(SQS→SQS, SourceParameters={SqsQueueParameters:{BatchSize:1}}, DesiredState="STOPPED") polled to CurrentState STOPPED; then TagResource(resourceArn=<pipe ARN>, tags={<a key past 128 chars>: <a value>}).
EXPECTED: Error.Code "BadRequestException" (already correct) AND Error.Message EXACTLY the document, shown with the literal backslashes it carries —
  {"message": "1 validation error detected: Value \'{<the submitted map, k=v entries in key order>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
ACTUAL: the same sentence, bare, with plain apostrophes and no framing.
FIXED = the framing, the escaped apostrophes and every clause quoted above; VARIABLE = the echoed tags map (request values), the member name `addedTags`, the violation count, and 128/1 from TagKey's @length. The 200-character `k` filler key and the value `v` are this run's filler only. Effect assertions pass: the oversized key is absent from ListTagsForResource and a following well-formed TagResource lands.

--- Cause 2: [mismatch] pipes.untag-resource-malformed-key-validation-rejected ---
File "check_pipes_untag_resource_malformed_key_validation_rejected.py", line 33, in run
  assert message == expected_message, f"unexpected UntagResource message {message!r}"
AssertionError: unexpected UntagResource message "1 validation error detected: Value '[kkkk…(200 k's)…kkkk]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"

Same fixture, plus TagResource(tags={"env": "keep-me"}) first; then UntagResource(resourceArn=<pipe ARN>, tagKeys=[<a key past 128 chars>]).
EXPECTED: Error.Code "BadRequestException" (already correct) AND Error.Message EXACTLY —
  {"message": "1 validation error detected: Value \'[<the submitted key list>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
ACTUAL: the bare sentence with plain apostrophes.
Effect assertions pass: `env=keep-me` is untouched by the rejected call and UntagResource(tagKeys=["env"]) removes it.

Contradiction the fixer must resolve (not itself a failure): pipes.tag-resource-invalid-key-rejected is NOT in this run's failing list — it passes against the bare sentence — while open issue 20261207T094636Z records that check asserting the bare sentence and 20261207T002323Z records the document being removed for it. The two expectations differ only in filler, so a blind revert only moves the red.

Code corroboration: services/service-com-amazonaws-pipes-pipes/src/state.rs:334-336 `fn one_validation_error(clause) -> format!("1 validation error detected: {clause}")` (doc comment at :326-333 asserts the document belongs to the protocol layer); :363-378 `tag_refusal(member, TagViolation::KeyLength, tags_shown)` builds the `addedTags` Map-keys clause through it; :387-393 `tag_key_refusal(member, key)` builds the `removedTagKeys` Member clause through it — one helper, which is why one change moves both operations.

Not requirements (per-run values): generated queue/role/pipe names and ARNs, the `k`-filler keys and the values `v`/`keep-me`/`good`, hosts, ports, request ids and timestamps.

## Steps to Reproduce
0. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (run_behavioral_suite) and observe, under the `pipes` heading, [mismatch] pipes.tag-resource-invalid-key-validation-rejected and [mismatch] pipes.untag-resource-malformed-key-validation-rejected.

Shared fixture (both causes):
1. CreateQueue Qsrc and Qdst; read each QueueArn via GetQueueAttributes(AttributeNames=[QueueArn]).
2. CreateRole with a trust policy allowing pipes.amazonaws.com sts:AssumeRole; PutRolePolicy allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/SendMessage on "*".
3. CreatePipe(Name=<p>, Source=<Qsrc ARN>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, Target=<Qdst ARN>, RoleArn=<role>, DesiredState="STOPPED"); poll DescribePipe until CurrentState == "STOPPED"; keep the returned Arn.

Cause 1 — TagResource:
4. TagResource(resourceArn=<pipe Arn>, tags={<key longer than 128 chars>: <any value>}). Assert Error.Code == "BadRequestException" (already correct) AND Error.Message == {"message": "1 validation error detected: Value \'{<the submitted map>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"} — the whole sentence INSIDE the document, apostrophes backslash-escaped. Observed: the bare sentence, plain apostrophes, no document.
5. ListTagsForResource: the oversized key must be absent; TagResource(tags={"env":"good"}) must still land (both already correct).

Cause 2 — UntagResource:
6. TagResource(resourceArn=<pipe Arn>, tags={"env": "keep-me"}).
7. UntagResource(resourceArn=<pipe Arn>, tagKeys=[<key longer than 128 chars>]). Assert Error.Code == "BadRequestException" (already correct) AND Error.Message == {"message": "1 validation error detected: Value \'[<the submitted key list>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}. Observed: the bare sentence.
8. ListTagsForResource: `env=keep-me` must still be there; UntagResource(tagKeys=["env"]) must remove it (both already correct).

Before choosing a fix:
9. On a fresh pipe, reproduce the sibling that currently PASSES: TagResource with a well-formed tag, then TagResource with a 129-character key, and record exactly which framing that path serves — pipes.tag-resource-invalid-key-rejected asserts the BARE sentence. Confirm for yourself that one unconditional branch cannot satisfy both expectations, and locate the request/layer property that selects the framing.
10. Re-replay ALL THREE check ids together — pipes.tag-resource-invalid-key-validation-rejected, pipes.untag-resource-malformed-key-validation-rejected and pipes.tag-resource-invalid-key-rejected — and require all three green. Two of three green means the flip-flop has only moved.
