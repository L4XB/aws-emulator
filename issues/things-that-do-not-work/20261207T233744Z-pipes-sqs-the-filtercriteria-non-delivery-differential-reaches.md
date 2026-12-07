Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
Issue-Key: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered|_collect#31|Timeout|resp = sqs.receive_message(
Issue-Commit: 031f15baee71e83f82ebc126019ba02d1ca950c7

# pipes__sqs: the FilterCriteria non-delivery differential reaches no verdict — a RUNNING SQS→SQS pipe with a structured `body` pattern never delivers the matching record envelope

> _Note: this issue was identified against the code base at commit `031f15baee71e83f82ebc126019ba02d1ca950c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: a pipe created RUNNING with an SQS source, an SQS target and SourceParameters.FilterCriteria holding ONE structured pattern over the message body ({"body":{"kind":["wanted"]}}) never produces the matching delivery, so the suppression differential it gates (the non-matching record must never reach the target and must still be consumed from the source) is never evaluated at all. Failing check: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#CreatePipe, POST /v1/pipes/{Name}, success 200, idempotent; required input Name (PipeName, httpLabel, @length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$), Source (ArnOrUrl), Target (Arn), RoleArn; optional SourceParameters -> PipeSourceParameters carrying FilterCriteria (Filters: FilterList @length 0..5, each Filter.Pattern) and SqsQueueParameters (BatchSize); modeled errors ValidationException 400, NotFoundException 404, ConflictException 409, ServiceQuotaExceededException 402, ThrottlingException 429, InternalException 500. DescribePipe (GET /v1/pipes/{Name}) reports CurrentState from PipeState, which is how a client observes the pipe become RUNNING. The data-plane consequence is recorded behavior only, because the model covers the control plane: once CurrentState is RUNNING EventBridge Pipes polls the source with no client action, admits only the records matching a FilterCriteria pattern, and delivers each admitted record to an SQS target as ONE message whose body is the SQS record envelope — keys attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId, receiptHandle — with body the source text VERBATIM, messageId and md5OfBody equal to what SendMessage returned for the source message, eventSource "aws:sqs", eventSourceARN the SOURCE queue's ARN, and the source message attributes lowercase-keyed (dataType/stringValue) inside messageAttributes. A body that spells a JSON document is matched as that document, so a structured `body` clause is the normal way to filter SQS records. A record the filter DROPS is still consumed: it is deleted from the source queue, so the source drains to ApproximateNumberOfMessages 0 even though nothing was delivered for it.

Emulator: the check never completes. Replay reports `[mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered / Error: Check timed out after 60.0s`, with no frame captured, so no envelope, no suppression set and no source-drain reading is ever produced. The control-plane calls do answer in this run (SQS CreateQueue/GetQueueAttributes/SendMessage, IAM CreateRole/PutRolePolicy, pipes CreatePipe/DescribePipe all serve, and pipes passed 93/96 overall), so the divergence is in the data plane: the matching record does not arrive at the target within the check's budget. Hypothesis (the replay reached no assertion, so this is not confirmed by it): the filter stage's format gate rejects the structured clause for a JSON body, so nothing is admitted — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs `FilterView::admits` short-circuits on `format_fits`, which asks `event_pattern::reads_as(pattern, reading.member, ClauseForm::Document)` for a body read as BodyFormat::Document; a reading that lands on BodyFormat::Text for a JSON body, or a `reads_as` that refuses a nested object clause, admits zero records and the pipe delivers nothing.

Why: filtering an SQS-sourced pipe on fields inside the JSON body is the primary Pipes use case. A client gets a pipe that reports CurrentState RUNNING and echoes its FilterCriteria back from DescribePipe while NOTHING is ever delivered — indistinguishable, from outside, from a pattern that legitimately matched nothing. Against this emulator an integration whose correctness depends on matching records arriving silently processes no events, and because a dropped record is also supposed to be consumed, a client cannot even tell from the source queue depth whether its filter is wrong or the pipe is dead.

Fix: the pipes data-plane filter and SQS source stages — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs (`admitted`, `FilterView::of`/`admits`/`format_fits`, `read_payload`/`payload_as_read` for how an SQS body's format is decided, `queue_record_envelope` for the envelope the target receives, and `poll_pipe`/`collect_batch`/`receive` for the poll that feeds them), plus the shared pattern reader `service_common::event_pattern` (`reads_as`/`matches_within`) that decides whether a structured `body` clause fits a document-format payload.

Caveat recorded for the fixer, not a requirement: this check contains an unconditional 45 s drain window plus a RUNNING poll of up to 240 s and a source-drain poll of up to 180 s, so the 60.0 s harness cap is reached inside the check's own waiting; confirm by driving the sequence by hand or with the cap raised whether the matching record is ever admitted. Related history, named because a reader will find it: the resolved issues 20261206T042942Z-pipes-sqs-a-structured-body-filtercriteria-clause-admits.md, 20261201T103511Z-pipes-sqs-the-filtercriteria-non-delivery-differential-on.md and 20261117T142140Z-pipes-sqs-the-filtercriteria-non-delivery-check-never.md claimed this scenario fixed; it is failing again in this run, so treat this as a regression of that same stage rather than a new scenario.

Traces: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 182/189 passed (96.3%); Mismatched 7, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving (pipes 93/96, pipes__sqs 14/15).

Failing check:
  [mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; names, ids, markers and MD5s are per-run values):
  1. CreatePipe(Name, RoleArn, Source=<source queue arn>, Target=<target queue arn>, SourceParameters={FilterCriteria:{Filters:[{Pattern:"{\"body\":{\"kind\":[\"wanted\"]}}"}]}, SqsQueueParameters:{BatchSize:10}}) -> 200, and DescribePipe reaches CurrentState=="RUNNING".
  2. SendMessage of a non-matching body ({"kind":"unwanted",...}) and a matching body ({"kind":"wanted",...}), each with a message attribute.
  3. The matching record arrives at the TARGET queue as exactly one message whose body is the SQS record envelope with keys {attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId, receiptHandle}; body is the source text verbatim; messageId == SendMessage's MessageId; md5OfBody == SendMessage's MD5OfMessageBody; md5OfMessageAttributes == SendMessage's MD5OfMessageAttributes; eventSource == "aws:sqs"; eventSourceARN == the SOURCE queue ARN; attributes holds exactly {ApproximateFirstReceiveTimestamp, ApproximateReceiveCount, SenderId, SentTimestamp} with ApproximateReceiveCount the string "1"; messageAttributes.probe carries dataType/stringValue; and the target message itself carries no MessageAttributes.
  4. The non-matching record never appears at the target (neither by payload marker nor by its MessageId), and the source queue nevertheless drains to ApproximateNumberOfMessages == "0" — a filtered record is consumed, not left behind.

Actual: no delivery is observed at all. The check is killed at the 60.0 s cap before step 3's envelope assertions, so neither the positive control nor the suppression differential nor the source drain yields a reading. No modeled error is returned — CreatePipe answers 200 and DescribePipe reports the pipe with its FilterCriteria — so the divergence is entirely that the RUNNING pipe admits/delivers nothing for a structured `body` pattern.

Code corroboration: services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs — `FilterView::admits` (line ~2979) returns `self.format_fits(pattern) && event_pattern::matches_within(...)`, and `format_fits` (line ~2991) maps BodyFormat::Document -> ClauseForm::Document and delegates to `event_pattern::reads_as`; `read_payload` (line ~3053) decides that format, and `admitted` (line ~2879) is the stage that keeps or drops each polled record.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe pipes__sqs.pipe-filter-criteria-non-matching-not-delivered failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's own 45 s/180 s/240 s windows): create two SQS queues (source with VisibilityTimeout=60) and an IAM role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target.
3. CreatePipe(Name, RoleArn, Source=<source arn>, Target=<target arn>, SourceParameters={FilterCriteria:{Filters:[{Pattern:"{\"body\":{\"kind\":[\"wanted\"]}}"}]}, SqsQueueParameters:{BatchSize:10}}); poll DescribePipe until CurrentState=="RUNNING".
4. SendMessage to the source: body {"kind":"unwanted","marker":"suppressed"} with MessageAttributes {probe: String "attr-bad"}, then body {"kind":"wanted","marker":"control"} with MessageAttributes {probe: String "attr-good"}. Record both MessageId/MD5OfMessageBody/MD5OfMessageAttributes.
5. Long-poll the TARGET queue. The "wanted" record must arrive as the SQS record envelope described above; if nothing ever arrives, the structured `body` filter clause admits nothing — this is the defect.
6. Keep draining the target for a further window: the "unwanted" record must never appear, by marker or by MessageId.
7. GetQueueAttributes on the SOURCE queue: ApproximateNumberOfMessages must reach "0" — the filtered-out record is consumed even though it was not delivered.
8. Re-replay pipes__sqs.pipe-filter-criteria-non-matching-not-delivered to confirm the fix.
