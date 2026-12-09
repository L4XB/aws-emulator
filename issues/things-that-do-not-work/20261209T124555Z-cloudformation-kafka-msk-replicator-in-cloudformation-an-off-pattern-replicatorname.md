Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kafka.deploy-cfn-msk-replicator-name-pattern-rejected-before-any-create cloudformation__kafka.deploy-cfn-msk-replicator-serverless-pair-round-trip-and-delete
Issue-Key: cloudformation__kafka.deploy-cfn-msk-replicator-name-pattern-rejected-before-any-create|run#8|AssertionError|assert status == "ROLLBACK_COMPLETE", f"refused stack ended {status!r}"
Issue-Key: cloudformation__kafka.deploy-cfn-msk-replicator-serverless-pair-round-trip-and-delete|stack_outputs#10|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# MSK replicator in CloudFormation: an off-pattern ReplicatorName is accepted, and the replicator stack Output carries no OutputValue

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the MSK (Kafka) + CloudFormation surface. The open issue 20261117T184012Z-cloudformation-kafka-cloudformation-refuses-aws-msk-topic-as-an-unrecognized.md covers AWS::MSK::Topic only.

Cause 1 of 2: an AWS::MSK::Replicator whose ReplicatorName violates the type's name pattern is accepted and the stack reaches CREATE_COMPLETE.
AWS: the name pattern is enforced before anything is created — the resource fails during provisioning (or the template fails validation) and the stack settles at ROLLBACK_COMPLETE with the pattern-constraint reason; no replicator exists afterwards.
Emulator: the stack settles at `CREATE_COMPLETE`, so the off-pattern replicator is created.
Why: a client's invalid name deploys successfully; the replicator carries a name MSK would never mint, and the deploy reports success where AWS reports failure — so the client never learns the name is wrong and downstream name-based lookups fail.
Fix: the AWS::MSK::Replicator resource provider's property validation (ReplicatorName pattern) ahead of the CreateReplicator call.
Traces: cloudformation__kafka.deploy-cfn-msk-replicator-name-pattern-rejected-before-any-create.

Cause 2 of 2: the replicator stack's Output carries no OutputValue.
AWS: DescribeStacks returns each declared Output with both `OutputKey` and `OutputValue`, the resolved Ref/GetAtt — here the replicator ARN.
Emulator: the Output entry has no `OutputValue` member, so reading it raises KeyError.
Why: a client that reads the replicator ARN out of a stack output (to call DescribeReplicator, to tag it, or to pass it to a sibling stack) gets a response missing a modelled member and cannot proceed.
Fix: the DescribeStacks Outputs serializer / the AWS::MSK::Replicator provider's Ref and GetAtt attribute resolution.
Traces: cloudformation__kafka.deploy-cfn-msk-replicator-serverless-pair-round-trip-and-delete.

## Evidence
Cause 1 — `AssertionError: refused stack ended 'CREATE_COMPLETE'` (expected ROLLBACK_COMPLETE with the name-pattern reason and no replicator created).
Cause 2 — `KeyError: 'OutputValue'`.

## Steps to Reproduce
1. Replay the two checks in trace_ids.
2. Cause 1: CreateStack with an AWS::MSK::Replicator whose ReplicatorName violates the type's pattern; observe CREATE_COMPLETE.
3. Cause 2: CreateStack a serverless MSK cluster pair plus an AWS::MSK::Replicator with an Output referencing it; call DescribeStacks and read Outputs[0]['OutputValue'].
