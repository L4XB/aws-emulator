Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 683c23a9a13f7c5ab56ebfe42ccf6b05a200b4de

# xray: GetServiceGraph never settles on a just-reported service, so the telemetry-vs-trace pipeline contrast never reaches a verdict

> _Note: this issue was identified against the code base at commit `683c23a9a13f7c5ab56ebfe42ccf6b05a200b4de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
1 net-new root cause, grounded in the single failing check the suite lists under `### xray` that is marked neither ALREADY FILED nor OWNED (every other xray failure in this report carries an owning issue; xray is otherwise 204/205).

=== Cause 1 of 1: the service map of a window never comes to carry a service whose segment PutTraceSegments has just accepted, so a read that waits for it never settles ===
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json): `PutTraceSegments` (POST /TraceSegments, 200, input TraceSegmentDocuments required, output UnprocessedTraceSegments) is the trace ingest; `GetServiceGraph` (POST /ServiceGraph, 200, input StartTime/EndTime required + GroupName/GroupARN/NextToken, output Services/StartTime/EndTime/ContainsOldGroupVersions/NextToken, errors InvalidRequestException 400 / ThrottledException 429) is documented as retrieving "a document that describes services that process incoming requests, and downstream services that they call as a result" — so a service whose segment document was accepted in the queried window is a node of that document, reachable by `Service$Name` or any entry of `Service$Names`. `PutTelemetryRecords` (POST /TelemetryRecords, 200, EMPTY output, input Hostname/EC2InstanceId/ResourceARN/TelemetryRecords) is daemon telemetry only — the model publishes no telemetry reader at all — so a host that only uploads telemetry records is never a service-graph node. The two pipelines are separate: the traced host appears, the telemetry-only host does not.
Emulator: the check is killed with `Check timed out after 60.0s` without reaching ANY assertion. By that point the emulator has already accepted both writes (the check asserts `UnprocessedTraceSegments == []` on PutTraceSegments and HTTP 200 on PutTelemetryRecords, and neither assertion fired), so what it never produces is the state the check then blocks on: the traced service's name appearing among the node names GetServiceGraph reports for a window that contains the segment's `start_time`, paged through to completion. The absence assertion for the telemetry-only host also never fired, so the divergence observed here is the unsettled wait on the POSITIVE half of the contrast, not an invented telemetry node. Hypothesis: the window selection / derivation behind the read leaves a just-accepted root segment out of `Services` (a root segment carrying only `name`, `id`, `trace_id`, `start_time`, `end_time` and `http`, with no `parent_id`, no `origin` and no subsegments), so the read answers with a map that never comes to contain the reporting service and the poll cannot terminate.
Why: a client reads the service map to discover what it is talking to — every `Edge` names its downstream node by a `ReferenceId` that must resolve inside the same answer — so a map that omits a service the client has just reported makes the whole topology/latency-attribution path unusable: the client waits forever for a node that, on AWS, is there as soon as the segment is indexed, and cannot distinguish "not yet indexed" from "never will be".
Fix: the `GetServiceGraph` handler and the shared graph derivation it answers from — `services/service-com-amazonaws-xray-awsxray/src/ops/get_service_graph.rs` (window validation, group resolution, the `Services` it returns) and `services/service-com-amazonaws-xray-awsxray/src/state/graphs.rs` (`service_graph`, its half-open `[start, end)` segment selection and the node it builds per reported segment), together with the `PutTraceSegments` ingest that stores the segment the derivation reads. The telemetry store that `PutTelemetryRecords` writes must stay out of that derivation.
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
Suite: `### xray` 204/205 (100%), 1 failed.

xray.telemetry-only-host-absent-from-service-graph — verdict: mismatch.
Error detail, verbatim: `Error: Check timed out after 60.0s`.

Expected (AWS): after `PutTraceSegments` accepts one root segment document naming service A (`UnprocessedTraceSegments == []`) and `PutTelemetryRecords` accepts one well-formed `TelemetryRecord` reported by host B (HTTP 200), `GetServiceGraph` over a window containing the segment's `start_time` reports a node for A — by `Service$Name` or an entry of `Service$Names`, across every page — and reports no node for B, in that answer and in every re-read of the same window afterwards.

Actual (emulator): no assertion in the check is ever reached; the replay is killed after its budget with no graph answer satisfying "A is among the node names". The 60.0 s figure is the harness's per-check budget, a per-run value and not a requirement; the requirement is that a service whose segment was accepted becomes a node of the window's service map, and that a telemetry-only host never does. The service and host names in the check (`sim2real-behav-xray-traced-<hex>`, `sim2real-behav-xray-telonly-<hex>`), the instance id, the trace id and the timestamps are all per-run values that only fill the template.

## Steps to Reproduce
1. `GetTraceSegmentDestination` and, if needed, `UpdateTraceSegmentDestination(Destination='XRay')`, waiting until the destination reads `XRay`/`ACTIVE`.
2. `PutTraceSegments` with ONE root segment document: `{id: <16 hex>, name: '<traced-name>', trace_id: '1-<8 hex>-<24 hex>', start_time: <now-1.5>, end_time: <now>, http: {request: {method: 'GET', url: ...}, response: {status: 200}}}` — no `parent_id`, no `origin`, no subsegments. Assert `UnprocessedTraceSegments == []`.
3. `PutTelemetryRecords(EC2InstanceId='i-<17 hex>', Hostname='<telemetry-only-name>', ResourceARN='*', TelemetryRecords=[{Timestamp: <now>, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}])`. Assert HTTP 200.
4. Poll `GetServiceGraph(StartTime=<now-600>, EndTime=<now+300>)`, paging `NextToken` to exhaustion, and collect every `Services[].Name` plus every entry of `Services[].Names`: `<traced-name>` must be present, `<telemetry-only-name>` must be absent. The poll never settles on the emulator.
5. Re-replay check xray.telemetry-only-host-absent-from-service-graph.
