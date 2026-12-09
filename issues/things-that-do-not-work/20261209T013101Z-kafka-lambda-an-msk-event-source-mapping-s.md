Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_invoke#3|Timeout|return out
Issue-Commit: 5677666b4930a6173fc4a16f59759b9cf9140dcd

# kafka__lambda: an MSK event source mapping's disable/re-enable catch-up reaches no verdict — the poller never delivers a record and the check is killed at the budget

> _Note: this issue was identified against the code base at commit `5677666b4930a6173fc4a16f59759b9cf9140dcd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Cause 1 of 1: a Lambda event source mapping created on an MSK (Amazon-managed Kafka) cluster ARN never delivers a record to its sink function, so the whole disable/re-enable catch-up contract is unobservable: the check spends its entire budget before it can grade anything and is killed with the single diagnostic `Check timed out after 60.0s`. Failing check: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

Note on existing issues: open issue 20261130T221842Z-kafka-lambda-an-msk-event-source-mapping-still.md describes the same family and even names this check in its Issue-Trace-Ids, but the replay key it carries for this check (`...|_poll#3|Timeout|return last`) is not the key this run produced, so the suite did not report this failure as owned — it is filed here so the key this run produces is carried by an open issue. Its sibling check (msk-lambda-esm-filter-criteria-...) IS reported as owned by that issue and is not re-filed. The kafka-heading issues about MSK bring-up (e.g. 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md) describe the cluster side of this, not this heading and not this check.

AWS: recorded behavior only for this trajectory; the control plane shape is modeled. Smithy: Lambda CreateEventSourceMapping (POST /2015-03-31/event-source-mappings, 202) and UpdateEventSourceMapping (PUT /2015-03-31/event-source-mappings/{UUID}, 202) both return EventSourceMappingConfiguration with `State`, `StateTransitionReason`, `LastProcessingResult`, `Topics`, `AmazonManagedKafkaEventSourceConfig`, and accept `Enabled` (boolean). In AWS, a mapping on an MSK cluster joins a Kafka consumer group as a real member, fetches the records produced to the mapped topic and invokes the sink function with an `aws:kafka` event whose `eventSourceArn` is the cluster ARN, preserving each record's topic, partition, offset, key, value bytes, ordered (possibly repeated) headers and `timestampType` CREATE_TIME, committing the group's offsets as it goes. UpdateEventSourceMapping with Enabled=false drives the mapping to State `Disabled`, its poller leaves the consumer group (group membership drops to 0 on the broker), nothing is delivered and the group's committed offsets stay frozen while records keep landing; UpdateEventSourceMapping with Enabled=true returns it to `Enabled` and exactly the records produced during the outage are then delivered, with committed offsets advancing to the full count, and without consuming the log for an independent consumer.

Emulator: no record is ever delivered. The check never reaches any of its delivery, ordering, header, offset-commit or group-membership assertions: the replay output for it is exactly `Error: Check timed out after 60.0s` with no refusal, no error response and no non-2xx anywhere — the control-plane calls are accepted and the data never moves. Hypothesis: either the mapping reports a terminal state and no poller is ever attached to the cluster, or the cluster's advertised SASL/IAM bootstrap endpoint cannot serve the Kafka protocol so the poller can never fetch; the check's own diagnostics (`a mapping that reports Enabled and never polls the broker delivers nothing`, sink log tail, `_esm_state`) would distinguish these but are never printed because the budget is exhausted first.

Why: a client that wires an MSK-triggered Lambda sees a mapping that reports a healthy state while nothing is ever invoked — silent data loss rather than a reported failure. Every disable/re-enable operational procedure built on that (pausing a consumer for a deploy and expecting the backlog to be drained on re-enable) cannot be exercised at all, and neither can the guarantees that a Disabled mapping commits no offsets and that re-enabling redelivers only the missed coordinates.

Fix: the Lambda event-source-mapping poller for Amazon-managed Kafka sources — attaching a consumer-group member to the cluster named by EventSourceArn, fetching and batching records, invoking the sink with the `aws:kafka` event shape, committing group offsets, and starting/stopping that poller (leaving the group) on UpdateEventSourceMapping's `Enabled` transitions — together with whatever leaves the cluster's advertised bootstrap endpoint unable to serve the Kafka protocol to that poller.

Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records (verdict mismatch, killed at the 60 s budget).

## Evidence
Expected (from the recording): records produced to the mapped topic are delivered to the sink function while the mapping is Enabled, with the sink holding exactly the produced coordinates; UpdateEventSourceMapping(UUID, Enabled=false) -> State `Disabled`, the poller leaves the consumer group (0 members on the broker), no further delivery and the group's committed offsets unchanged while more records are acked; UpdateEventSourceMapping(UUID, Enabled=true) -> State `Enabled` and the outage-window records are then delivered byte-for-byte (value, key, ordered repeated headers, topic, partition, offset, timestampType CREATE_TIME, eventSource `aws:kafka`, eventSourceArn = the cluster ARN), with committed offsets advancing to the total count and an independent consumer still able to read the whole log.

Actual: verdict `mismatch` with the only detail `Error: Check timed out after 60.0s`. No assertion in the check is ever reached: the sink table stays empty, no consumer-group offsets are committed, no consumer group appears on the broker for the mapping, and no AWS call is refused (no error code, no non-2xx) — the failure is a complete absence of delivery, not a wrong answer.

## Steps to Reproduce
1. Create a serverless MSK cluster with SASL/IAM client authentication in the run's private network and wait for State ACTIVE; read BootstrapBrokerStringSaslIam.
2. Create the topic through the native Kafka admin protocol and confirm the broker lists it.
3. Create a sink Lambda that records each delivered record (topic, partition, offset, key, value, headers, timestampType, eventSource, eventSourceArn) into DynamoDB.
4. lambda CreateEventSourceMapping with EventSourceArn = the cluster ARN, the topic and the sink function; poll to State `Enabled`.
5. Produce N records with acks=all and poll the sink: nothing is ever delivered and the mapping's consumer group never appears on the broker — the check is killed at its 60 s budget here, before the disable/re-enable arm is reached.
6. The remaining contract (UpdateEventSourceMapping Enabled=false -> poller leaves the group, no delivery, offsets frozen; produce more records; Enabled=true -> exactly the missed records delivered and offsets advanced) is therefore never graded.
