Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_delete_esm#3|Timeout|return state
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 848570be60eeb13bb48a88256b8b6d180480e71c

# kafka__lambda: an MSK event source mapping's disable/re-enable catch-up still reaches no verdict — no record is ever delivered and the check is killed at the 60 s budget

> _Note: this issue was identified against the code base at commit `848570be60eeb13bb48a88256b8b6d180480e71c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Cause 1 of 1: a Lambda event source mapping created on an Amazon-managed Kafka (MSK) cluster ARN never delivers a record to its sink function, so the whole disable/re-enable catch-up contract is unobservable. The check spends its entire budget before it can grade anything and is killed with the single diagnostic `Error: Check timed out after 60.0s`. Failing check: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

Note on existing issues: this failure is NOT reported as owned by the suite. Open issue 20261209T013101Z-kafka-lambda-an-msk-event-source-mapping-s.md names this very check in its Issue-Trace-Ids, and open issue 20261130T221842Z-kafka-lambda-an-msk-event-source-mapping-still.md names its sibling (msk-lambda-esm-filter-criteria-..., which IS reported owned and is not re-filed here) — but the replay key each carries for THIS check is not the key this run produced, so neither covers it. It is filed again so the key this run produces is carried by an open issue. The kafka-heading issues about MSK bring-up and bootstrap addressing (e.g. 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md, 20261206T173328Z-kafka-reopens-getbootstrapbrokers-again-publishes-per-broker-hosts-b.md) describe the cluster side, not this heading and not this check.

AWS: recorded behavior only for the data-plane trajectory; the control-plane shape is modeled. Smithy: CreateEventSourceMapping (POST /2015-03-31/event-source-mappings, 202) and UpdateEventSourceMapping (PUT /2015-03-31/event-source-mappings/{UUID}, 202) both answer EventSourceMappingConfiguration carrying `State`, `StateTransitionReason`, `LastProcessingResult`, `Topics` (@length 1..1) and `AmazonManagedKafkaEventSourceConfig`, and both accept `Enabled` (boolean); modeled errors are InvalidParameterValueException (400), ResourceConflictException (409), ResourceInUseException (400, update only), ResourceNotFoundException (404), ServiceException (500), TooManyRequestsException (429). In AWS, a mapping on an MSK cluster joins a Kafka consumer group as a real member, fetches the records produced to the mapped topic and invokes the sink with an `aws:kafka` event whose eventSourceArn is the cluster ARN, preserving each record's topic, partition, offset, key, value bytes, ordered (possibly repeated) headers and timestampType CREATE_TIME, committing the group's offsets as it goes. UpdateEventSourceMapping with Enabled=false drives the mapping to State `Disabled`, its poller leaves the consumer group, nothing is delivered and committed offsets stay frozen while records keep landing; UpdateEventSourceMapping with Enabled=true returns it to `Enabled` and exactly the records produced during the outage are then delivered, with committed offsets advancing to the full count.

Emulator: no record is ever delivered. The replay output for the check is exactly `Error: Check timed out after 60.0s` — no refusal, no error code and no non-2xx anywhere; the control-plane calls are accepted and the data never moves, so none of the delivery, ordering, header, offset-commit or group-membership assertions is reached. Hypothesis: either the mapping reports a state while no poller is ever attached to the cluster, or the cluster's advertised SASL/IAM bootstrap endpoint cannot serve the Kafka protocol to that poller; the check's own diagnostics would distinguish these but are never printed because the budget is exhausted first.

Why: a client that wires an MSK-triggered Lambda sees a mapping reporting a healthy state while nothing is ever invoked — silent data loss rather than a reported failure. Every operational procedure built on the disable/re-enable transition (pausing a consumer for a deploy and expecting the backlog to be drained on re-enable) is impossible to exercise, as are the guarantees that a Disabled mapping commits no offsets and that re-enabling redelivers only the missed coordinates.

Fix: the Lambda event-source-mapping poller for Amazon-managed Kafka sources — attaching a consumer-group member to the cluster named by EventSourceArn, fetching and batching records, invoking the sink with the `aws:kafka` event shape, committing group offsets, and starting/stopping that poller (leaving the group) on UpdateEventSourceMapping's `Enabled` transitions — together with whatever leaves the cluster's advertised bootstrap endpoint unable to serve the Kafka protocol to that poller.

Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records (verdict mismatch, killed at the 60 s budget before any assertion).

## Evidence
Expected (AWS): records produced to the mapped topic are delivered to the sink while the mapping is Enabled, the sink holding exactly the produced coordinates; UpdateEventSourceMapping(UUID, Enabled=false) -> State `Disabled`, the poller leaves the consumer group, no further delivery and committed offsets unchanged while more records are acked; UpdateEventSourceMapping(UUID, Enabled=true) -> State `Enabled` and the outage-window records are then delivered byte-for-byte (value, key, ordered repeated headers, topic, partition, offset, timestampType CREATE_TIME, eventSource `aws:kafka`, eventSourceArn = the cluster ARN), with committed offsets advancing to the total count.

Actual: verdict `mismatch` with the only detail `Error: Check timed out after 60.0s`. No assertion in the check is ever reached: the sink stays empty, no consumer-group offsets are committed, no consumer group appears for the mapping, and no AWS call is refused (no error code, no non-2xx) — the failure is a complete absence of delivery, not a wrong answer.

## Steps to Reproduce
1. Create a serverless MSK cluster with SASL/IAM client authentication in the run's private network, wait for State ACTIVE and read BootstrapBrokerStringSaslIam (SASL/IAM over TLS on port 9098 is the only listener).
2. Create the topic through the native Kafka admin protocol and confirm the broker lists it.
3. Create a sink Lambda that records each delivered record (topic, partition, offset, key, value, headers, timestampType, eventSource, eventSourceArn).
4. lambda CreateEventSourceMapping with EventSourceArn = the cluster ARN, the topic and the sink function; poll to State `Enabled`.
5. Produce N records with acks=all and poll the sink: nothing is ever delivered and the mapping's consumer group never appears on the broker — the check is killed at its 60 s budget here, before the disable/re-enable arm is reached.
6. The remaining contract (UpdateEventSourceMapping Enabled=false -> poller leaves the group, no delivery, offsets frozen; produce more records; Enabled=true -> exactly the missed records delivered and offsets advanced) is therefore never graded.
