Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__lambda__sqs.deploy-function-environment-from-a-queue-attribute-the-queue-does-not-declare-rejected cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves
Issue-Key: cloudformation__ecr__lambda__sqs.deploy-function-environment-from-a-queue-attribute-the-queue-does-not-declare-rejected|run#20|AssertionError|assert function_rows == [("Function", "CREATE_FAILED"), ("Function", "DELETE_COMPLETE")], (
Issue-Key: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves|stack_outputs#12|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# CloudFormation: a create-failed resource is never rolled back to DELETE_COMPLETE, and stack Outputs are returned without OutputValue

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Two net-new root causes in the CloudFormation stack lifecycle for a repository/queue/function stack.

Cause 1 of 2: rollback does not emit the delete of a resource whose create failed.
AWS: when a resource fails to create, the stack rolls back and that logical resource's event history shows CREATE_FAILED and then DELETE_COMPLETE (the rollback cleaning up the failed attempt) before the stack reaches ROLLBACK_COMPLETE. The resource-status rows for the logical id are therefore [CREATE_FAILED, DELETE_COMPLETE].
Emulator: DescribeStackEvents shows only CREATE_FAILED for the logical resource - the rollback never records the delete.
Why: a client that waits for the rollback of a failed resource (or that reconciles 'is this logical id cleaned up?') from stack events never sees the cleanup, so it reports a half-deleted stack or blocks forever.
Fix: the cloudformation rollback engine's event emission for resources that failed to create.
Traces: cloudformation__ecr__lambda__sqs.deploy-function-environment-from-a-queue-attribute-the-queue-does-not-declare-rejected

Cause 2 of 2: DescribeStacks returns Output entries with no OutputValue.
AWS: each Outputs entry of a completed stack carries OutputKey and OutputValue (Smithy: cloudformation Output members OutputKey, OutputValue, Description, ExportName); for outputs built from Fn::GetAtt the OutputValue is the resolved attribute - the repository URI, the queue URL and the function URL that each service serves.
Emulator: at least one Outputs entry has no OutputValue member at all, so reading o['OutputValue'] raises KeyError.
Why: every consumer of stack outputs - the CLI, CDK, any script that reads an endpoint out of a stack - breaks with a missing key rather than receiving the address, and the addresses the stack exists to publish are unobtainable.
Fix: the cloudformation output resolution/serializer: resolve each output's value (including Fn::GetAtt against the created resource) and always emit OutputValue.
Traces: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves

## Evidence
Cause 1: AssertionError: Function rows [('Function', 'CREATE_FAILED')], expected [('Function', 'CREATE_FAILED'), ('Function', 'DELETE_COMPLETE')].
Cause 2: KeyError: 'OutputValue' raised while building {o['OutputKey']: o['OutputValue'] for o in stack.get('Outputs', [])} from DescribeStacks - an Outputs entry carried OutputKey but no OutputValue.

## Steps to Reproduce
Cause 1: deploy a stack whose AWS::Lambda::Function takes an environment value from Fn::GetAtt of a queue attribute the queue does not declare, so the function fails to create; then read DescribeStackEvents rows for that logical id.
Cause 2: deploy a stack with Outputs built from Fn::GetAtt (ECR repository URI, SQS queue URL, Lambda function URL) and call DescribeStacks; read Outputs[*].OutputValue.
