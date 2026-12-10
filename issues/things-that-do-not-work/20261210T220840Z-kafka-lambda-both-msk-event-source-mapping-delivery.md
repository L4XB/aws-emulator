Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest|_poll#5|Timeout|time.sleep(interval_s)
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_poll#3|Timeout|return last
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5a249cd596ae97f530480c31c6b347b395a0ea18

# kafka__lambda: both MSK event-source-mapping delivery contracts reach no verdict — neither the FilterCriteria delivery/clear path nor the disable/re-enable catch-up ever delivers a record inside the per-check budget (2 causes)

> _Note: this issue was identified against the code base at commit `5a249cd596ae97f530480c31c6b347b395a0ea18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Two distinct net-new root causes spanning MSK and Lambda event source mappings, both grounded in failing behavioral checks. Numbered below; each must be closed before this issue is submitted.

Cause 1 of 2: the MSK->Lambda poller never delivers a filtered record, so the FilterCriteria contract (deliver only matching records; a cleared criteria releases the rest) is never exercised.
AWS: recorded behavior only for the poller timing; Lambda's documented rule is that Kafka event filtering matches the record VALUE parsed as JSON, a record discarded by the filter still has its offset committed, UpdateEventSourceMapping with FilterCriteria={"Filters": []} is ACCEPTED but then discards every record (an OR over zero filters is never satisfied), and an empty FilterCriteria object is the documented way to clear the criteria. On real AWS the ESM becomes Enabled, the poller reads from the MSK topic and invokes the function, so both the matching-only delivery and the post-clear release are observable inside the check's budget.
Emulator: the check is killed by its 60.0s budget ("Check timed out after 60.0s"); no record is ever delivered to the function, so neither the filter-match assertion nor the cleared-filter release assertion runs. The ESM poller never produces an invocation (and/or the MSK brokers never serve the in-VPC producer), so the filter semantics are entirely unproven.
Why: a client that relies on FilterCriteria to drop traffic cannot tell whether the emulator filters, over-delivers or delivers nothing; an application wired MSK->Lambda silently receives no events, and any test or deployment that waits for the first invocation hangs instead of failing with a diagnosis.
Fix: the Lambda event-source-mapping poller for MSK/self-managed Kafka sources (its enable/poll/invoke loop and its FilterCriteria evaluation and offset commit), together with the MSK broker data-plane reachability the poller and the in-VPC producer depend on.
Traces: kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest.

Cause 2 of 2: the disable/re-enable catch-up contract reaches no verdict — a disabled ESM is never observed to withhold records because no record is ever delivered at all.
AWS: recorded behavior only. On real AWS an event source mapping moved to Enabled=false (State Disabled) delivers nothing while records accumulate on the topic, and when it is re-enabled the poller resumes from the committed offset and delivers the records produced while it was disabled; both phases complete inside the check's budget.
Emulator: the check is killed by its 60.0s budget ("Check timed out after 60.0s") with no delivery in either phase, so "delivers nothing while disabled" cannot be distinguished from "delivers nothing ever", and the catch-up after re-enable is never observed.
Why: a client cannot rely on disable as a back-pressure or maintenance control, nor on re-enable replaying the backlog; the emulator's behaviour is indistinguishable from a permanently broken poller, which is exactly the failure a user would be debugging.
Fix: the Lambda event-source-mapping state machine (Enabled/Disabling/Disabled/Enabling transitions) and its MSK poller's resume-from-committed-offset path, plus the MSK broker bring-up/reachability it depends on. Related open issues 20261209T013101Z-kafka-lambda-an-msk-event-source-mapping-s.md and 20261210T203131Z-kafka-lambda-an-msk-event-source-mapping-s-0e7bc2.md describe the same contract reaching no verdict but do not carry this run's replay key; they are named here rather than relied on.
Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

## Evidence
Cause 1 — kafka__lambda.msk-lambda-esm-filter-criteria-delivers-only-matching-records-and-a-cleared-filter-releases-the-rest:
  expected: with FilterCriteria set, only records whose JSON-parsed value matches are delivered to the function (discarded records still have their offsets committed); after clearing with an empty FilterCriteria object, the remaining records are released — each post-clear record decided by delivery or by the committed offset passing it.
  actual:   "Check timed out after 60.0s" — no invocation ever occurs, so no filter assertion runs.

Cause 2 — kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records:
  expected: while the ESM is disabled no record is delivered; after re-enabling, the records produced during the disabled window are delivered from the committed offset.
  actual:   "Check timed out after 60.0s" — no record is delivered in either phase, so the contract is indistinguishable from a dead poller.

Both checks use MSK Serverless' only listener, SASL/IAM over TLS on port 9098, from an in-VPC client.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. Cause 1: create an MSK Serverless cluster and topic, create a Lambda function and an event source mapping with FilterCriteria over the record value, produce matching and non-matching records from an in-VPC client over SASL/IAM:9098, and wait for invocations; observe no invocation and the check killed at 60.0s. Then call UpdateEventSourceMapping with an empty FilterCriteria object and wait for the remaining records; observe the same.
3. Cause 2: with the same cluster/topic/function, call UpdateEventSourceMapping(Enabled=false), wait for State Disabled, produce records, then call UpdateEventSourceMapping(Enabled=true) and wait for the backlog to be delivered; observe no record is delivered in either phase and the check is killed at 60.0s.
