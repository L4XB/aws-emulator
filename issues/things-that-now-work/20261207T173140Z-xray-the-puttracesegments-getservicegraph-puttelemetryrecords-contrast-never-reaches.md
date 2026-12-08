Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Commit: b03be0c8acebc54b0dbb0db25597150e4346a746

# xray: the PutTraceSegments → GetServiceGraph / PutTelemetryRecords contrast never reaches a verdict — the telemetry-vs-trace pipeline separation check is cut off inside its GetServiceGraph poll

> _Note: this issue was identified against the code base at commit `b03be0c8acebc54b0dbb0db25597150e4346a746`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
1 net-new root cause, grounded in the one failing check the suite lists under `### xray` that is marked neither ALREADY FILED nor OWNED (the other 7 xray failures in this run are all ALREADY FILED, blocked by the unimplemented `PutResourcePolicy` stub). The xray service is bootstrapped and answering (162/170 xray checks pass in this run), so this is a fidelity finding, not a bootstrap gap.

RELATED, NOT COVERING: the open issue 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md lists this check id in its Issue-Trace-Ids (its Cause 1, 'GetServiceGraph never reports a submitted segment's service'), but it was filed against corpus simparity-behavioral-ga-prod-v1 at commit ca5695af and its replay key for this check is `run#16|Timeout|time.sleep(20)`, which is not this run's key — the suite therefore does NOT mark this check OWNED, so it is filed here. A fixer should treat the two as the same area and close them together if one fix covers both. 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers the trace-segment-destination singleton the check's pin helper uses; at this commit the default destination is `XRay`/`ACTIVE` and the activation span is 500 ms, so the pin is not what consumes the budget.

Cause 1 of 1: the submitted-segment → service-graph → telemetry-absence lifecycle never completes.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json): `PutTraceSegments` POST /TraceSegments, success 200, output `UnprocessedTraceSegments` (empty when every document was accepted); `PutTelemetryRecords` POST /TelemetryRecords, success 200, input `EC2InstanceId` (len 0..20), `Hostname` (len 0..255), `ResourceARN` (len 0..500), `TelemetryRecords` required, output models NO members; `GetServiceGraph` POST /ServiceGraph, success 200, required `StartTime`/`EndTime`, output `Services` -> ServiceList of Service{Name, Names, Type, State, Edges, SummaryStatistics}, paginated by `NextToken` over `Services`, modeled errors only `InvalidRequestException` (400) and `ThrottledException` (429). Recorded behavior for the derivation itself (the model does not state it): a segment PutTraceSegments accepted becomes a service-graph node for any window containing its `start_time` — its `name` appears either as a node's `Name` or as an entry of some node's `Names` — within seconds of ingest, and keeps appearing while the queried window covers it; a host that submitted ONLY PutTelemetryRecords never becomes a node in that window or in any later one, because telemetry upload and segment ingest are separate pipelines and the service map is derived from segments alone.
Emulator: suite verdict `mismatch`, `Error: Check timed out after 60.0s` — the check is killed without reaching a verdict. It asserts the two ingest answers BEFORE it polls (PutTraceSegments `UnprocessedTraceSegments == []`, PutTelemetryRecords HTTP 200), so both ingest calls answered; it then pages GetServiceGraph over [now-600s, now+300s] (up to 30 pages per probe, 15 s apart) until the traced segment's `name` is among the collected `Name`/`Names` values, and after that re-pages the same window repeatedly for a bounded re-check window asserting the telemetry-only hostname is still absent and the traced name still present. The emulator does not carry that lifecycle to completion inside the replay budget. Hypothesis (the replay output reports only the timeout, so it does not localise the stall): either the traced service never becomes a graph node at all — GetServiceGraph deriving no node for a segment it just accepted, which is exactly the shape of the related open issue's Cause 1 — or the node does appear and the budget is spent in the check's own bounded re-check window; a fixer must rule out the first by replaying the check id below and reading the first probe's `Services` list. Nothing in the window is out of bounds for the emulator's own validation (span 15 min, end 300 s in the future, both inside the handler's published window limits), so a refusal is not what is happening.
Why: the service map is X-Ray's primary aggregate read. If a submitted segment's service never becomes a node, a client that ingests segments and then reads GetServiceGraph to discover topology, latency and fault statistics sees a graph that is missing the services it just reported, and cannot distinguish 'no traffic' from 'the graph is not derived'; and the inverse guarantee the check measures — that a PutTelemetryRecords-only host is NOT drawn as a node — is never even observable, so an emulator that conflated the two pipelines would go unnoticed.
Fix: the GetServiceGraph handler and the graph derivation it reads (services/service-com-amazonaws-xray-awsxray/src/ops/get_service_graph.rs and services/service-com-amazonaws-xray-awsxray/src/state/graphs.rs) together with the segment store PutTraceSegments writes — a segment accepted by PutTraceSegments must be reachable as a node (`Name`, or an entry of `Names`) of the very next GetServiceGraph whose window contains its `start_time`, while a source that only submitted telemetry records must never be, and the read must answer each paged probe promptly so the contrast can be observed.
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
Suite: `xray 162/170 (95%) 8 failed`; 7 of those 8 are ALREADY FILED (blocked by the unimplemented `PutResourcePolicy` scaffold stub), leaving this one.

