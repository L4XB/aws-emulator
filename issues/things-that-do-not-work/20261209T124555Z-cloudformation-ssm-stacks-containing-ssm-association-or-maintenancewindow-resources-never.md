Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy
Issue-Key: cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted|_settle#7|AssertionError|raise AssertionError(f"stack never reached a terminal status; last seen {status!r}")
Issue-Key: cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association|_until#16|AssertionError|raise AssertionError(f"{what} never happened; last read {value!r}")
Issue-Key: cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update|_await_stack#8|AssertionError|raise AssertionError(f"stack not terminal after {budget:.0f}s; last {seen!r}")
Issue-Key: cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task|_stack_status#6|AssertionError|raise AssertionError(f"stack status still {last!r} when the wait ran out")
Issue-Key: cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy|_stack_status#6|AssertionError|raise AssertionError(f"stack status still {last!r} when the wait ran out")
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Stacks containing SSM Association or MaintenanceWindow resources never reach a terminal status — DescribeStacks reports no StackStatus

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: a CloudFormation stack that declares an AWS::SSM::Association, AWS::SSM::MaintenanceWindowTarget or AWS::SSM::MaintenanceWindowTask never settles, and DescribeStacks returns no StackStatus for it at all.
AWS: CreateStack/UpdateStack always drive a stack to a terminal status (CREATE_COMPLETE, ROLLBACK_COMPLETE, UPDATE_COMPLETE, UPDATE_ROLLBACK_COMPLETE, ...), and DescribeStacks always returns `StackStatus` for an existing stack — a State Manager association or maintenance-window target/task reaches CREATE_COMPLETE, and a create-only-property change (InstanceId, task Type) replaces the resource and the stack reaches UPDATE_COMPLETE. Recorded behavior only (stack-lifecycle semantics are not in the Smithy model); the recordings show terminal statuses within the wait budget.
Emulator: every one of the five checks reports the status as `None` after its wait — `stack never reached a terminal status; last seen None`, `stack not terminal after -2s; last None`, `stack status still None when the wait ran out`, and `both instances running never happened; last read None`. The stack is neither in progress with a readable status nor terminal.
Why: this is the worst failure mode for a client: every SSM-bearing deploy hangs forever with nothing to branch on. `aws cloudformation wait`, CDK, Terraform and any poll loop that reads StackStatus see a missing member, so they either crash on the absent field or spin until their own timeout; the GetAtt id of an association, the in-place update of a maintenance-window target, the replacement of a maintenance-window task and the stack-policy denial of that replacement are all unreachable.
Fix: the AWS::SSM::Association, AWS::SSM::MaintenanceWindowTarget and AWS::SSM::MaintenanceWindowTask resource providers' create/update completion signalling, and the DescribeStacks StackStatus serializer (it must always report a status for an existing stack). Open issues 20261117T140330Z-cloudformation-ssm-4-net-new-causes-an-unselected.md, 20261201T200958Z-cloudformation-ssm-3-causes-a-deleted-stack-leaves.md and 20261115T105344Z-cloudformation-ssm-a-value-supplied-for-aws-ssm-parameter-s.md own other ssm checks and do not cover this.
Traces: all five failing checks in trace_ids.

## Evidence
Expected: DescribeStacks returns a terminal StackStatus (CREATE_COMPLETE / UPDATE_COMPLETE / UPDATE_ROLLBACK_COMPLETE).
Actual: `AssertionError: stack never reached a terminal status; last seen None`; `AssertionError: both instances running never happened; last read None`; `AssertionError: stack not terminal after -2s; last None`; `AssertionError: stack status still None when the wait ran out` (x2).

## Steps to Reproduce
1. Replay the five checks in trace_ids.
2. CreateStack with a template declaring an AWS::SSM::Association (or AWS::SSM::MaintenanceWindow plus MaintenanceWindowTarget/MaintenanceWindowTask).
3. Poll DescribeStacks and read Stacks[0]['StackStatus']; observe that the member is absent / the status never becomes terminal.
