Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__emr.deploy-emr-instance-fleet-config-task-fleet-lifecycle cloudformation__emr.deploy-emr-instance-fleet-config-unknown-cluster-rejected cloudformation__emr.deploy-emr-task-instance-group-config-round-trip
Issue-Key: cloudformation__emr.deploy-emr-instance-fleet-config-task-fleet-lifecycle|stack_outputs#16|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__emr.deploy-emr-instance-fleet-config-unknown-cluster-rejected|run#11|AssertionError|assert status == "ROLLBACK_COMPLETE", f"stack on an absent cluster ended {status!r}"
Issue-Key: cloudformation__emr.deploy-emr-task-instance-group-config-round-trip|stack_outputs#11|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# EMR CloudFormation: instance-fleet/task-group stack Outputs carry no OutputValue, and a fleet on an absent cluster reaches CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Two net-new root causes in the EMR + CloudFormation surface.

Cause 1 of 2: the stack Outputs for AWS::EMR::InstanceFleetConfig and AWS::EMR::InstanceGroupConfig carry no OutputValue.
AWS: DescribeStacks returns each declared Output as an entry with both `OutputKey` and `OutputValue` (plus optional Description/ExportName); the value is the resolved Ref/GetAtt — here the fleet or instance-group id EMR minted.
Emulator: the Output entry has no `OutputValue` member at all, so reading it raises KeyError.
Why: a client that reads the fleet/instance-group id out of a stack output — the normal way to hand it to AddInstanceFleet/ListInstanceFleets or to a sibling stack — gets a response missing a modelled member and cannot proceed.
Fix: the DescribeStacks Outputs serializer / the stack-output resolution for the AWS::EMR::InstanceFleetConfig and AWS::EMR::InstanceGroupConfig providers' Ref and GetAtt attributes.
Traces: cloudformation__emr.deploy-emr-instance-fleet-config-task-fleet-lifecycle, cloudformation__emr.deploy-emr-task-instance-group-config-round-trip.

Cause 2 of 2: an AWS::EMR::InstanceFleetConfig whose ClusterId names a cluster that does not exist reaches CREATE_COMPLETE.
AWS: the resource fails and the stack settles at ROLLBACK_COMPLETE with EMR's not-found reason for the named cluster.
Emulator: the stack settles at `CREATE_COMPLETE` — the fleet is "created" against a nonexistent cluster.
Why: a client's typo'd or stale ClusterId deploys successfully and leaves a phantom fleet; nothing surfaces the dangling reference, and later operations against the fleet fail with no deploy-time signal.
Fix: the AWS::EMR::InstanceFleetConfig provider's ClusterId validation (resolve the cluster in emr state before creating the fleet).
Traces: cloudformation__emr.deploy-emr-instance-fleet-config-unknown-cluster-rejected.

## Evidence
Cause 1 — `KeyError: 'OutputValue'` in both the task-fleet lifecycle and task-instance-group round-trip checks.
Cause 2 — `AssertionError: stack on an absent cluster ended 'CREATE_COMPLETE'` (expected ROLLBACK_COMPLETE).

## Steps to Reproduce
1. Replay the three checks in trace_ids.
2. Cause 1: CreateStack with an AWS::EMR::Cluster plus an AWS::EMR::InstanceFleetConfig (or InstanceGroupConfig) and an Output referencing it; call DescribeStacks and read Outputs[0]['OutputValue'].
3. Cause 2: CreateStack with only an AWS::EMR::InstanceFleetConfig whose ClusterId is a cluster id that was never created; observe CREATE_COMPLETE.
