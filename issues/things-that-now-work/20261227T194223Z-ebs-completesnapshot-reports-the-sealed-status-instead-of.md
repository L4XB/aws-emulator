Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-complete-snapshot-id-and-checksum-length-edges
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-complete-snapshot-id-and-checksum-length-edges ebs-complete-snapshot-id-and-checksum-pattern-edges
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs|CompleteSnapshot|2xx->2xx|$.Status
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: c6907a0c85de63b6e875b376a29c8575a663d7f2

# ebs CompleteSnapshot reports the sealed status instead of the pending status AWS returns behind its 202

> _Note: this issue was identified against the code base at commit `c6907a0c85de63b6e875b376a29c8575a663d7f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteSnapshot

## Description
Cause 1 of 1: the 202 Accepted body of ebs CompleteSnapshot carries Status "completed" where AWS carries Status "pending".

AWS: CompleteSnapshot is modelled @http(method: POST, uri: "/snapshots/completion/{SnapshotId}", code: 202) and its output shape CompleteSnapshotResponse has a single member, Status, targeting com.amazonaws.ebs#Status (enum, values: completed | pending | error; "The status of the snapshot"). The modelled operation documentation says "Seals and completes the snapshot after all of the required blocks of data have been written to it. Completing the snapshot changes the status to completed" — i.e. the seal is ACCEPTED by the 202 and the status change follows it, which is why the success code is 202 Accepted and not 200. The recorded response for this step is HTTP 202 with body {"Status": "pending"}: AWS acknowledges the completion request and still reports the snapshot as pending at the instant it answers, because the seal is applied asynchronously after the request is accepted. (Smithy: CompleteSnapshot http {POST /snapshots/completion/{SnapshotId}, code 202}; CompleteSnapshotResponse$Status -> Status enum [completed, pending, error]; recorded behavior for the pending value.)

Emulator: the replayed step answers the correct HTTP 202 but with $.Status = "completed" instead of "pending" — detail: "$.Status: value_mismatch (expected 'pending', got 'completed')". The handler finalises the record synchronously inside the same call and reports whatever status the record holds when the call reaches it, so once a completion has been applied to a snapshot the operation reports the terminal "completed" rather than the accepted-but-not-yet-sealed "pending" AWS reports behind its 202.

Why: a client that drives the EBS direct-API write loop reads Status off the CompleteSnapshot response to decide whether the seal is still in flight. Against AWS it sees "pending" and goes on to poll ec2:DescribeSnapshots (or re-reads the snapshot) until the snapshot really is completed; against the emulator it sees a terminal "completed" straight out of the 202, so completion-polling code paths, retry/idempotency handling for a repeated CompleteSnapshot, and any assertion that the accepted seal is still pending are never exercised and silently behave differently from AWS. The value is drawn from the same three-value Status enum, so the difference is not detectable as a type/shape error — it is read as a true terminal status.

Fix: the CompleteSnapshot handler and the snapshot state transition it drives. The handler reports `reported = snapshot.status` read off the record (the status the record is in when the call arrives) and the state applies the seal synchronously in the same call, setting status = Completed before any later call can observe it; the 202's Status member must instead report the snapshot as pending for an accepted completion, with the finalisation to completed/error taking effect behind that answer (as the asynchronous seal AWS's 202 Accepted describes). Hypothesis: the recorded step is a completion against a snapshot a prior accepted completion in the same fixture already finalised, which is exactly the case where the emulator's read-the-stored-status rule yields "completed" and AWS still answers "pending"; the fix is the same either way, since the status the 202 reports for an accepted completion must not be the terminal one.

Traces: ebs-complete-snapshot-id-and-checksum-length-edges#task#6 (representative) and ebs-complete-snapshot-id-and-checksum-pattern-edges#task#6, both CompleteSnapshot, both HTTP 202, both diverging only on $.Status. No open issue covers this operation; the only related open issue in the replay is the ec2 DescribeSnapshots volumeId one (20261218T024729Z-ec2-describesnapshots-omits-volumeid-for-a-snapshot-that.md), which is a different service and a different response member and was skipped here as already owned.

## Evidence
Replay divergence (divergence_key service=ebs|CompleteSnapshot|status=202->202|keys=$.Status), verdict mismatch, affected_count 2.
- Expected (recorded AWS): HTTP 202, body member Status = "pending".
- Actual (emulator): HTTP 202, body member Status = "completed".
- detail: "$.Status: value_mismatch (expected 'pending', got 'completed')".
Status code, error code and error message are NOT in question here — both sides answer the modelled 202 success and no error is raised; the sole divergence is the value of the modelled Status enum member. The requirement is the enum value itself ('pending'), not any per-run value: no snapshot id, timestamp or request id is involved.
Cluster members: ebs-complete-snapshot-id-and-checksum-length-edges#task#6, ebs-complete-snapshot-id-and-checksum-pattern-edges#task#6.
Model evidence: smithy_query(query="operation", operation="CompleteSnapshot") -> output {Status -> Status}, http {method POST, uri /snapshots/completion/{SnapshotId}, code 202}; smithy_query(query="shape", shape="Status") -> enum values [completed, pending, error].
Emulator evidence: services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs:256 (`let reported = snapshot.status;`) and :298-300 (the 202 body is built from `reported.as_wire()`), with the synchronous finalisation in services/service-com-amazonaws-ebs-ebs/src/state.rs:476-503 (`apply_completion` sets `status = SnapshotStatus::Completed`).

## Steps to Reproduce
1. Replay fixture ebs-complete-snapshot-id-and-checksum-length-edges against the emulator and stop at step task#6 (the same step of ebs-complete-snapshot-id-and-checksum-pattern-edges reproduces it identically).
2. That step issues POST /snapshots/completion/{SnapshotId} with the required x-amz-ChangedBlocksCount header (and, in the pattern-edges fixture, an x-amz-Checksum aggregate) for a snapshot the fixture has already started and written blocks into.
3. Observe the response: HTTP 202 with body {"Status": "completed"}.
4. The recorded AWS response for the same step is HTTP 202 with body {"Status": "pending"} — the accepted seal is reported as still pending, not as the terminal completed status.
