Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-snapshot-lifecycle-and-block-listing
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-snapshot-lifecycle-and-block-listing
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs|CompleteSnapshot|2xx->2xx|$.Status
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: 216357c97186ac76d1beae7442f2f86a0001e621

# EBS CompleteSnapshot seals the snapshot but reports Status 'pending' instead of 'completed'

> _Note: this issue was identified against the code base at commit `216357c97186ac76d1beae7442f2f86a0001e621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteSnapshot

## Description
Cause 1 of 1: the EBS direct-API CompleteSnapshot call answers HTTP 202 but its only output member, `Status`, still carries the pre-completion value `pending` instead of the post-completion value `completed`.

AWS: Smithy `com.amazonaws.ebs#Ebs` (restJson1), operation `CompleteSnapshot` — POST /snapshots/completion/{SnapshotId}, success code 202, output `CompleteSnapshotResponse` with the single member `Status` targeting `com.amazonaws.ebs#Status`, an enum whose values are exactly `completed`, `pending`, `error`. The operation's own documentation states the rule explicitly: "Seals and completes the snapshot after all of the required blocks of data have been written to it. Completing the snapshot changes the status to `completed`. You cannot write new blocks to a snapshot after it has been completed." So a CompleteSnapshot that succeeds (202) has, by definition, already performed the transition, and the `Status` it returns is the status AFTER the seal: `completed`. `pending` is the state `StartSnapshot` puts a snapshot into ("The new snapshot enters the pending state after the request completes"), i.e. the state CompleteSnapshot leaves. The recorded response for this step is HTTP 202 with body member `Status` = `completed`.

Emulator: the same call answers HTTP 202 — the status code and the response shape are correct — but serializes `Status` as `pending` (replay detail: `$.Status: value_mismatch (expected 'completed', got 'pending')`). The emulator appears to accept and acknowledge the completion request while never applying the pending -> completed state transition to the stored snapshot before rendering the response (or it renders the snapshot's status as read before the transition is committed).

Why: `Status` is the ONLY field CompleteSnapshot returns, so this response carries no correct information at all. CompleteSnapshot is the sealing step of the EBS direct-API write lifecycle (StartSnapshot -> PutSnapshotBlock* -> CompleteSnapshot), and callers use the returned `Status` as the signal that the snapshot is sealed and usable — to stop writing blocks, to begin reading blocks back, or to hand the snapshot id to EC2. A client that receives `pending` from a successful completion concludes the snapshot is not sealed yet: it either polls forever for a transition that the emulator will never report through this call, keeps writing blocks to a snapshot AWS would already refuse, or treats the completion as failed and retries it. Backup and snapshot-ingest tooling built on the documented "completing the snapshot changes the status to completed" contract cannot make progress.

Fix: the ebs CompleteSnapshot handler and the snapshot state it owns, in the ebs service crate — completion must commit the snapshot's state transition to `completed` (the terminal sealed state that also makes subsequent PutSnapshotBlock writes invalid) and then serialize that post-transition status, rather than echoing the snapshot's prior `pending` state. The fix belongs on the state transition plus the handler's response projection, not on the serializer alone: the same stored status is what downstream reads of the snapshot must observe as sealed.

Traces: ebs-snapshot-lifecycle-and-block-listing#task#5 (representative, and the cluster's only member).

Related but distinct: the open issue 20261218T024729Z-ec2-describesnapshots-omits-volumeid-for-a-snapshot-that.md covers ec2 DescribeSnapshots dropping `volumeId` for a direct-API snapshot; it does not cover this CompleteSnapshot status transition, and its own fixtures' CompleteSnapshot defect is a different one (a 400 where 202 was recorded).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 95 steps total, 92 passed, 3 mismatched, 0 errored, 0 blocked, score 96.8%).

Divergence cluster:
  fixture_id: ebs-snapshot-lifecycle-and-block-listing
  step_key:   task#5
  service:    ebs
  operation:  CompleteSnapshot
  verdict:    mismatch
  expected_status: 202, actual_status: 202
  detail: "$.Status: value_mismatch (expected 'completed', got 'pending')"
  affected: ["ebs-snapshot-lifecycle-and-block-listing#task#5"], affected_count: 1
  divergence_key: service=ebs|CompleteSnapshot|status=202->202|keys=$.Status
  stub_path: (none), owned_by: (none)

Expected (AWS): HTTP 202 with body {"Status": "completed"} — the fixed enum token `completed` from com.amazonaws.ebs#Status; no variable part, the value is determined entirely by the operation succeeding.
Actual (emulator): HTTP 202 with body {"Status": "pending"} — the fixed enum token `pending`, i.e. the snapshot's pre-completion state.

Model citations:
  smithy_query(query="operation", operation="CompleteSnapshot") -> output {Status -> com.amazonaws.ebs#Status}, http {POST /snapshots/completion/{SnapshotId}, code 202}.
  smithy_query(query="shape", shape="Status") -> enum values ["completed", "pending", "error"], length 0..32.
  smithy_query(query="doc", shape="CompleteSnapshot") -> "Seals and completes the snapshot after all of the required blocks of data have been written to it. Completing the snapshot changes the status to completed. You cannot write new blocks to a snapshot after it has been completed."

## Steps to Reproduce
1. git clone the repository and build/boot the emulator from the checkout.
2. Replay the wire corpus simparity-wire-aws-v1 against the emulator.
3. Drive fixture ebs-snapshot-lifecycle-and-block-listing to step task#5: create a snapshot with the EBS direct API StartSnapshot (snapshot enters `pending`), write the required blocks with PutSnapshotBlock, then call CompleteSnapshot POST /snapshots/completion/{SnapshotId} with the x-amz-ChangedBlocksCount header matching the number of blocks written.
4. Inspect the response: the emulator answers HTTP 202 with {"Status": "pending"}, where AWS answers HTTP 202 with {"Status": "completed"} because a successful CompleteSnapshot has by definition already sealed the snapshot.
5. Observed divergence detail: $.Status: value_mismatch (expected 'completed', got 'pending').
