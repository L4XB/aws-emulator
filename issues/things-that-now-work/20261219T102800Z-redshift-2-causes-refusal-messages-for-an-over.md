Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster redshift.snapshot-schedule-duplicate-create-and-modify-unknown-rejected
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster|run#27|AssertionError|assert too_long == (400, "InvalidParameterValue",
Issue-Key: redshift.snapshot-schedule-duplicate-create-and-modify-unknown-rejected|run#17|AssertionError|assert message == expected_missing, f"expected message {expected_missing!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 11fc10700d529053734f0ba1baea878afdc41712

# redshift: 2 causes — refusal messages for an over-long FinalClusterSnapshotIdentifier and an unknown snapshot schedule are emulator-authored, not AWS's wording

> _Note: this issue was identified against the code base at commit `11fc10700d529053734f0ba1baea878afdc41712`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCluster

## Description
Two net-new root causes in the Redshift control plane. Both refusals return the right HTTP status and the right error code, but the Error.Message is written by the emulator instead of AWS's fixed sentence for that error class, so a client that matches on AWS's wording (or shows it to an operator) gets text AWS never emits. This is the same family as the already-open issue 20261217T060837Z-redshift-identifier-pre-validation-missing-on-resume-snapshot.md (identifier pre-validation / refusal wording), but that issue covers ResumeCluster, ModifyClusterSnapshotSchedule, DescribeClusterParameterGroups, DescribeReservedNodes and DescribeInboundIntegrations — neither operation below is in it.

=== Cause 1 of 2: DeleteCluster's over-long FinalClusterSnapshotIdentifier refusal is reworded ===
AWS: Smithy (com.amazonaws.redshift#RedshiftServiceVersion20121201): DeleteCluster input members ClusterIdentifier (required), SkipFinalClusterSnapshot, FinalClusterSnapshotIdentifier (String, no modelled max), FinalClusterSnapshotRetentionPeriod; modelled errors ClusterNotFoundFault (404/ClusterNotFound), ClusterSnapshotAlreadyExistsFault (400), ClusterSnapshotQuotaExceededFault (400), InvalidClusterStateFault (400), InvalidRetentionPeriodFault (400). The 255-character identifier limit and its refusal are recorded behavior only: a FinalClusterSnapshotIdentifier of 256 characters is refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message 'The parameter FinalClusterSnapshotIdentifier is not a valid identifier because it is longer than 255 characters.' The whole sentence is fixed text; its only variable parts are the parameter name and the documented limit, and the offending identifier is NOT echoed. A 255-character identifier is accepted and the final snapshot is created under exactly that id.
Emulator: the status (400) and code ('InvalidParameterValue') are right, but the message is "Invalid value for FinalClusterSnapshotIdentifier: '<the 256-character identifier>'. The identifier is longer than allowed. (allowed: 1 to 255 alphanumeric characters or hyphens, first character a letter, no trailing hyphen and no two consecutive hyphens)" — emulator-authored prose that echoes the request value and appends a parenthesised syntax summary AWS does not emit.
Why: a client that keys on AWS's refusal sentence (log scrapers, retry/repair logic that distinguishes 'too long' from other InvalidParameterValue causes, test fixtures pinned to AWS text) does not recognize the refusal; echoing the full rejected identifier also makes the message unbounded in a place AWS keeps fixed-length.
Fix: the DeleteCluster handler's FinalClusterSnapshotIdentifier validation — emit the AWS sentence template above instead of the locally composed one; the status/code path is already correct.
Traces: redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster.

=== Cause 2 of 2: ModifySnapshotSchedule's unknown-schedule refusal is reworded ===
AWS: Smithy: ModifySnapshotSchedule input ScheduleIdentifier (required) + ScheduleDefinitions (required); modelled errors InvalidScheduleFault (400/InvalidSchedule), SnapshotScheduleNotFoundFault (400/SnapshotScheduleNotFound), SnapshotScheduleUpdateInProgressFault (400). Recorded behavior: modifying a schedule identifier that does not exist is refused with Error.Code 'SnapshotScheduleNotFound' and Error.Message 'No snapshot schedule found for schedule identifier <ScheduleIdentifier>' — 'No snapshot schedule found for schedule identifier ' is fixed text and the trailing value is the ScheduleIdentifier taken verbatim from the request (unquoted, no trailing period).
Emulator: the code is right, but the message is "Schedule '<ScheduleIdentifier>' not found" — a different sentence with the identifier quoted.
Why: same as cause 1 — a client or operator matching AWS's not-found wording for snapshot schedules sees unrecognized text; the divergence is in the fixed part of the message, not in the per-run identifier.
Fix: the ModifySnapshotSchedule handler's not-found refusal (the message template used when the schedule lookup misses).
Traces: redshift.snapshot-schedule-duplicate-create-and-modify-unknown-rejected. (The same check's duplicate-create refusal, 'Snapshot schedule <id> already exists.', already matches AWS and is not part of this issue.)

## Evidence
Behavioral replay (suite simparity-behavioral-aws-v1), service heading '### redshift'.

Cause 1 — [mismatch] redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster:
  check assertion: too_long == (400, 'InvalidParameterValue', 'The parameter FinalClusterSnapshotIdentifier is not a valid identifier because it is longer than 255 characters.')
  AssertionError: a 256-character final snapshot id answered (400, 'InvalidParameterValue', "Invalid value for FinalClusterSnapshotIdentifier: 'sim2real-rsedge-final-2caee79a...x'. The identifier is longer than allowed. (allowed: 1 to 255 alphanumeric characters or hyphens, first character a letter, no trailing hyphen and no two consecutive hyphens)")
  Status 400 and code InvalidParameterValue match; only the message diverges. The identifier shown is this run's generated value and is not part of any requirement — AWS does not echo it at all.

Cause 2 — [mismatch] redshift.snapshot-schedule-duplicate-create-and-modify-unknown-rejected:
  AssertionError: expected message 'No snapshot schedule found for schedule identifier sim2real-behav-rs-sspmissing-51158e73cba3', got "Schedule 'sim2real-behav-rs-sspmissing-51158e73cba3' not found"
  Error.Code 'SnapshotScheduleNotFound' matched; the schedule id in both strings is this run's generated name, the divergence is the surrounding fixed text.

## Steps to Reproduce
Cause 1:
1. CreateCluster(ClusterType='single-node', NodeType=<an orderable single-node type>) and wait for ClusterStatus 'available'.
2. DeleteCluster(ClusterIdentifier=<that cluster>, SkipFinalClusterSnapshot=False, FinalClusterSnapshotIdentifier=<a 256-character identifier>).
3. Expect HTTP 400 / InvalidParameterValue / 'The parameter FinalClusterSnapshotIdentifier is not a valid identifier because it is longer than 255 characters.'; observe the emulator's "Invalid value for FinalClusterSnapshotIdentifier: '<id>'. The identifier is longer than allowed. (allowed: ...)" message.
4. Re-replay redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster to confirm.

Cause 2:
1. ModifySnapshotSchedule(ScheduleIdentifier=<an identifier no schedule uses>, ScheduleDefinitions=['rate(12 hours)']).
2. Expect Error.Code 'SnapshotScheduleNotFound' with Error.Message 'No snapshot schedule found for schedule identifier <that identifier>'; observe "Schedule '<that identifier>' not found".
3. Re-replay redshift.snapshot-schedule-duplicate-create-and-modify-unknown-rejected to confirm.
