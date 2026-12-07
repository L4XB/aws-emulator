Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Commit: fc0a6e62ca97eb0d027a051ecba60c58c173a391

# xray: the telemetry-vs-trace pipeline separation check never completes — GetServiceGraph does not report a just-accepted segment's service within the replay ceiling

> _Note: this issue was identified against the code base at commit `fc0a6e62ca97eb0d027a051ecba60c58c173a391`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
ONE net-new root cause in the X-Ray service (the failing check carries SERVICES = ['xray']). xray is bootstrapped and answering (161/170 xray checks pass in this run), so this is a fidelity finding, not a bootstrap gap. The check is NOT marked ALREADY FILED and NOT marked OWNED in this replay report.

RELATED, NOT COVERING: open issue 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md describes the same subject matter in its Cause 1 (GetServiceGraph never reporting a submitted segment's service) and even lists this check id, but its replay key for it (`xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(20)`) is from corpus simparity-behavioral-ga-prod-v1 and does not match this corpus' check body (the blocking sleeps here are `time.sleep(interval_s)` in the 900 s graph poll and `time.sleep(2)` in the 240 s absence re-check loop), which is why the suite does not mark this failure owned. Also related, not covering: 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers the trace-segment-destination singleton used by this check's pinning helper.

Cause 1 of 1: a service whose segment PutTraceSegments has just accepted does not become a readable GetServiceGraph node, so the telemetry-vs-trace separation contrast is never observable.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetServiceGraph with required StartTime/EndTime, success 200, output Services -> ServiceList of Service{Name, Names, Type, State, Edges, SummaryStatistics, ...}, NextToken paging, and only InvalidRequestException (400) and ThrottledException (429) as errors; the model documents the graph as describing 'services that process incoming requests'. Recorded behavior: a segment accepted by PutTraceSegments makes its `name` appear — as a node Name or as an entry of some node's Names alias list — in a fully paginated GetServiceGraph over a window containing the segment's start_time, while a host that only submitted PutTelemetryRecords never becomes a node (the telemetry and trace pipelines are separate). PutTelemetryRecords answers 200 with an empty body either way.
Emulator: the check asserts PutTraceSegments accepted the segment (UnprocessedTraceSegments == []) and that PutTelemetryRecords returned HTTP 200, then blocks: it never gets past its polling of a fully paginated GetServiceGraph over [now-600 s, now+300 s] for the traced service name (the check's own budget is 900 s, then a 240 s absence re-check loop) and is cut off by the suite at 'Check timed out after 60.0s'. Because the poll is never satisfied, the assertion this check exists for — that the telemetry-only hostname is absent from the graph — is never even reached, so the emulator is not demonstrating the separation at all.
Why: the service map is X-Ray's primary aggregate read. A client that submits segments and then reads GetServiceGraph to discover topology, latency and fault statistics cannot tell 'no traffic in this window' from 'the graph is not derived from my segments', so dependency discovery, console-style maps and any alarm or diagnosis built on the service map are blind. Conversely, any conflation of the telemetry pipeline into the graph would invent topology real X-Ray never draws, and that cannot be ruled out while the positive half of the contrast never lands.
Fix: the GetServiceGraph handler and the graph derivation it reads (services/service-com-amazonaws-xray-awsxray/src/ops/get_service_graph.rs, services/service-com-amazonaws-xray-awsxray/src/state/graphs.rs, and the trace store in services/service-com-amazonaws-xray-awsxray/src/state.rs): a window selection and node projection that makes a segment stored by PutTraceSegments visible as a node keyed by its segment `name` for any window containing its start_time, reachable within the paging walk a client makes, and that keeps PutTelemetryRecords' per-source store out of the node set. Note for the fixer: this check's absence re-check loop runs 240 s of its own wall clock after the poll succeeds, so verify the fix by reproducing the probe below directly as well as by re-replaying the check id.
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
xray.telemetry-only-host-absent-from-service-graph — suite verdict `mismatch`, Error: 'Check timed out after 60.0s'. The check (SERVICES = ['xray'], GROUP = 'trace-data-plane') pins the account trace-segment destination to 'XRay' via get_trace_segment_destination/update_trace_segment_destination, submits one root segment {id: <16 hex>, name: 'sim2real-behav-xray-traced-<6 hex>', trace_id: '1-<8 hex>-<24 hex>', start_time: now-1.5, end_time: now, http:{request:{method:'GET',url:'https://example.invalid/traced'},response:{status:200}}} and asserts UnprocessedTraceSegments == [], then calls put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='sim2real-behav-xray-telonly-<6 hex>', ResourceARN='*', TelemetryRecords=[{Timestamp: now, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}]) and asserts HTTPStatusCode == 200. It then enters `_poll_until(lambda: _graph_names(xr, now-600, time.time()+300), lambda names: traced_name in names, timeout_s=900, interval_s=15, description='the traced service present in the service graph')`, where _graph_names pages get_service_graph (up to 30 pages) collecting every Services[*].Name plus every Services[*].Names[*].
Expected: the traced name present in that name set (HTTP 200 graph response), and the telemetry-only hostname absent from it, held over the subsequent re-check loop.
Observed: the check makes no further progress and is cut off at the 60 s replay ceiling, with no assertion satisfied past PutTelemetryRecords; the absence assertion the check exists for is never evaluated. No non-2xx and no error code was reported for any individual call, so the divergence is in what the graph read CONTAINS, not in how it is refused.
Supporting reading of the checkout (file/line citations only): services/service-com-amazonaws-xray-awsxray/src/ops/get_service_graph.rs:191-284 validates the window, resolves the group filter and derives Services via crate::state::service_graph; services/service-com-amazonaws-xray-awsxray/src/state/graphs.rs:538-578 selects segments by `start_time >= start && start_time < end`; services/service-com-amazonaws-xray-awsxray/src/state.rs:2568 (TraceRecord::touches_window) pre-filters traces the same way; MAX_WINDOW_FUTURE_SKEW_SECONDS is 24 h (state.rs:758) so the +300 s end bound is not refused, and DESTINATION_ACTIVATION_SPAN is 500 ms (state.rs:584) so the destination pin is not what consumes the budget. Hypothesis: the unmet condition is therefore graph CONTENT or the latency of deriving/paging it, not a refusal of the window or of the destination switch.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and that the xray service answers (161/170 xray checks pass).
2. xray.get_trace_segment_destination() and, if needed, xray.update_trace_segment_destination(Destination='XRay'); poll until Status == 'ACTIVE'.
3. xray.put_trace_segments(TraceSegmentDocuments=[json.dumps({'id': <16 hex>, 'name': 'svc-probe-<hex>', 'trace_id': '1-<8 hex>-<24 hex>', 'start_time': now-1.5, 'end_time': now, 'http': {'request': {'method': 'GET', 'url': 'https://example.invalid/traced'}, 'response': {'status': 200}}})]) — observe UnprocessedTraceSegments == [].
4. xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='telonly-<hex>', ResourceARN='*', TelemetryRecords=[{'Timestamp': now, 'SegmentsReceivedCount': 5, 'SegmentsSentCount': 5, 'SegmentsSpilloverCount': 0, 'SegmentsRejectedCount': 0}]) — observe HTTP 200.
5. Page xray.get_service_graph(StartTime=now-600, EndTime=now+300) following NextToken and collect every Services[*].Name and Services[*].Names[*]. Expected: 'svc-probe-<hex>' present and 'telonly-<hex>' absent. Observed in replay: the traced name never becomes present within the check's poll, so the check is cut off at the 60 s ceiling.
6. Re-replay xray.telemetry-only-host-absent-from-service-graph to confirm the fix, and additionally run step 5 directly, because that check spends a further 240 s of its own wall clock on the absence re-check loop after the poll succeeds.

