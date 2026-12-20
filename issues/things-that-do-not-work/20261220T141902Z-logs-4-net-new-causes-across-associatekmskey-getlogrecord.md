Issue-Source: trace-sweep-divergence
Issue-Trace: logs-associate-kms-key-resource-identifier-length-floor
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-associate-kms-key-resource-identifier-length-floor logs-insights-pointer-log-record-readback logs-insights-start-query-and-describe-workflow logs-log-group-query-discovery logs-osdocstat-traj-insights-query-audit-group logs-transformer-parse-to-ocsf-vpc-flow-record
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|AssociateKmsKey|4xx->4xx|$.__type
Issue-Key: logs|AssociateKmsKey|4xx->4xx|$.message
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@logStreamId
Issue-Key: logs|StartQuery|4xx->4xx|$.message
Issue-Key: logs|TestTransformer|2xx->2xx|$.transformedLogs[*].transformedEventMessage
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: fd15b172a6b8ad2c7f844806c27543a984740e48

# logs: 4 net-new causes across AssociateKmsKey, GetLogRecord, StartQuery and TestTransformer — wrong refusal type, synthetic @logStreamId, unsuffixed MalformedQueryException and an incomplete OCSF mapping

> _Note: this issue was identified against the code base at commit `fd15b172a6b8ad2c7f844806c27543a984740e48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateKmsKey

## Description
Four unrelated CloudWatch Logs divergences surfaced by the wire replay, bundled because they all belong to service `logs`. Each is its own root cause in its own component.

This bundle carries FOUR causes. A fixer must close all four.

Cause 1 of 4 — AssociateKmsKey refuses an empty `resourceIdentifier` with the wrong error type and an emulator-authored message.
AWS: Smithy services/service-com-amazonaws-cloudwatchlogs-logs-20140328 — AssociateKmsKey input member resourceIdentifier targets ResourceIdentifier with @length(min: 1, max: 2048) and @pattern ^[\w+=/:,.@\-\*]*$; the operation's modeled errors are InvalidParameterException, OperationAbortedException, ResourceNotFoundException and ServiceUnavailableException — ValidationException is NOT bound to this operation. A resourceIdentifier of length 0 violates the @length floor, and the recorded response is HTTP 400 with __type 'InvalidParameterException' and message "1 validation error detected: Value at 'resourceIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text of that message, exactly: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have length greater than or equal to ". Variable parts taken from the request and the model: the member name ('resourceIdentifier') and the modeled minimum (1).
Emulator: HTTP 400 (correct) but __type 'ValidationException' with message 'Failed to parse  to ARN' — an error type the model does not bind to AssociateKmsKey, carrying a message the service never emits (it is a downstream ARN-parse failure leaking out, with the empty value interpolated as an empty gap between 'parse' and 'to').
Why: a client catching InvalidParameterException (the only modeled constraint-violation error for this call) does not catch the emulator's ValidationException, so input-validation error handling breaks; and the message reveals nothing about which member failed or why, so no caller can repair the request from it.
Fix: AssociateKmsKey's input validation — the @length(min: 1) check on resourceIdentifier must run and raise InvalidParameterException with the standard "N validation error detected: ..." text BEFORE the handler attempts to parse the value as an ARN.
Traces: logs-associate-kms-key-resource-identifier-length-floor#task#3.

Cause 2 of 4 — GetLogRecord returns a freshly minted UUID in the record's @logStreamId field instead of a CloudWatch Logs stream identifier.
AWS: Smithy — GetLogRecord output logRecord targets LogRecord, a map<Field, Value>; the model does not constrain the individual keys, so the field's form is recorded behavior only. The recording pins $.logRecord.@logStreamId to a shape rather than a literal (so the literal id is explicitly NOT the requirement), and the value the emulator returns does not belong to that shape class: AWS's @logStreamId identifies the log stream the record was read from and is derived from that stream, not an RFC-4122 UUID.
Emulator: $.logRecord.@logStreamId is '25354323-525a-45e9-ae1a-f9d4f6bf7b49' — a random UUID v4. HTTP status is 200 as expected and every other logRecord field matched.
Why: a client that correlates an Insights @ptr readback back to its log stream (or that joins @logStreamId across records of the same stream) gets an identifier of the wrong form, and one that is not the stream it read from.
Fix: the GetLogRecord handler's logRecord projection — @logStreamId must be derived from the stream named by the decoded logRecordPointer, in the identifier form CloudWatch Logs uses, rather than generated per response.
Traces: logs-insights-pointer-log-record-readback#task#7.

Cause 3 of 4 — StartQuery's MalformedQueryException message omits the per-call AWSLogs suffix.
AWS: Smithy — StartQuery models MalformedQueryException (errorKind client, httpError 400, defaulted) with members queryCompileError and message; the model does not state the text, so the message is recorded behavior only. In the recordings the Error.Message of a refused StartQuery is the compiler diagnostic followed, in the same string, by the fixed suffix " (Service: AWSLogs; Status Code: ", "; Error Code: ", "; Request ID: ", "; Proxy: null)". Variable parts taken from the refusal and the call: the status code (400), the error code (MalformedQueryException) and this call's 36-character request id. The leading diagnostic is itself variable — here it is the compiler's "unexpected symbol found <token> at line <n> and position <p>" form, whose token comes from the query text and whose line/position are offsets into the service's rewritten query.
Emulator: HTTP 400 is correct and the diagnostic sentence is correct, but the message ends there: 'unexpected symbol found abc at line 1 and position 114', with no suffix at all.
Why: the per-call request id is exposed nowhere else on this error, which is why AWS embeds it in the message; a client, CLI user or support path that scrapes 'Error Code:' / 'Request ID:' out of an Insights refusal finds nothing, and any exact-message comparison fails.
Fix: the single serializer that turns a query-compile diagnostic into MalformedQueryException.message for the CloudWatch Logs query operations — it must append the "(Service: AWSLogs; Status Code: <status>; Error Code: <code>; Request ID: <this call's request id>; Proxy: null)" suffix.
Traces: logs-insights-start-query-and-describe-workflow#task#4 (also logs-log-group-query-discovery#task#6 and logs-osdocstat-traj-insights-query-audit-group#task#7). Related but not covering: open issue 20261220T035158Z-logs-reopens-every-malformedqueryexception-from-startquery-still-omits-the.md describes this same missing suffix but is grounded in the behavioral suite and carries none of these wire replay keys, so these three fixture steps are not gated by it; also related, not covering: 20261217T032104Z-logs-5-net-new-causes-malformedqueryexception-messages-for.md (diagnostic sentence itself wrong) and 20261217T032104Z-logs-startquery-accepts-syntactically-malformed-insights-queries-unbalanced.md (queries accepted rather than refused).

Cause 4 of 4 — TestTransformer's parseToOCSF VPC-flow mapping emits an incomplete OCSF 1.1.0 Network Activity record and mis-populates dst_endpoint.interface_uid.
AWS: Smithy — TestTransformer input {transformerConfig: Processors (required, 1..20), logEventMessages (required, 1..50)}, output transformedLogs; the transformed message text is recorded behavior only. For a VPC flow-log v2 record the recorded transformedEventMessage is a complete OCSF 1.1.0 Network Activity object carrying, in addition to metadata/cloud/src_endpoint/dst_endpoint: class_name 'Network Activity', class_uid 4001, category_name 'Network Activity', category_uid 4, severity_id 1, severity 'Informational', observables for the source and destination IPs (type 'IP Address', type_id 2), connection_info {protocol_num, tcp_flags, protocol_ver, boundary, boundary_id, direction, direction_id}, status_code 'OK', traffic {packets, bytes}, time / time_dt / start_time / start_time_dt / end_time / end_time_dt, activity_name 'Traffic', activity_id 6, action 'Allowed', action_id 1, disposition 'Allowed', type_name 'Network Activity: Traffic', type_uid 400106 and unmapped. dst_endpoint.interface_uid is null for the destination (the ENI belongs to the source endpoint only).
Emulator: HTTP 200 and the metadata/cloud/src_endpoint members are produced, but the classification and enrichment members above are absent from the emitted JSON, and dst_endpoint.interface_uid is set to the SAME ENI id as src_endpoint.interface_uid instead of null. The numeric and timestamp values quoted in the recording (packets, bytes, the epoch millis) are request-derived and are not themselves the requirement; the absent members and the wrongly copied interface_uid are.
Why: OCSF consumers key on class_uid/category_uid/activity_id/type_uid and read traffic, connection_info and the time members; a record missing them is not a valid OCSF 1.1.0 Network Activity event and is dropped or misclassified downstream, and the copied destination interface_uid falsely attributes the source ENI to the remote endpoint.
Fix: the TestTransformer parseToOCSF processor's VPC-flow mapping (the serializer that builds the OCSF object) — it must emit the full classification/enrichment member set and leave dst_endpoint.interface_uid unset when the flow record names only a source ENI.
Traces: logs-transformer-parse-to-ocsf-vpc-flow-record#task#1 (also #task#2).

## Evidence
Replay against the emulator, trace set simparity-wire-aws-v1.

Cause 1 — fixture logs-associate-kms-key-resource-identifier-length-floor, step task#3, operation AssociateKmsKey. expected_status 400, actual_status 400.
  $.__type: expected 'InvalidParameterException', got 'ValidationException'
  $.message: expected "1 validation error detected: Value at 'resourceIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1", got 'Failed to parse  to ARN'

Cause 2 — fixture logs-insights-pointer-log-record-readback, step task#7, operation GetLogRecord. expected_status 200, actual_status 200.
  $.logRecord.@logStreamId: expected a shape-pinned stream identifier (recorded as '<shaped-not-asserted>', i.e. the literal value is not the requirement — the form is), got '25354323-525a-45e9-ae1a-f9d4f6bf7b49' (an RFC-4122 UUID v4). All other logRecord members matched.

Cause 3 — fixture logs-insights-start-query-and-describe-workflow, step task#4, operation StartQuery. expected_status 400, actual_status 400. Also affected: logs-log-group-query-discovery#task#6, logs-osdocstat-traj-insights-query-audit-group#task#7.
  $.message: expected the shape-pinned suffixed form '<diagnostic> (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <36-char request id>; Proxy: null)', got 'unexpected symbol found abc at line 1 and position 114' with no suffix. Status 400 and the error code were correct.

Cause 4 — fixture logs-transformer-parse-to-ocsf-vpc-flow-record, step task#1, operation TestTransformer. expected_status 200, actual_status 200. Also affected: #task#2.
  $.transformedLogs[0].transformedEventMessage:
  expected (abridged) {"metadata":{...,"version":"1.1.0"},"class_name":"Network Activity","class_uid":4001,"category_name":"Network Activity","category_uid":4,"severity_id":1,"severity":"Informational","cloud":{...},"observables":[{"name":"dst_endpoint.intermediate_ips[]","value":"198.51.100.20","type":"IP Address","type_id":2},{"name":"src_endpoint.intermediate_ips[]","value":"192.0.2.10","type":"IP Address","type_id":2}],"src_endpoint":{"port":49152,"svc_name":null,"ip":null,"intermediate_ips":["192.0.2.10"],"interface_uid":"eni-0a1b2c3d4e5f60718"},"dst_endpoint":{"port":443,"svc_name":null,"ip":null,"intermediate_ips":["198.51.100.20"],"interface_uid":null},"connection_info":{"protocol_num":6,"tcp_flags":null,"protocol_ver":null,"boundary":null,"boundary_id":99,"direction":"Unknown","direction_id":99},"status_code":"OK","traffic":{"packets":10,"bytes":840},"time":...,"time_dt":...,"start_time":...,"start_time_dt":...,"end_time_dt":...,"end_time":...,"activity_name":"Traffic","activity_id":6,"action":"Allowed","action_id":1,"disposition":"Allowed","type_name":"Network Activity: Traffic","type_uid":400106,"unmapped":null}
  got (abridged) {"metadata":{...,"version":"1.1.0"},"cloud":{...},"src_endpoint":{"interface_uid":"eni-0a1b2c3d4e5f60718","ip":null,"intermediate_ips":["192.0.2.10"],"port":49152,"svc_name":null},"dst_endpoint":{"interface_uid":"eni-0a1b2c3d4e5f60718","ip":null,"intermediate_ips":...}  — i.e. class_name/class_uid, category_name/category_uid, severity/severity_id, observables, connection_info, status_code, traffic, the time members, activity_*, action/action_id, disposition, type_name/type_uid and unmapped are all absent, and dst_endpoint.interface_uid carries the source ENI instead of null.

## Steps to Reproduce
Cause 1 (AssociateKmsKey):
1. Call logs.AssociateKmsKey with a valid kmsKeyId and resourceIdentifier='' (empty string, length 0, below the modeled @length min of 1).
2. AWS answers HTTP 400 with __type InvalidParameterException and message "1 validation error detected: Value at 'resourceIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1".
3. The emulator answers HTTP 400 with __type ValidationException and message 'Failed to parse  to ARN'. Re-replay logs-associate-kms-key-resource-identifier-length-floor#task#3.

Cause 2 (GetLogRecord):
1. Create a log group and stream, put an event, run an Insights query that returns @ptr, and call logs.GetLogRecord with that pointer.
2. Inspect logRecord['@logStreamId']: the emulator returns a random UUID v4 ('25354323-525a-45e9-ae1a-f9d4f6bf7b49' in this replay) rather than an identifier derived from the stream the pointer names. Re-replay logs-insights-pointer-log-record-readback#task#7.

Cause 3 (StartQuery):
1. Create a log group, then call logs.StartQuery against it with a queryString the Insights compiler refuses on an unexpected symbol (the fixture's query refuses at 'abc', line 1, position 114).
2. The raised ClientError has Code MalformedQueryException and HTTP 400 (both correct) but Message 'unexpected symbol found abc at line 1 and position 114'.
3. AWS's Message is that same sentence followed by ' (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <this call's 36-char request id>; Proxy: null)'. Re-replay logs-insights-start-query-and-describe-workflow#task#4, logs-log-group-query-discovery#task#6 and logs-osdocstat-traj-insights-query-audit-group#task#7.

Cause 4 (TestTransformer):
1. Call logs.TestTransformer with transformerConfig containing a parseToOCSF processor configured for VPC flow logs (eventSource VPCFlow, ocsfVersion V1_1) and logEventMessages containing one version-2 VPC flow-log line.
2. Parse transformedLogs[0].transformedEventMessage as JSON: class_name, class_uid, category_name, category_uid, severity, severity_id, observables, connection_info, status_code, traffic, time/time_dt/start_time/start_time_dt/end_time/end_time_dt, activity_name, activity_id, action, action_id, disposition, type_name, type_uid and unmapped are all missing, and dst_endpoint.interface_uid equals src_endpoint.interface_uid instead of being null.
3. Re-replay logs-transformer-parse-to-ocsf-vpc-flow-record#task#1 and #task#2.
