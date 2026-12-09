Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-volume-snapshot-times-utc-iso8601
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-volume-snapshot-times-utc-iso8601 ec2-windows-instance-password-data-read
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVolume|2xx->2xx|$.CreateVolumeResponse.createTime
Issue-Key: ec2|DescribeVolumes|2xx->2xx|$.DescribeVolumesResponse.volumeSet.item.createTime
Issue-Key: ec2|CreateSnapshot|2xx->2xx|$.CreateSnapshotResponse.startTime
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet.item.completionTime
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet.item.startTime
Issue-Key: ec2|GetPasswordData|2xx->2xx|$.GetPasswordDataResponse.timestamp
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 volume and snapshot timestamps mis-serialized and GetPasswordData omits timestamp

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVolume

## Description
The EBS read/write surface returns timestamps in a format EC2 never emits, and GetPasswordData omits its modeled timestamp member entirely. 5 causes.

Cause 1 of 5 - CreateVolume createTime.
AWS: EC2 serializes DateTime members as ISO-8601 UTC with exactly three fractional-second digits and a trailing `Z` (e.g. `2026-12-09T13:52:53.257Z`); the recording asserts that shape, not a literal instant.
Emulator: `2026-12-09T13:52:53.257038Z` - six fractional digits.
Why: date parsers and assertions pinned to EC2's fixed-width millisecond form mis-handle the value.
Fix: the shared DateTime serializer used by the volume handlers (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_volume.rs).
Traces: ec2-volume-snapshot-times-utc-iso8601#task#1.

Cause 2 of 5 - DescribeVolumes volumeSet.item.createTime: same format divergence on the read path. Fix: .../ops/describe_volumes.rs. Traces: ec2-volume-snapshot-times-utc-iso8601#task#2.

Cause 3 of 5 - CreateSnapshot startTime: same format divergence (`2026-12-09T13:52:58.290769Z`). Fix: .../ops/create_snapshot.rs. Traces: ec2-volume-snapshot-times-utc-iso8601#task#3.

Cause 4 of 5 - DescribeSnapshots startTime and completionTime: both members carry the same sub-millisecond form. Fix: .../ops/describe_snapshots.rs. Traces: ec2-volume-snapshot-times-utc-iso8601#task#4.

Cause 5 of 5 - GetPasswordData omits timestamp.
AWS: Smithy: GetPasswordDataResult.Timestamp (xmlName `timestamp`, target DateTime) is part of the response; EC2 always returns the time the password data was generated, in the millisecond ISO-8601 form.
Emulator: `$.GetPasswordDataResponse.timestamp` is absent.
Why: a client that waits for password data to become available compares this timestamp against the launch time; with the member missing it cannot tell fresh data from stale.
Fix: the GetPasswordData response builder and the state it reads (.../ops/get_password_data.rs).
Traces: ec2-windows-instance-password-data-read#task#9.

## Evidence
Replay of simparity-wire-aws-v1, status 200 on both sides:
- CreateVolume createTime: got '2026-12-09T13:52:53.257038Z'.
- DescribeVolumes volumeSet.item.createTime: got '2026-12-09T13:52:53.257038Z'.
- CreateSnapshot startTime: got '2026-12-09T13:52:58.290769Z'.
- DescribeSnapshots snapshotSet.item.startTime '2026-12-09T13:52:58.290769Z' and completionTime '2026-12-09T13:52:58.790763Z'.
- GetPasswordData: '$.GetPasswordDataResponse.timestamp: missing (expected <shaped>, got None)'.

## Steps to Reproduce
1. Replay ec2-volume-snapshot-times-utc-iso8601 steps task#1 through task#4 and check every timestamp has exactly three fractional digits and a Z suffix.
2. Replay ec2-windows-instance-password-data-read#task#9 and check that GetPasswordDataResponse contains a timestamp member.
