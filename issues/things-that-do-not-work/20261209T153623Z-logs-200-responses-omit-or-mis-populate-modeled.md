Issue-Source: trace-sweep-divergence
Issue-Trace: put-log-events-entity-attribute-count-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: put-log-events-entity-attribute-count-bound logs-insights-pointer-log-record-readback logs-log-anomaly-detectors-limit-one-page logs-transformer-parse-to-ocsf-vpc-flow-record
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|PutLogEvents|2xx->2xx|$.rejectedEntityInfo
Issue-Key: logs|GetQueryResults|2xx->2xx|$.statistics.bytesScanned
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@aws.account
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@aws.region
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@data_format
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@data_source_name
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@data_source_type
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@logGroupId
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@logStreamId
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.backwardToken
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.forwardToken
Issue-Key: logs|ListLogAnomalyDetectors|2xx->2xx|$.anomalyDetectors[*]
Issue-Key: logs|TestTransformer|2xx->2xx|$.transformedLogs[*].transformedEventMessage
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# logs 200 responses omit or mis-populate modeled members across five read and transform paths

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLogEvents

## Description
5 causes with one shared fault: these operations answer 200 but the body diverges from AWS — a member AWS omits is present, members AWS populates are absent, a statistic is under-counted, a one-element page carries the wrong element, and a processor returns its input unchanged.

Cause 1 of 5 — PutLogEvents rejects an entity that is within the modeled attribute bound. AWS: Smithy: PutLogEvents.entity: Entity{keyAttributes: EntityKeyAttributes map length 2..4, attributes: EntityAttributes map length 0..10}; output rejectedEntityInfo: RejectedEntityInfo{errorType: EntityRejectionErrorType (required)} is present ONLY when the entity is rejected. Recorded behavior: an entity whose attributes map is at the permitted count is accepted and the response carries NO rejectedEntityInfo member. Emulator: returns rejectedEntityInfo {'errorType': 'InvalidAttributes'} for that same request — the attribute-count check refuses at the bound instead of above it (off-by-one at max 10). Why: a client that treats rejectedEntityInfo as a signal to drop or re-shape its entity discards valid telemetry association, and the entity is never linked to the log events. Fix: the PutLogEvents handler's entity validation (the attributes-count bound) and the response serializer that attaches rejectedEntityInfo. Traces: put-log-events-entity-attribute-count-bound#task#4. (Open issue 20261207T162706Z-logs-3-net-new-causes... reports an ACCEPTED entity never surfacing on the log group; it carries no replay key for this step.)

