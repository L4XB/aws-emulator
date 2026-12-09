Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-snapshot-start-time-epoch-seconds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-snapshot-start-time-epoch-seconds
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs|StartSnapshot|2xx->2xx|$.StartTime
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# EBS StartSnapshot StartTime is serialized at raw host-clock sub-millisecond precision instead of AWS's epoch-seconds granularity

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSnapshot

## Description
One cause.

Cause 1 of 1: StartSnapshot's StartTime member is emitted as a fractional epoch-seconds number carrying the full sub-second resolution of the emulator host clock, which is not the shape AWS's StartSnapshot response puts on the wire for that member.

AWS: Smithy model services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json — service Ebs (sdkId EBS, version 2019-11-02), protocol restJson1; StartSnapshot POST /snapshots, http response code 201; output member StartSnapshotResponse$StartTime targets com.amazonaws.ebs#TimeStamp, a plain `timestamp` with NO @timestampFormat trait, so the restJson1 default (epoch-seconds, a JSON number) governs it. The model states nothing further about resolution, so for the precision of that number this is recorded behavior only: the recorded EBS response reports a snapshot's StartTime as an epoch-seconds number at the second/millisecond granularity EBS tracks snapshot creation at, not at sub-millisecond resolution. The recorded step is a success (HTTP 201, no error code or message involved), so there is no status/error-code/message divergence here — only the serialized shape of this one member.

Emulator: the replayed step answers 201 (status matches) but $.StartTime carries 1796814179.4784272 — an epoch-seconds double with seven fractional digits, i.e. sub-millisecond resolution read straight off the host clock. The replay verdict is `mismatch` with detail "$.StartTime: value_mismatch (expected '<shaped-not-asserted>', got 1796814179.4784272)": the fixture does not assert the literal instant (it varies per run, and a per-run instant is never a requirement) — it asserts the member's shape, and the shape assertion is what the emitted number fails.

Why: a client that reads StartTime from StartSnapshot and compares or round-trips it against the same snapshot's timestamp observed elsewhere (a later DescribeSnapshots/ListSnapshotBlocks view, a value it persisted, or a value an SDK re-serialized after truncating to AWS's granularity) sees two different instants for one snapshot, and equality checks, idempotent-retry comparisons and any cursor keyed on the creation instant break. SDKs and consumers that parse epoch-seconds into a millisecond-precision time type silently round, so the value a client stores can never be reproduced from the emulator's own answer.

Fix: the snapshot's creation instant should be normalized to AWS's reported granularity where the record is minted — in the StartSnapshot handler's state write (the instant it stamps onto the stored snapshot) rather than only in the response serializer, so every member that reports that same instant agrees; the output construction that converts the stored instant into the wire timestamp is the second place to confirm no sub-second residue survives.

Traces: ebs-snapshot-start-time-epoch-seconds#task#1 (divergence_key service=ebs|StartSnapshot|status=201->201|keys=$.StartTime).

No open issue covers this: the open EBS issues are 20261207T154837Z-ebs-getsnapshotblock-maintainability--r2 (GetSnapshotBlock re-derives DataLength/Checksum), 20261208T000652Z-ebs-startsnapshot-wrong-behavior--r3 (ParentSnapshotId authorization) and 20261208T081654Z-ebs-startsnapshot-error-response--r2 (INVALID_DEPENDENCY_REQUEST message length) — none of them touch StartTime serialization, and the replay reported no owning issue for this step.

## Evidence
Replay step ebs-snapshot-start-time-epoch-seconds#task#1, operation StartSnapshot, verdict mismatch.
Expected status 201; actual status 201 (status agrees).
Expected $.StartTime: shape-asserted epoch-seconds timestamp (literal not asserted — '<shaped-not-asserted>').
Actual $.StartTime: 1796814179.4784272 — epoch-seconds double with 7 fractional digits (sub-millisecond resolution from the host clock).
Model: StartSnapshotResponse$StartTime -> com.amazonaws.ebs#TimeStamp, type timestamp, no @timestampFormat; protocol restJson1 (default epoch-seconds); operation http {method: POST, uri: /snapshots, code: 201}.
Code path: services/service-com-amazonaws-ebs-ebs/src/ops/start_snapshot.rs line 307 (`let now = SystemTime::now();`), line 443 (`start_time: now`), line 622 (`start_time: Some(::aws_smithy_types::DateTime::from(answer.start_time))`) — the full-precision SystemTime is stored and converted unchanged.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay wire fixture ebs-snapshot-start-time-epoch-seconds, step task#1: POST /snapshots (ebs StartSnapshot) with a VolumeSize.
3. Read StartTime from the 201 JSON body: it is an epoch-seconds number with sub-millisecond fractional digits (e.g. ...179.4784272) rather than a value at AWS's reported granularity, and the step's $.StartTime shape assertion fails.
