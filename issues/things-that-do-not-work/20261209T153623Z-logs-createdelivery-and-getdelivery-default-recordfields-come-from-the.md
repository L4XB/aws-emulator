Issue-Source: trace-sweep-divergence
Issue-Trace: logs-agentcore-traj-rewire-delivery-for-deleted-runtime
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-agentcore-traj-rewire-delivery-for-deleted-runtime logs-deliveries-paged-by-source
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|CreateDelivery|2xx->2xx|$.delivery.recordFields[*]
Issue-Key: logs|GetDelivery|2xx->2xx|$.delivery.recordFields[*]
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# CreateDelivery and GetDelivery default recordFields come from the wrong configuration template

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDelivery

## Description
3 causes with one shared fault: when CreateDelivery is called WITHOUT recordFields, the emulator must default them from the configuration template that matches the delivery source's (service, logType, resourceType, deliveryDestinationType). It instead fills them from a different template's field list, so $.delivery.recordFields is the wrong set in the wrong order, and GetDelivery reads the stored wrong value back.

AWS (all causes): Smithy: CreateDelivery input recordFields: RecordFields (list, length 0..128, optional) -> output Delivery.recordFields; DescribeConfigurationTemplates publishes ConfigurationTemplate.defaultDeliveryConfigValues.recordFields, documented as 'the default value of each property within a delivery's configuration, if it is not specified in the request'. So the requirement is: omitted recordFields default EXACTLY to the matching template's defaultDeliveryConfigValues.recordFields, element for element and in that order. The specific field lists are published reference data (recorded behavior only); the recordings are authoritative.

Why (all causes): a client that creates a delivery without recordFields and then reads it back sees a field list AWS never produces — fields that do not exist for that log type (e.g. 'operation_name'/'duration_ms' instead of 'session_id'/'span_id', or camelCase Insights-query fields instead of the snake_case query-log fields), and a list of the wrong length. Consumers that key the delivered record layout off delivery.recordFields parse the wrong columns, and a subsequent UpdateDeliveryConfiguration round-trip carries the wrong defaults forward.

Fix (all causes): the CreateDelivery handler's default-resolution step (the lookup that selects a configuration template for the delivery source and copies defaultDeliveryConfigValues.recordFields), and the delivery state it persists — GetDelivery only re-serializes it.

Cause 1 of 3: CreateDelivery for a bedrock-agentcore trajectory delivery source. AWS: recordFields default to [..., 'account_id', 'request_id', 'session_id', 'span_id', 'trace_id', 'service_name', 'operation', 'request_payload', 'response_payload', 'resource', 'attributes', 'timeUnixNano', 'severityNumber', 'severityText', 'body', 'traceId', 'spanId'] — 19 elements from index 2. Emulator: from index 2 it emits ['request_id','operation_name','operation_type','start_time','end_time','duration_ms','account_id','request','response','trace_id','span_id','resource','attributes','timeUnixNano','severityNumber','severityText','body','traceId','spanId'] — a different template's list, two elements longer (extra entries at [19],[20]). Traces: logs-agentcore-traj-rewire-delivery-for-deleted-runtime#task#5 (cluster also covers task#6).

Cause 2 of 3: GetDelivery reads the same delivery back with the same wrong recordFields, confirming the wrong list is persisted rather than only mis-serialized on create. Traces: logs-agentcore-traj-rewire-delivery-for-deleted-runtime#task#7.

Cause 3 of 3: CreateDelivery for a CloudWatch Logs query-log delivery source. AWS: recordFields default to the snake_case query-log list ['resource_arn','event_timestamp','create_time','log_type','query_id','account_id','principal_arn','status','bytes_scanned','records_scanned','records_matched','estimated_bytes_skipped','estimated_records_skipped','query_duration_ms','start_time','end_time','log_group_names','log_group_count','query_text','error_message','client_info','query_source','query_language'] (23 elements). Emulator: emits a 13-element camelCase list ['eventTimestamp','accountId','queryId','queryLanguage','queryString','status','logGroups','startTime','endTime','recordsScanned','recordsMatched','bytesScanned','executionDurationMillis'] — every element diverges and indices 13..22 are missing. Traces: logs-deliveries-paged-by-source#setup#6 (cluster also covers setup#7).

This defect is upstream of the catalog issues filed as 'DescribeConfigurationTemplates omits and reorders vended-log templates...' — those report the catalog READ; these three report the defaults actually applied to a delivery. Neither of those issues carries these steps' replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1; all steps status 200 -> 200 with body divergences.

logs-agentcore-traj-rewire-delivery-for-deleted-runtime#task#5 (CreateDelivery): $.delivery.recordFields[2]: expected 'account_id', got 'request_id'; [3] expected 'request_id', got 'operation_name'; [4] expected 'session_id', got 'operation_type'; [5] expected 'span_id', got 'start_time'; [6] expected 'trace_id', got 'end_time'; [7] expected 'service_name', got 'duration_ms'; [8] expected 'operation', got 'account_id'; [9] expected 'request_payload', got 'request'; [10] expected 'response_payload', got 'response'; [11] expected 'resource', got 'trace_id'; [12] expected 'attributes', got 'span_id'; [13]..[18] shifted by one; [19] extra (got 'traceId'); [20] extra (got 'spanId').

#task#7 (GetDelivery): identical recordFields divergence on read-back.

logs-deliveries-paged-by-source#setup#6 (CreateDelivery): $.delivery.recordFields[0]: expected 'resource_arn', got 'eventTimestamp'; [1] expected 'event_timestamp', got 'accountId'; [2] expected 'create_time', got 'queryId'; ... [12] expected 'estimated_records_skipped', got 'executionDurationMillis'; [13]..[22] missing (expected 'query_duration_ms','start_time','end_time','log_group_names','log_group_count','query_text','error_message','client_info','query_source','query_language', got None).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture logs-agentcore-traj-rewire-delivery-for-deleted-runtime steps task#5 and task#7, and fixture logs-deliveries-paged-by-source step setup#6.
3. Each calls CreateDelivery with no recordFields member (then GetDelivery for task#7) and compares $.delivery.recordFields with the recorded AWS value.
4. Observe a different field list, in a different order and of a different length, than the matching configuration template's defaultDeliveryConfigValues.recordFields.
