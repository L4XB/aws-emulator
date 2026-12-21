Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter
Issue-Key: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter|run#33|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 76e75d6b85524f63b1f2e7ffb10827841e7d6fab

# iam__kinesis__logs: the INFREQUENT_ACCESS log-class refusal of PutSubscriptionFilter reaches no verdict — the STANDARD control leg never settles, so the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `76e75d6b85524f63b1f2e7ffb10827841e7d6fab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution
The cause was DECLINED with evidence rather than fixed: no leg of the wiring below is missing.
Driven as a client drives it against the emulator a client STARTS — signed, over TLS, request
authentication on — the whole flow completes in about a second: the stream reaches ACTIVE and
reports its ARN and shard, the put on the Standard-class group is served and reads back, its
ingested batch is delivered to the destination, and the identical put on the INFREQUENT_ACCESS
twin is refused HTTP 400 `ValidationException` "This operation is only supported on the Standard
log class." while nothing of that group reaches the destination. That driving is now pinned by
`core/router/tests/all/logs_kinesis_subscription_delivery_on_a_started_emulator.rs`, beside the
CloudWatch Logs crate's own `tests/all/subscription_filter_log_class_delivery.rs` and
`tests/all/subscription_delivery_signed_requests.rs`, which pin the delivered envelope's own
members over every value of the model's `LogGroupClass`.

The replay key therefore stays `still_failing`: the check's closing step holds a quiescence
window of max(3x the measured control latency, 60 s) while confirming the refused group delivers
nothing — recorded in the two earlier reports of this same key
(`20261206T073912Z-iam-kinesis-logs-the-infrequent-access-putsubscriptionfilter-contract.md`,
`20261201T135845Z-iam-kinesis-logs-the-infrequent-access-subscription-filter.md`) — so the
check's own internal budget exceeds the harness's 60.0 s cap whatever the emulator costs, and no
change to this emulator can shorten it. The body below is the report as filed.

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: the differential that PutSubscriptionFilter is refused on an INFREQUENT_ACCESS log group while the identical filter on a STANDARD twin is accepted and delivers its events to Kinesis never reaches any of its assertions — the scenario is cut off inside the control leg (Kinesis stream reaching ACTIVE, the filter being accepted on the STANDARD group, and that group's events arriving on the shard) and is killed at its budget.

AWS: logs#CreateLogGroup carries logGroupClass (LogGroupClass enum, including STANDARD and INFREQUENT_ACCESS), and the INFREQUENT_ACCESS class does not support subscription filters: logs#PutSubscriptionFilter against such a group is refused. The recorded refusal is HTTP 400 with error code 'ValidationException' and the message 'This operation is only supported on the Standard log class.' — that whole sentence is fixed text for this error class, with no variable parts taken from the request. ValidationException is NOT among the modeled errors of PutSubscriptionFilter (Smithy: PutSubscriptionFilter errors are InvalidOperationException, InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException, ServiceUnavailableException), so the code and message here are recorded behavior only. On the STANDARD twin the same call (logGroupName, filterName, filterPattern "", destinationArn of a Kinesis stream, roleArn of a role trusting logs.amazonaws.com and granting kinesis:PutRecord on that stream) is accepted and every event put into the group is delivered to the stream as a gzipped DATA_MESSAGE payload whose logGroup field is that group name; nothing is ever delivered for the refused INFREQUENT_ACCESS group.

Emulator: the check never reaches an assertion. The replay verdict is 'Error: Check timed out after 60.0s'. No HTTP status, error code or error message is produced to diverge on: the flow stalls in one of its bounded waits — the Kinesis stream reaching StreamStatus ACTIVE, PutSubscriptionFilter being accepted on the STANDARD group past the IAM-propagation 'test message' refusal, or the STANDARD group's events reaching the shard via GetRecords — so neither the INFREQUENT_ACCESS refusal nor the absence of delivery for it can be judged at all.

Open issues describe neighbouring causes on the same delivery path under different service headings (20261216T010036Z-kinesis-logs-putsubscriptionfilter-s-delivery-test-refusal-for.md, 20261217T031006Z-kinesis-logs-putsubscriptionfilter-accepts-a-destinationarn-naming-a.md, 20261127T103003Z-iam-kinesis-kms-logs-putsubscriptionfilter-to-a-cmk.md); none carries this replay's key and the suite report marks this check neither OWNED nor ALREADY FILED, so it is filed here.

Why: a client cannot discover that an INFREQUENT_ACCESS log group rejects subscription filters — it sees neither the refusal nor a working STANDARD baseline — and a client wiring a plain CloudWatch Logs -> Kinesis subscription gets no delivery and no error inside a normal session, so it hangs instead of either succeeding or being told why.

Fix: the CloudWatch Logs subscription-filter path — PutSubscriptionFilter's log-class validation (refusing a non-STANDARD logGroupClass with that code and sentence) and the state/delivery component that fans PutLogEvents events out to a Kinesis destination for an accepted filter — plus the settling time of the Kinesis stream lifecycle (CreateStream reaching ACTIVE) that the control leg waits on.

Traces: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter.

## Evidence
[mismatch] iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter — 'Error: Check timed out after 60.0s'.

Expected (AWS):
- CreateStream then DescribeStream reports StreamDescription.StreamStatus == 'ACTIVE' (the check waits up to 180s).
- PutSubscriptionFilter on a STANDARD log group with destinationArn = that stream's StreamARN and a roleArn trusting logs.amazonaws.com with kinesis:PutRecord is accepted (any transient InvalidParameterException whose message mentions 'test message' clears as the role propagates).
- An event put into the STANDARD group arrives on the shard: GetRecords yields a gzipped payload with messageType 'DATA_MESSAGE' whose logGroup equals that group and whose logEvents[].message equals the event message.
- CreateLogGroup with logGroupClass=INFREQUENT_ACCESS, then PutSubscriptionFilter on it, is refused: HTTP 400, Error.Code 'ValidationException', Error.Message 'This operation is only supported on the Standard log class.' (fixed text in full; no request-derived values).
- Events put into the INFREQUENT_ACCESS group are never delivered to the stream.

Actual (emulator): none of the above is reached. The check is killed at its 60s budget inside a bounded wait, so no status code, error code or error message is observed and the log-class refusal is never exercised.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral check iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter.
2. By hand: kinesis CreateStream (ShardCount 1), then poll DescribeStream until StreamDescription.StreamStatus is ACTIVE; note StreamARN and Shards[0].ShardId.
3. iam CreateRole trusting logs.amazonaws.com for sts:AssumeRole, and PutRolePolicy granting kinesis:PutRecord on that StreamARN.
4. logs CreateLogGroup <standard-group> (default STANDARD class), then PutSubscriptionFilter(logGroupName=<standard-group>, filterName='f', filterPattern='', destinationArn=<StreamARN>, roleArn=<role ARN>) — retrying while the refusal message mentions 'test message'. Confirm it is accepted.
5. CreateLogStream + PutLogEvents one event into <standard-group>, then GetShardIterator(TRIM_HORIZON)/GetRecords and confirm a gzipped DATA_MESSAGE payload with logGroup == <standard-group> and that event's message arrives.
6. logs CreateLogGroup <ia-group> with logGroupClass='INFREQUENT_ACCESS', then issue the same PutSubscriptionFilter against it and record the HTTP status, Error.Code and Error.Message.
7. PutLogEvents into <ia-group> and poll GetRecords for at least 3x the latency measured in step 5 (floor 60s); confirm nothing with logGroup == <ia-group> is delivered.
8. Observe that against the emulator the flow does not get through steps 2-5 within a client-sized budget, so step 6's refusal is never reached.
