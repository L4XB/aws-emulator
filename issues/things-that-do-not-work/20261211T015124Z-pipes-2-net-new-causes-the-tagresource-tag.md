Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.tag-resource-invalid-key-rejected pipes.update-pipe-desired-state-halts-then-resumes-delivery
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.tag-resource-invalid-key-rejected|run#18|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Key: pipes.update-pipe-desired-state-halts-then-resumes-delivery|_receive_all#19|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: f802136289629f5bb1d83170b3719e29dc94e01f

# pipes: 2 net-new causes — the TagResource tag-key-length BadRequestException nests its sentence in a {"message": ...} document, and the UpdatePipe DesiredState halt/resume toggle reaches no verdict

> _Note: this issue was identified against the code base at commit `f802136289629f5bb1d83170b3719e29dc94e01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
Two distinct root causes in the EventBridge Pipes emulator, both grounded in failing behavioral checks of this run. They are bundled because they belong to the same service; they are independent and must both be closed.

=== Cause 1 of 2: TagResource tag-key-length refusal double-wraps Error.Message ===
Failing check: pipes.tag-resource-invalid-key-rejected

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) models TagResource as POST /tags/{resourceArn} with tags -> TagMap whose key targets TagKey, a string with @length(min 1, max 128); the modeled client errors are ValidationException (400), NotFoundException (404), InternalException (500). The recorded behavior for an over-long tag key is a refusal with HTTP 400 and error code BadRequestException (recorded behavior only for that code), and Error.Message is the bare validation sentence, with no JSON envelope around it:
  1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
Fixed text of that message: "N validation error(s) detected: Value '", "' at '", "' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]". Variable parts taken from the request and the model: N is the count of violating entries; <key>=<value> is the offending map entry rendered in map form from the request; 'addedTags' is the service-side input member name for TagResource's tags; the two bracketed bounds are the TagKey @length bounds (128 / 1). No value from any single run (a particular key string or pipe ARN) is part of the requirement.

Emulator: the status (400) and the code (BadRequestException) are correct, but Error.Message is not the sentence — it is a JSON document that nests the sentence under a "message" key, i.e. Error.Message literally begins with '{"message": "1 validation error detected: ...' and ends with '"}'. The nested document additionally escapes the sentence's single quotes as \\' , which is not a valid JSON string escape, so the payload is not even parseable as the JSON object it imitates.

Why: a client that surfaces, logs or string-matches Error.Message gets a JSON blob where AWS sends a sentence. Any caller that parses or regex-matches AWS's validation sentence (the common pattern for extracting the violating member name and the bound) fails against the emulator, and a client that tries to JSON-parse the emulator's blob fails too because of the invalid \\' escapes. Because status and code are right, the divergence only surfaces in the error-handling path, which is exactly the path the check exercises.

Fix: the serializer/validation component that builds the BadRequestException body for the Pipes tagging tag-key length check (the TagResource handler's pre-model tag validation and its error serializer). It must emit the validation sentence as Error.Message directly and must not wrap it in a {"message": ...} document. Note this area has flapped between the two serializations: open issue 20261209T054530Z-pipes-tag-key-length-rejections-return-the-bare.md asserts the opposite direction and is grounded in different check ids (pipes.tag-resource-invalid-key-validation-rejected, pipes.untag-resource-malformed-key-validation-rejected); it does NOT cover pipes.tag-resource-invalid-key-rejected, which is the check failing here, and whichever serialization is adopted must satisfy the recorded behavior of this check. Fixed issues 20261207T002323Z and 20261207T094636Z touch the same serializer in both directions.

Traces: pipes.tag-resource-invalid-key-rejected (AssertionError "unexpected TagResource message", check_pipes_tag_resource_invalid_key_rejected.py line 65).

=== Cause 2 of 2: UpdatePipe DesiredState=STOPPED then RUNNING never reaches an observable halt/resume verdict ===
Failing check: pipes.update-pipe-desired-state-halts-then-resumes-delivery

AWS: Smithy models UpdatePipe as PUT /v1/pipes/{Name} with DesiredState -> RequestedPipeState and output CurrentState -> PipeState; the behavioral contract the check encodes is that UpdatePipe(DesiredState=STOPPED) settles the pipe into CurrentState=STOPPED and the poller stops consuming, so a message sent to the SQS source afterwards is withheld (absent from the target, still counted by ApproximateNumberOfMessages on the source), and UpdatePipe(DesiredState=RUNNING) then resumes the poller and delivers that withheld message to the target. Recorded behavior only for the end-to-end timing: against the recording this sequence (control delivery, STOPPED settle and hold, withhold, resume delivery) completes within the harness budget.

Emulator: the check is killed at the harness's 60 s cap without reaching any of its verdicts. The replay output gives only "Check timed out after 60.0s", so the first non-converging step cannot be narrowed from the report; the observable effect is that the UpdatePipe-driven halt/resume sequence on a live SQS->SQS pipe does not converge in the emulator, so neither the withhold leg nor the resume leg is ever demonstrated. Hypothesis: the pipe's data plane does not progress (control delivery and/or the resumed delivery never arrives), so the check's polls consume the whole budget rather than any single assertion failing.

Why: a client that toggles a pipe through UpdatePipe (the pattern IaC tools use instead of StopPipe/StartPipe) cannot rely on DesiredState to actually halt and resume delivery: messages are neither provably withheld while STOPPED nor provably drained after RUNNING. Anything built on "stop the pipe, then resume and drain the backlog" behaves differently against the emulator than against AWS, and the emulator reports no error at all while doing so.

Fix: the Pipes data plane — the poller/runtime that reacts to a DesiredState transition written by the UpdatePipe handler, and the state transition that must settle CurrentState and quiesce/restart source consumption. This repeatedly-regressing path was previously closed by fixed issues 20261027T213600Z, 20261110T210337Z, 20261121T222335Z, 20261128T195231Z, 20261130T231051Z and 20261201T210032Z; it diverges again, so the fix needs to hold for the UpdatePipe-driven toggle and not only for StartPipe/StopPipe. No open issue carries this check id.

Traces: pipes.update-pipe-desired-state-halts-then-resumes-delivery (timed out at the 60 s harness cap, no assertion reached).

## Evidence
Cause 1 — check pipes.tag-resource-invalid-key-rejected, TagResource(resourceArn=<pipe arn>, tags={"k"*129: "irrelevant"}) on a STOPPED pipe (a preceding valid tag persisted, so the positive control passed):
  Error.Code expected BadRequestException — matched.
  Error.Message expected (bare sentence):
    1 validation error detected: Value '{kkkk…(129 k's)=irrelevant}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  Error.Message actual (sentence nested in a JSON document, single quotes escaped as \\'):
    {"message": "1 validation error detected: Value \\'{kkkk…(129 k's)=irrelevant}\\' at \\'addedTags\\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]\"}
  -> AssertionError: unexpected TagResource message (check_pipes_tag_resource_invalid_key_rejected.py line 65). The inner sentence, the member name 'addedTags', the constraint clause and both bounds are already correct; the whole divergence is the surrounding {"message": ...} wrapper. The later assertions (oversized key not persisted, earlier valid tag unaffected) were never reached.

Cause 2 — check pipes.update-pipe-desired-state-halts-then-resumes-delivery: CreatePipe(SQS source BatchSize=1 -> SQS target, InputTemplate="<$.body>", DesiredState=RUNNING); expected sequence: control message delivered to target; UpdatePipe(DesiredState=STOPPED) settles CurrentState=STOPPED and holds; a message sent while STOPPED is absent from the target and ApproximateNumberOfMessages on the source reads 1; UpdatePipe(DesiredState=RUNNING) settles CurrentState=RUNNING and that message is then delivered. Actual: the check is terminated by the harness — "Check timed out after 60.0s" — with no assertion reached and no verdict for either the withhold leg or the resume leg. The check's own waits are budget-aware (they raise a "not graded" TimeoutError when the run budget, not their own deadline, expires), and no such message appears; the run ended at the external cap with the sequence still not converged.

## Steps to Reproduce
Shared setup: create an SQS source queue and an SQS target queue, and an IAM role trusted by pipes.amazonaws.com granting sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target.

Cause 1:
1. CreatePipe(Name=<name>, Source=<source queue arn>, Target=<target queue arn>, RoleArn=<role arn>, DesiredState=STOPPED); poll DescribePipe until CurrentState=STOPPED; keep the returned Arn.
2. TagResource(resourceArn=<pipe arn>, tags={"valid-key": "valid-value"}) and confirm via ListTagsForResource that it persisted (positive control).
3. TagResource(resourceArn=<pipe arn>, tags={"k"*129: "irrelevant"}). Observe the ClientError: Error.Code is BadRequestException (correct) but Error.Message is the JSON document {"message": "…"} with \\'-escaped quotes instead of the bare validation sentence AWS returns.
4. Replay check pipes.tag-resource-invalid-key-rejected to confirm.

Cause 2:
1. CreatePipe(Name=<name>, RoleArn=<role arn>, Source=<source queue arn>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, Target=<target queue arn>, TargetParameters={InputTemplate:"<$.body>"}, DesiredState=RUNNING); poll DescribePipe until CurrentState=RUNNING.
2. SendMessage to the source with a unique control body and poll ReceiveMessage on the target until it arrives (this control leg must succeed).
3. UpdatePipe(Name=<name>, RoleArn=<role arn>, DesiredState=STOPPED); poll DescribePipe until CurrentState=STOPPED and re-check that it holds STOPPED.
4. SendMessage another unique body to the source; drain the target for a window and assert that body never appears; GetQueueAttributes(ApproximateNumberOfMessages) on the source must read 1.
5. UpdatePipe(Name=<name>, RoleArn=<role arn>, DesiredState=RUNNING); poll DescribePipe until CurrentState=RUNNING and poll the target until the withheld body is delivered.
6. Replay check pipes.update-pipe-desired-state-halts-then-resumes-delivery and observe it is killed at the 60 s cap with no verdict.
