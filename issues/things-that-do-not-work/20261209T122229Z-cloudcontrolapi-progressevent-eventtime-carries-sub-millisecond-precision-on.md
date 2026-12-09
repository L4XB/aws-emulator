Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-cancel-held-stack-create
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-cancel-held-stack-create cloudcontrol-log-group-read-and-patch cloudcontrol-ssm-parameter-read-and-patch
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|CreateResource|2xx->2xx|$.ProgressEvent.EventTime
Issue-Key: cloudcontrolapi|CancelResourceRequest|2xx->2xx|$.ProgressEvent.EventTime
Issue-Key: cloudcontrolapi|GetResourceRequestStatus|2xx->2xx|$.ProgressEvent.EventTime
Issue-Key: cloudcontrolapi|DeleteResource|2xx->2xx|$.ProgressEvent.EventTime
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# cloudcontrolapi: ProgressEvent.EventTime carries sub-millisecond precision on every resource-operation response (4 causes)

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
Four net-new causes, one per operation that renders a ProgressEvent. They are the SAME defect in the one shared renderer (state::progress_event), but each operation is its own replay cluster, so all four must be re-replayed after the fix.

Shared AWS rule: ProgressEvent.EventTime targets com.amazonaws.cloudcontrol#Timestamp (Smithy: shape type `timestamp`, NO @timestampFormat trait) and the service's protocol is awsJson1_0 (Smithy service_info: protocols [awsJson1_0], sdkId CloudControl, endpointPrefix cloudcontrolapi), so the wire form is an epoch-seconds JSON number. AWS timestamps carry at most MILLISECOND resolution, i.e. at most three fractional digits in that number; the fixtures therefore assert the member's shape rather than its value ('<shaped-not-asserted>'), and that shape assertion is what the emulator fails. The documented meaning is unchanged: "When the resource operation request was initiated" — one instant, set at the call that started the request.

Shared Emulator behaviour: every ProgressEvent the emulator serves carries EventTime as an epoch-seconds number with the full sub-millisecond fraction of the host clock — 7 fractional digits in the replay (e.g. 1796818369.0123441, 1796818510.0947702, 1796818513.1291487). The number of fractional digits, not the instant, is the divergence; the instant itself is a per-run value and is not a requirement.

Hypothesis for the root: crate::state::progress_event builds the member as `::aws_smithy_types::DateTime::from(record.event_time)` where `record.event_time` is a raw `SystemTime::now()`, so nanosecond resolution survives into the serialized number. ProgressEvent.RetryAfter is built from `record.retry_after` the same way in the same function and will diverge identically wherever a fixture asserts it.

Why: a client that round-trips or re-serializes a ProgressEvent (an SDK that re-emits the timestamp, a recorded-response comparison, a consumer that keys events by EventTime, or any tooling that assumes AWS's millisecond granularity) sees a timestamp AWS never emits, and strict shape/contract validation of the response fails on a successful call.

Fix: the shared ProgressEvent renderer in the Cloud Control crate's state module (crate::state::progress_event, and the record's event_time/retry_after instants it reads) — truncate the instant to millisecond resolution when the request record is minted, or when the DateTime is built, so the serialized epoch-seconds number carries at most three fractional digits. A sibling defect is already filed for a different service — 20261209T114523Z-cloudformation-timestamps-are-serialized-with-microsecond-precision-instead-of.md ("Timestamps are serialized with microsecond precision instead of AWS's millisecond ISO-8601") — which does NOT cover cloudcontrolapi; this is filed separately and names it only as corroboration of the rule.

Cause 1 of 4: CreateResource's ProgressEvent.EventTime. Fixture cloudcontrol-cancel-held-stack-create, step setup#1 (cluster also covers cloudcontrol-log-group-read-and-patch#task#1 and cloudcontrol-ssm-parameter-read-and-patch#task#1; 3 affected steps). Status 200 expected and 200 served; only $.ProgressEvent.EventTime diverges.

Cause 2 of 4: CancelResourceRequest's ProgressEvent.EventTime. Fixture cloudcontrol-cancel-held-stack-create, step task#3 (cluster also covers task#5; 2 affected steps). Status 200/200; $.ProgressEvent.EventTime diverges.

Cause 3 of 4: GetResourceRequestStatus's ProgressEvent.EventTime. Fixture cloudcontrol-cancel-held-stack-create, step task#4 (cluster covers 8 steps across cloudcontrol-cancel-held-stack-create, cloudcontrol-log-group-read-and-patch task#2/#5/#10/#12 and cloudcontrol-ssm-parameter-read-and-patch task#2/#5/#11). Status 200/200; $.ProgressEvent.EventTime diverges. This is the status-poll path, so the same wrong timestamp is what a client polling a RequestToken keeps reading.