## Resolution (cause 1 declined: the probe is already served, including across the destination pin this check performs)

The probe this report asks a fixer to gate on (Steps to Reproduce 5) does NOT reproduce on this
build. A segment `PutTraceSegments` accepted is a node of the window `[start-600, now+300]` from the
FIRST read onwards — `Name` set, `Root` true, `State` `active` — the paginated walk ends by itself
within one page of that map, and no value `PutTelemetryRecords` stored (`Hostname`, `EC2InstanceId`,
`ResourceARN`) is ever a node `Name` or one of a node's `Names`:

* `tests/all/service_map_reachability.rs` pins the presence, the window selection and the
  telemetry-only absence over a crowded account and over every shape of window;
* `tests/all/service_map_read_is_repeatable.rs` pins the first read after the ingest and the
  identity of the map across repeated reads of one window;
* `tests/all/service_map_sdk_client_walk.rs` pins the same rule over an AWS SDK client's own
  paginator, which is the path this check reads through; and
* `tests/all/service_map_across_the_destination_pin.rs`, added for this report, pins it across the
  account trace-segment destination state this check's pinning helper leaves behind — nothing
  configured, a settled switch to the delivering destination, a switch whose activation is still
  owed, and the default pinned BACK after a settled switch away from it — each read as many times
  over as the check's watch reads it while the daemon keeps uploading telemetry. The map walk and
  the wait for a configured switch to take effect moved into the crate's shared wire harness
  (`tests/all/xray_wire.rs`) rather than being re-pasted into the new suite.

What the recorded unit still reports is `Check timed out after 60.0s`, and that is arithmetic rather
than a response difference, as the two earlier cycles of this same check id already measured against
the booted emulator (`issues/things-that-now-work/20261120T135946Z-xray-the-telemetry-trace-pipeline-separation-is-unobservable.md`
and `issues/things-that-now-work/20261125T193309Z-xray-getservicegraph-a-service-whose-segment-puttracesegments-just.md`):
the presence poll is satisfied by its first read, ~15 ms after the ingest answered, and the absence
watch that follows then owes 2 s of sleeping per re-check — 60.0 s of wall clock for its thirty of
them, and more on the 240 s reading of the loop in this corpus' check body — while the replay ceiling
is 60.0 s. No answer this service can give buys the check its verdict; against AWS the same check
spent 25-65 s on the presence poll alone, before the watch began.

No status, error code or error message diverges, so there is no refusal to refine: the cause is
declined, and what landed is the test that pins the rule the check watches for over the one part of
its sequence no suite covered yet — the destination pin.

Beside it, one unrelated workspace test the merge gate reported failing on the merged tree is made
to wait for the condition it needs:
`core/router/tests/all/rds_instance_log_export_starts_and_stops_with_the_log_type.rs` opened an
engine session straight after a `ModifyDBInstance` with `ApplyImmediately`, which applies the change
with the instance in `modifying` and settles back to `available` on its own, while an engine session
is admitted only on an available instance (`57P03`, "the database system is starting up"). Its
`export_postgresql` phase now polls until the instance reports BOTH the exported log types it moved
and the status it moved, so the phase ends on the condition rather than on whichever of the two the
host got to first.
