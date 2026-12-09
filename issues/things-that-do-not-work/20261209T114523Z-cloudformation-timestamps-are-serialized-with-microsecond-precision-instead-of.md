Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-change-set-creation-time-utc-iso8601
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-change-set-creation-time-utc-iso8601 cfn-stack-and-event-timestamps-utc-iso8601
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeChangeSet|2xx->2xx|$.DescribeChangeSetResponse.DescribeChangeSetResult.CreationTime
Issue-Key: cloudformation|ListChangeSets|2xx->2xx|$.ListChangeSetsResponse.ListChangeSetsResult.Summaries.member.CreationTime
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.CreationTime
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.LastUpdatedTime
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# Timestamps are serialized with microsecond precision instead of AWS's millisecond ISO-8601 (4 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChangeSet

## Description
This bundle carries FOUR causes with one root: the Query/XML timestamp serializer emits the host clock's microsecond precision, where AWS emits UTC ISO-8601 with exactly three fractional digits. All four must be closed before submitting.

Shared fault
AWS: CloudFormation's timestamp members (Smithy type timestamp, serialized in the awsQuery XML body) are rendered as UTC ISO-8601 with millisecond precision and a 'Z' offset — '<yyyy>-<MM>-<dd>T<HH>:<mm>:<ss>.<SSS>Z', three fractional digits, as the recorded StackSetOperation CreationTimestamp '2026-12-01T16:15:28.165Z' in this same corpus shows. The instant itself is a per-run value; the FORM — UTC, 'Z', exactly three fractional digits — is the requirement.
Emulator: emits six fractional digits, e.g. '2026-12-09T11:32:55.410592Z', so every timestamp member fails the recorded shape assertion.
Why: clients and SDK date parsers configured for AWS's millisecond form (and any consumer comparing or hashing the serialized string) mis-parse or reject the value; the extra precision is not AWS's wire form anywhere in this API.
Fix: the service's shared timestamp serializer for the awsQuery XML response (truncate to milliseconds), not the individual handlers.

Cause 1 of 4: DescribeChangeSet — $.DescribeChangeSetResponse.DescribeChangeSetResult.CreationTime carries microsecond precision. Fixture cfn-change-set-creation-time-utc-iso8601, step task#2.

Cause 2 of 4: ListChangeSets — $.ListChangeSetsResponse.ListChangeSetsResult.Summaries.member.CreationTime, same defect. Fixture cfn-change-set-creation-time-utc-iso8601, step task#3.

Cause 3 of 4: DescribeStacks — $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.CreationTime, same defect. Fixture cfn-stack-and-event-timestamps-utc-iso8601, step task#2.

Cause 4 of 4: DescribeStacks after an update — both Stacks.member.CreationTime and Stacks.member.LastUpdatedTime, same defect. Fixture cfn-stack-and-event-timestamps-utc-iso8601, step task#4.

Traces: the four fixture/step pairs above; all are 200->200 mismatches whose only diverging keys are timestamp members.

## Evidence
Cause 1 (cfn-change-set-creation-time-utc-iso8601#task#2, 200->200): $.DescribeChangeSetResponse.DescribeChangeSetResult.CreationTime — expected the recorded ISO-8601 millisecond shape, got '2026-12-09T11:32:55.410592Z' (six fractional digits).
Cause 2 (same fixture, task#3): $.ListChangeSetsResponse.ListChangeSetsResult.Summaries.member.CreationTime — got '2026-12-09T11:32:55.410592Z'.
Cause 3 (cfn-stack-and-event-timestamps-utc-iso8601#task#2): $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.CreationTime — got '2026-12-09T11:33:31.139838Z'.
Cause 4 (same fixture, task#4): CreationTime '2026-12-09T11:33:31.139838Z' and LastUpdatedTime '2026-12-09T11:33:36.192045Z'.
Reference form recorded elsewhere in the same corpus for the same service: StackSetOperation CreationTimestamp '2026-12-01T16:15:28.165Z' / EndTimestamp '2026-12-01T16:15:28.629Z'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay cfn-change-set-creation-time-utc-iso8601 steps task#2 and task#3 (CreateChangeSet then DescribeChangeSet / ListChangeSets) and read CreationTime out of the XML body: it carries six fractional digits.
3. Replay cfn-stack-and-event-timestamps-utc-iso8601 steps task#2 and task#4 (DescribeStacks before and after an UpdateStack) and read CreationTime / LastUpdatedTime: same six-digit precision.
4. Compare against the recorded responses, which use exactly three fractional digits and a 'Z' offset.
