Issue-Source: trace-sweep-divergence
Issue-Trace: gameliftstreams-stream-group-application-association-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gameliftstreams-stream-group-application-association-lifecycle
Issue-Shape-Id: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Key: gameliftstreams|GetStreamGroup|2xx->2xx|$.LocationStates[*].OnDemandCapacity
Issue-Commit: 5838303207e8956a5654cfa1bd7274322462681d

# gameliftstreams GetStreamGroup reports a derived LocationStates OnDemandCapacity instead of the location's stored on-demand setting

> _Note: this issue was identified against the code base at commit `5838303207e8956a5654cfa1bd7274322462681d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStreamGroup

## Description
Cause 1 of 1: the LocationState the stream-group read path projects computes OnDemandCapacity from the location's OTHER capacity settings rather than reporting the on-demand setting the location actually holds, so a location that was never configured with an on-demand capacity is reported as having one.

AWS: GetStreamGroup (Smithy: GET /streamgroups/{Identifier}, success 200, output GetStreamGroupOutput.LocationStates -> list of com.amazonaws.gameliftstreams#LocationState) reports, per location, that location's own capacity settings. LocationState.OnDemandCapacity (integer, @range min 0, documented "The streaming capacity that Amazon GameLift Streams can allocate in response to stream requests, and then de-allocate when the session has terminated") is the on-demand setting of the location's configuration, which is the DEPRECATED spelling of the elastic capacity (LocationConfiguration.OnDemandCapacity carries @deprecated since 2025-12-17, "This field is deprecated. Use MaximumCapacity instead. This parameter cannot be used with MaximumCapacity or TargetIdleCapacity in the same location configuration", and "Default is 0 when creating a stream group or adding a location"). Because the model forbids naming OnDemandCapacity together with MaximumCapacity/TargetIdleCapacity, a location configured through AlwaysOnCapacity/MaximumCapacity/TargetIdleCapacity has no on-demand setting at all and the member therefore reads its default, 0. It is a stored setting echoed back, never a value derived from the location's other capacity members. Recorded behavior confirms this: the GetStreamGroup responses observed during the stream-group / application association lifecycle report LocationStates[0].OnDemandCapacity as 0 for a location whose configuration named no on-demand capacity, while that location's AlwaysOnCapacity, TargetIdleCapacity, MaximumCapacity, RequestedCapacity, AllocatedCapacity and IdleCapacity all match the emulator.

Emulator: the same read answers HTTP 200 with LocationStates[0].OnDemandCapacity = 2 where AWS reports 0. The value is synthesised: the projection sets on_demand_capacity to LocationSlot::elastic_capacity(), i.e. the location's total stream capacity (always-on plus on-demand, floored at the maximum-capacity setting) MINUS its always-on capacity. Any location whose maximum/total capacity exceeds its always-on floor therefore reports the leftover headroom as an on-demand capacity that was never configured, even though the stored on-demand setting is absent (default 0). The other LocationState members in the same response are correct, so only this member diverges.

Why: a client reads LocationStates[].OnDemandCapacity to decide whether a location has elastic, pay-per-use capacity configured and how much of it. Against the emulator a location configured purely with an always-on floor and a maximum bound looks as though it carries on-demand capacity, so scaling logic, cost estimation, console-style capacity displays and UpdateStreamGroup round-trips that read the current capacity and write it back all compute the wrong configuration — and writing that derived value back is exactly the combination (OnDemandCapacity together with MaximumCapacity/TargetIdleCapacity) the model forbids. Assertions on the capacity report of a stream group fail on an otherwise correct 200.

Fix: the stream-group state's LocationState projection — the per-location capacity reporting in the gameliftstreams service state, which should report the stored on-demand setting (defaulting to 0 when the configuration named none) on LocationState.OnDemandCapacity instead of the derived elastic-capacity figure. Leave the derived total where it belongs (the internal stream-capacity bound used for allocation), and leave AlwaysOnCapacity / TargetIdleCapacity / MaximumCapacity / RequestedCapacity / AllocatedCapacity / IdleCapacity alone — they already agree with the recording.

Traces: gameliftstreams-stream-group-application-association-lifecycle#task#6, and the same divergence at #task#8 and #task#16 of that fixture (all three are GetStreamGroup reads of the same group as the lifecycle associates and disassociates applications).

Note: no open issue covers this. The open gameliftstreams issues are about ValidationException bodies (20261127T120935Z-gameliftstreams-validationexception-bodies-diverge-from-aws-raw-pattern.md), the missing Content-Length on empty TagResource/UntagResource responses, a CloudFormation resource type, and a Service Quotas catalog — none of them touches the stream-group capacity report.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (13 fixtures, 98 steps, 80 passed, 18 mismatched, score 81.6%; emulator_up=true, bootstrap_signal=false).

Divergence cluster: service=gameliftstreams|GetStreamGroup|status=200->200|keys=$.LocationStates[0].OnDemandCapacity
  fixture gameliftstreams-stream-group-application-association-lifecycle step task#6 (GetStreamGroup, 200 -> 200)
  detail: $.LocationStates[0].OnDemandCapacity: value_mismatch (expected 0, got 2)
  affected (same cluster): gameliftstreams-stream-group-application-association-lifecycle#task#6, #task#8, #task#16
  verdict: mismatch; owned_by: (none); stub_path: (none)

Expected (AWS): LocationStates[0].OnDemandCapacity = 0 — the location's stored on-demand setting, absent from its configuration and therefore at its documented default of 0.
Actual (emulator): LocationStates[0].OnDemandCapacity = 2 — the location's total stream capacity minus its always-on capacity.

Source of the derived value: services/service-com-amazonaws-gameliftstreams-gameliftstreams/src/state.rs line 1459 — `on_demand_capacity: Some(slot.elastic_capacity())` inside the LocationState projection (same function sets always_on_capacity/requested_capacity from `requested`, lines 1455-1469); `LocationSlot::elastic_capacity` at lines 1156-1162 returns `stream_capacity() - always_on_capacity`, and `LocationSlot::stream_capacity` at lines 1094-1103 returns `max(always_on + on_demand, maximum_capacity)`. The stored setting itself is `LocationSlot::on_demand_capacity` (line 1042), populated from `LocationConfiguration.OnDemandCapacity` at line 1063.

Model (services/service-com-amazonaws-gameliftstreams-gameliftstreams/smithy-model/com-amazonaws-gameliftstreams-gameliftstreams.json):
  GetStreamGroup: GET /streamgroups/{Identifier}, http code 200, output member LocationStates -> LocationStates (list of LocationState).
  LocationState.OnDemandCapacity: integer, @range min 0, doc "The streaming capacity that Amazon GameLift Streams can allocate in response to stream requests, and then de-allocate when the session has terminated."
  LocationConfiguration.OnDemandCapacity: @deprecated (since 2025-12-17, "This input field is deprecated in favor of explicit MaximumCapacity values."), doc "This field is deprecated. Use MaximumCapacity instead. This parameter cannot be used with MaximumCapacity or TargetIdleCapacity in the same location configuration. ... Default is 0 when creating a stream group or adding a location."

## Steps to Reproduce
1. Boot the emulator and point a gameliftstreams client (or plain HTTP) at it.
2. CreateStreamGroup (POST /streamgroups) with a LocationConfigurations entry that names an always-on floor and a maximum/total bound above it, and does NOT name OnDemandCapacity.
3. Wait for the group and its location to reach ACTIVE, then GET /streamgroups/<Identifier> (GetStreamGroup).
4. Read LocationStates[0]: the emulator reports OnDemandCapacity = (total capacity - AlwaysOnCapacity) — 2 in the recorded lifecycle — where AWS reports 0, because the location's configuration named no on-demand capacity. The remaining capacity members of the same LocationState match.

Or re-replay the fixture steps named in Issue-Trace/Issue-Step and Issue-Trace-Ids: gameliftstreams-stream-group-application-association-lifecycle#task#6, #task#8, #task#16.