Cause 2 of 5 — GetQueryResults under-counts statistics.bytesScanned. AWS: Smithy: GetQueryResults output statistics: QueryStatistics.bytesScanned (double, 'the total number of bytes in the log events scanned during the query'). Recorded: the value counts the full stored size of each scanned event, i.e. more than the sum of the raw message lengths. Emulator: reports a smaller value for the same scanned events (110.0 vs the recorded 172.0 for this run's two events). Hypothesis: the emulator sums only the message payload bytes and omits the per-event overhead AWS includes. Why: cost and scan-volume estimates derived from bytesScanned (and any client comparing it against recordsScanned/estimatedBytesSkipped) are wrong, and the ratio is not a constant factor so it cannot be corrected client-side. Fix: the GetQueryResults statistics computation in the Insights query engine. Traces: logs-insights-pointer-log-record-readback#task#6.

Cause 3 of 5 — GetLogRecord omits every system field and the record pointers. AWS: Smithy: GetLogRecord output logRecord: LogRecord map<Field,Value>. Recorded behavior: the returned map carries the event's own fields PLUS the system fields '@data_format' ('Default'), '@data_source_name' ('Unknown'), '@data_source_type' ('Unknown'), '@logGroupId', '@logStreamId', '@aws.account', '@aws.region', and the 'forwardToken'/'backwardToken' entries (fixed prefix 'f/hotstore:' / 'b/hotstore:' with a base64 pointer over logGroupName, logStreamName, timestamp and seq as the variable part, suffixed '/s'). Emulator: all nine keys are absent from logRecord. Why: a client that read a @ptr from an Insights result and calls GetLogRecord cannot identify the record's log group/stream or page forward/backward from it, and the data-format/data-source fields a consumer uses to decide how to decode the record are missing. Fix: the GetLogRecord handler's record projection (system-field injection and token minting). Traces: logs-insights-pointer-log-record-readback#task#7.

Cause 4 of 5 — ListLogAnomalyDetectors with limit=1 returns the wrong detector. AWS: Smithy: ListLogAnomalyDetectors is paginated (items anomalyDetectors, pageSize limit 1..50, nextToken). Recorded behavior (ordering is published behavior, not modeled): the single-element first page is the detector AWS orders first for this account — in the recording the '...-b-' detector (anomaly-detector id ending 0002). Emulator: returns the '...-a-' detector (id ending 0001), i.e. it pages in local insertion order rather than AWS's ordering. Why: a client that pages with limit=1 (or any limit) enumerates the detector set in a different order than AWS, so first-page assertions and resumptions by nextToken visit different elements; with limit=1 the item a caller acts on is simply the wrong detector. Fix: the ListLogAnomalyDetectors handler's ordering/pagination over anomaly-detector state. Traces: logs-log-anomaly-detectors-limit-one-page#task#6.

Cause 5 of 5 — TestTransformer's parseToOCSF processor is a pass-through. AWS: Smithy: TestTransformer output transformedLogs: TransformedLogs; the parseToOCSF processor converts a supported source (here a VPC flow-log record) into an OCSF object. Recorded behavior: transformedEventMessage is an OCSF 1.1.0 JSON object — metadata.product {name 'Amazon VPC', feature.name 'Flowlogs', vendor_name 'AWS', version}, class_name 'Network Activity'/class_uid 4001, category_uid 4, severity_id 1, cloud.provider 'AWS' with the account uid, observables for src/dst IPs, src_endpoint/dst_endpoint, connection_info, traffic {packets, bytes}, time/time_dt/start_time/end_time pairs, activity_name 'Traffic'/activity_id 6, action 'Allowed'/action_id 1, type_uid 400106 — with the values taken from the input record. Emulator: transformedEventMessage is the INPUT line verbatim ('2 000000000000 eni-... 192.0.2.10 198.51.100.20 49152 443 6 10 840 1795470000 1795470060 ACCEPT OK') — no OCSF conversion at all. Why: a caller validating a parseToOCSF transformer sees its input echoed and concludes the transformer is a no-op or that OCSF output is unsupported; any downstream consumer expecting OCSF fields gets none. Fix: the parseToOCSF processor implementation used by TestTransformer/PutTransformer. Traces: logs-transformer-parse-to-ocsf-vpc-flow-record#task#1 (cluster also covers task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1; all five steps status 200 -> 200 with body divergences.

put-log-events-entity-attribute-count-bound#task#4 (PutLogEvents): $.rejectedEntityInfo: unexpected_present (expected None, got {'errorType': 'InvalidAttributes'}).

logs-insights-pointer-log-record-readback#task#6 (GetQueryResults): $.statistics.bytesScanned: expected 172.0, got 110.0.

#task#7 (GetLogRecord): $.logRecord.@data_format missing (expected 'Default'); @data_source_name missing (expected 'Unknown'); @data_source_type missing (expected 'Unknown'); @logGroupId and @logStreamId missing; @aws.account and @aws.region missing; forwardToken missing (expected 'f/hotstore:<base64 pointer>/s'); backwardToken missing (expected 'b/hotstore:<base64 pointer>/s').

logs-log-anomaly-detectors-limit-one-page#task#6 (ListLogAnomalyDetectors, limit=1): $.anomalyDetectors[0]: expected the detector with anomalyDetectorArn ...:anomaly-detector:00000000-0000-4000-8000-000000000002 / detectorName '...-adpg-b-...', got the one ending 000000000001 / '...-adpg-a-...'.

logs-transformer-parse-to-ocsf-vpc-flow-record#task#1 (TestTransformer): $.transformedLogs[0].transformedEventMessage: expected the OCSF 1.1.0 'Network Activity' JSON object (class_uid 4001, category_uid 4, type_uid 400106, metadata.product.name 'Amazon VPC', traffic {packets, bytes}, activity_id 6, action_id 1, ...), got the raw input line '2 000000000000 eni-0a1b2c3d4e5f60718 192.0.2.10 198.51.100.20 49152 443 6 10 840 1795470000 1795470060 ACCEPT OK'.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay: put-log-events-entity-attribute-count-bound#task#4; logs-insights-pointer-log-record-readback#task#6 and #task#7; logs-log-anomaly-detectors-limit-one-page#task#6; logs-transformer-parse-to-ocsf-vpc-flow-record#task#1.
3. Compare each 200 body against the recorded AWS body.
4. Observe an unexpected rejectedEntityInfo, an under-counted statistics.bytesScanned, a logRecord with no system fields or forward/backward tokens, a limit=1 page containing the wrong anomaly detector, and a parseToOCSF transform that echoes its input.