Failing check: [mismatch] xray.telemetry-only-host-absent-from-service-graph — `Error: Check timed out after 60.0s`.

What the check does, in order (from the replayed source): pins the account trace-segment destination to `XRay` (GetTraceSegmentDestination must read ACTIVE); PutTraceSegments with one well-formed root segment document {id: <16 hex>, name: <traced service name>, trace_id: 1-<8 hex>-<24 hex>, start_time: now-1.5, end_time: now, http.request.method GET / http.request.url / http.response.status 200} and asserts `UnprocessedTraceSegments == []`; PutTelemetryRecords(EC2InstanceId='i-<17 hex>', Hostname=<telemetry-only hostname>, ResourceARN='*', TelemetryRecords=[{Timestamp, SegmentsReceivedCount 5, SegmentsSentCount 5, SegmentsSpilloverCount 0, SegmentsRejectedCount 0}]) and asserts HTTP 200; then pages GetServiceGraph(StartTime=now-600s, EndTime=now+300s) collecting every Services[*].Name and every Services[*].Names[*].

Expected (AWS): the traced segment's `name` is present among those collected names on an early probe, and the telemetry-only hostname is absent from them then and on every later probe of the same window. The generated service name, the generated hostname, the instance id, the trace/segment ids and the poll budgets are per-run values; the requirement is the contrast — segment ingest populates the map, telemetry upload does not.

Actual (mismatch): the check never completes; it is cut off at the replay ceiling with no assertion result reported after the two ingest assertions, so no GetServiceGraph answer is reported as containing the traced service and the absence half of the contrast is never graded. The 60 s ceiling itself is a harness/per-run value, not a requirement; what is filed is that the lifecycle does not reach its verdict against this emulator.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and xray answers (162/170 xray checks pass).
2. xray.get_trace_segment_destination() — confirm Destination 'XRay', Status 'ACTIVE' (no switch needed).
3. xray.put_trace_segments(TraceSegmentDocuments=[json.dumps({'id': '<16 hex>', 'name': 'probe-traced', 'trace_id': '1-<8 hex of now>-<24 hex>', 'start_time': now-1.5, 'end_time': now, 'http': {'request': {'method': 'GET', 'url': 'https://example.invalid/traced'}, 'response': {'status': 200}}})]) — observe UnprocessedTraceSegments == [].
4. xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='probe-telonly', ResourceARN='*', TelemetryRecords=[{'Timestamp': now, 'SegmentsReceivedCount': 5, 'SegmentsSentCount': 5, 'SegmentsSpilloverCount': 0, 'SegmentsRejectedCount': 0}]) — observe HTTP 200.
5. Page xray.get_service_graph(StartTime=now-600, EndTime=now+300) following NextToken, collecting every Services[*].Name and Services[*].Names[*]. Expected: 'probe-traced' present, 'probe-telonly' absent. Repeat the paged read a few times over the following minutes and confirm 'probe-traced' stays present and 'probe-telonly' never appears, each read answering promptly.
6. Re-replay check xray.telemetry-only-host-absent-from-service-graph and confirm it reaches a verdict within the harness budget.

## Resolution (cause 1 declined: the only difference is the check's own per-run poll budget)

The report's first hypothesis is ruled out, as the two earlier cycles of this same check id already
ruled it out (`issues/things-that-now-work/20261125T193309Z-xray-getservicegraph-a-service-whose-segment-puttracesegments-just.md`
and `issues/things-that-now-work/20261204T114033Z-xray-the-telemetry-vs-trace-pipeline-separation-check.md`):
a segment `PutTraceSegments` accepts is a node of the very first `GetServiceGraph` whose window holds
its `start_time` — `Name` set, the paged walk ending by itself — and no value `PutTelemetryRecords`
stored is ever a node. `tests/all/service_map_reachability.rs`,
`tests/all/service_map_read_is_repeatable.rs`, `tests/all/service_map_sdk_client_walk.rs` and
`tests/all/service_map_across_the_destination_pin.rs` pin that over a crowded account, over every
shape of window, over an SDK paginator's own walk and across the account trace-segment destination
state this check's pinning helper leaves behind.

What is left is arithmetic in the harness, not a response difference: the presence poll is satisfied
by its first read, and the absence watch that follows then sleeps 2 s per re-check over its own
multi-minute budget, while the replay ceiling is 60.0 s. No status, error code, error message or body
this service answers can buy the check its verdict — against AWS the same check spent 25-65 s on the
presence poll alone — so the cause is declined as the per-run value it is.

What landed is the rule one level more general than the cited pair of operations, which no suite
covered yet: `tests/all/telemetry_source_is_no_part_of_a_derived_read.rs` pins that NO read derived
from the stored segment documents — the service map of a window, the graph of a trace, the trace
summaries of a window, the stored documents of a trace, the time series of a named entity — reports a
value that only ever identified a telemetry reporting source, under each reporter member and all
three at once, while each of those reads does report the service a stored segment named and the
summaries report the instance, zone and resource ARN the DOCUMENT named. The page walk the suite
reads every one of them through is the shared wire harness's one walk
(`tests/all/xray_wire.rs::Xray::paged`), which the service-map walk beside it now delegates to.