Cause 4 of 4: DeleteResource's ProgressEvent.EventTime. Fixture cloudcontrol-log-group-read-and-patch, step task#9 (cluster also covers cloudcontrol-log-group-read-and-patch#task#11 and cloudcontrol-ssm-parameter-read-and-patch#task#10; 3 affected steps). Status 200/200; $.ProgressEvent.EventTime diverges.

Note on scope: UpdateResource's ProgressEvent carries this same EventTime fault, but that cluster additionally omits ProgressEvent.ResourceModel and is therefore filed as its own issue ("cloudcontrolapi: the resource model is rendered incompletely ..."); fixing this renderer is a precondition for that step passing too.

Traces: cloudcontrol-cancel-held-stack-create#setup#1 (representative), cloudcontrol-cancel-held-stack-create#task#3, cloudcontrol-cancel-held-stack-create#task#4, cloudcontrol-log-group-read-and-patch#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 23 of 79 steps mismatched). Four clusters, all verdict=mismatch, expected_status 200 and actual_status 200 — the only diverging key is $.ProgressEvent.EventTime:

1) service=cloudcontrolapi|CreateResource|status=200->200|keys=$.ProgressEvent.EventTime — cloudcontrol-cancel-held-stack-create#setup#1, detail verbatim: "$.ProgressEvent.EventTime: value_mismatch (expected '<shaped-not-asserted>', got 1796818369.0123441)"; affected: cloudcontrol-cancel-held-stack-create#setup#1, cloudcontrol-log-group-read-and-patch#task#1, cloudcontrol-ssm-parameter-read-and-patch#task#1.
2) service=cloudcontrolapi|CancelResourceRequest|... — cloudcontrol-cancel-held-stack-create#task#3, same detail text, got 1796818369.0123441; affected: task#3, task#5.
3) service=cloudcontrolapi|GetResourceRequestStatus|... — cloudcontrol-cancel-held-stack-create#task#4, same detail text, got 1796818369.0123441; affected_count 8.
4) service=cloudcontrolapi|DeleteResource|... — cloudcontrol-log-group-read-and-patch#task#9, same detail text, got 1796818513.1291487; affected: task#9, task#11, cloudcontrol-ssm-parameter-read-and-patch#task#10.

Expected: an epoch-seconds JSON number of at most millisecond resolution (at most three fractional digits) — the recorded value itself is volatile and asserted by shape only. Actual: an epoch-seconds number with seven fractional digits. Fixed vs variable: the member name, its epoch-seconds encoding and its millisecond cap are the requirement; the instant (1796818369..., 1796818510..., 1796818513...) is one run's value.

Smithy evidence (model services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): ProgressEvent.EventTime -> com.amazonaws.cloudcontrol#Timestamp, type timestamp, no timestampFormat; ProgressEvent.RetryAfter -> same Timestamp shape; service CloudApiService version 2021-09-30, protocols [awsJson1_0]. CreateResource/UpdateResource/DeleteResource/CancelResourceRequest/GetResourceRequestStatus all return ProgressEvent.

Code citation for the shared renderer: services/service-com-amazonaws-cloudcontrol-cloudapiservice/src/state.rs:2660-2677 (`pub fn progress_event`), line 2670 `event_time: Some(::aws_smithy_types::DateTime::from(record.event_time))`, line 2674-2676 the same for retry_after; the instant is stored as `pub event_time: SystemTime` (state.rs:337) and set from `now` at RequestRecord construction (state.rs:371).

## Steps to Reproduce
1. Boot the emulator and call cloudcontrolapi:CreateResource for any supported type (the fixture uses AWS::CloudFormation::Stack, AWS::Logs::LogGroup and AWS::SSM::Parameter).
2. Inspect the raw awsJson1_0 response body: ProgressEvent.EventTime is an epoch-seconds number with seven fractional digits (sub-millisecond), e.g. 1796818369.0123441. AWS emits at most three fractional digits.
3. Call GetResourceRequestStatus with the returned RequestToken, then CancelResourceRequest on a still-running request, then DeleteResource on an existing resource: each response's ProgressEvent.EventTime has the same sub-millisecond precision.
4. Replay fixtures cloudcontrol-cancel-held-stack-create (setup#1, task#3, task#4) and cloudcontrol-log-group-read-and-patch (task#9) and confirm the $.ProgressEvent.EventTime shape assertion passes.
