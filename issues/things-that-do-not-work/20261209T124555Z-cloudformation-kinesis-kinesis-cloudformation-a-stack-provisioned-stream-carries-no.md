Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kinesis.deploy-cfn-kinesis-stream-fifty-one-tags-rejected cloudformation__kinesis.deploy-cfn-stream-consumer-tag-change-replaces-and-named-consumer-rolls-back
Issue-Key: cloudformation__kinesis.deploy-cfn-kinesis-stream-fifty-one-tags-rejected|run#12|AssertionError|assert reserved == ["aws:cloudformation:logical-id", "aws:cloudformation:stack-id",
Issue-Key: cloudformation__kinesis.deploy-cfn-stream-consumer-tag-change-replaces-and-named-consumer-rolls-back|run#15|AssertionError|assert plan == [("Fanout", "Modify", "True", [("Properties", "Tags", "Always")])], (
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Kinesis CloudFormation: a stack-provisioned stream carries no aws:cloudformation:* system tags, and a tag-only StreamConsumer change plans Modify instead of a replacement

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForStream

## Description
Two net-new root causes in the Kinesis + CloudFormation surface. The open issues 20261202T123100Z-cloudformation-kinesis-5-net-new-causes-a-tag.md, 20261117T184012Z-cloudformation-kinesis-3-net-new-causes-on-aws-kinesis-stream.md and 20261127T225047Z-cloudformation-kinesis-4-net-new-causes-streamconsumer-physical.md own other kinesis checks; neither cause below is carried by them.

Cause 1 of 2: a CloudFormation-provisioned AWS::Kinesis::Stream carries none of the aws:cloudformation:* system tags.
AWS: every resource CloudFormation provisions that supports tagging carries `aws:cloudformation:stack-name`, `aws:cloudformation:stack-id` and `aws:cloudformation:logical-id` alongside the template's and the stack's own tags; the values are the stack's name, the stack ARN and the resource's logical id. Recorded behavior only (tag propagation is not in the Smithy model); the recording lists the three aws: tags on the accepted stream.
Emulator: the accepted stream lists no `aws:`-prefixed tags at all (`[]`).
Why: a client that finds, audits or cleans up resources by the aws:cloudformation:stack-name tag — the documented way to attribute a resource to its stack — cannot see the stream at all; cost allocation and stack-scoped tooling miss it.
Fix: the system-tag propagation in the AWS::Kinesis::Stream resource provider (and the CloudFormation provisioning engine's tag merge for kinesis), surfaced through ListTagsForStream.
Traces: cloudformation__kinesis.deploy-cfn-kinesis-stream-fifty-one-tags-rejected.

Cause 2 of 2: a tag-only change to AWS::Kinesis::StreamConsumer is planned as an in-place Modify.
AWS: Tags is a create-only property of AWS::Kinesis::StreamConsumer, so a tag change plans a replacement — the change row carries `Replacement: True` and the Tags target's `RequiresRecreation` is `Always`; a consumer with a fixed (template-named) name then rolls back because the new one collides with the old.
Emulator: the change set plans `('Fanout', 'Modify', 'False', [('Properties', 'Tags', 'Never')])` — Modify, Replacement False, RequiresRecreation Never.
Why: a client that reads the change set before applying it is told a tag edit is a safe in-place update; it then applies a change AWS would have replaced the consumer for, so the plan and the outcome disagree and the named-consumer collision never surfaces.
Fix: the AWS::Kinesis::StreamConsumer resource schema's create-only property set and the change-set replacement classifier that reads it.
Traces: cloudformation__kinesis.deploy-cfn-stream-consumer-tag-change-replaces-and-named-consumer-rolls-back.

## Evidence
Cause 1 — `AssertionError: the accepted stream lists aws: tags []` (expected aws:cloudformation:stack-name, aws:cloudformation:stack-id and aws:cloudformation:logical-id).
Cause 2 — `AssertionError: a tag-only change set planned [('Fanout', 'Modify', 'False', [('Properties', 'Tags', 'Never')])]` (expected Replacement True / RequiresRecreation Always).

## Steps to Reproduce
1. Replay the two checks in trace_ids.
2. Cause 1: CreateStack with an AWS::Kinesis::Stream and stack-level Tags, then call ListTagsForStream and look for aws:cloudformation:* keys.
3. Cause 2: deploy an AWS::Kinesis::StreamConsumer, then CreateChangeSet changing only its Tags and read DescribeChangeSet's Changes[].ResourceChange.Replacement and Details[].Target.RequiresRecreation.
