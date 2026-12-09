Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-maintenance-window-execution-cancelled-while-running
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-maintenance-window-execution-cancelled-while-running ssm-maintenance-window-one-time-automation-run ssm-node-compliance-items-and-association-status
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].StatusDetails
Issue-Key: ssm|GetMaintenanceWindowExecution|2xx->2xx|$.StatusDetails
Issue-Key: ssm|GetMaintenanceWindowExecutionTaskInvocation|2xx->2xx|$.Parameters
Issue-Key: ssm|CreateAssociation|2xx->2xx|$.AssociationDescription.Status
Issue-Key: ssm|CreateAssociation|2xx->2xx|$.AssociationDescription.Targets
Issue-Key: ssm|DescribeAssociation|2xx->2xx|$
Issue-Key: ssm|DescribeAssociation|2xx->2xx|$.AssociationDescription.Status.Name
Issue-Key: ssm|UpdateAssociationStatus|2xx->2xx|$.AssociationDescription.Targets
Issue-Key: ssm|DescribeAssociation|2xx->2xx|$.AssociationDescription.Targets
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM association and maintenance-window execution state is incomplete after the call succeeds

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssociation

## Description
Seven net-new causes where a 200 response is missing state AWS reports: cancelled maintenance-window executions carry no status detail, a window task invocation carries no Parameters, and associations lose their Targets and never reach a terminal status.

Cause 1 of 7: DescribeMaintenanceWindowExecutions omits StatusDetails for a cancelled execution.
AWS: recorded WindowExecutions[0].StatusDetails 'The orchestration has been cancelled.' (fixed text for an execution cancelled while running).
Emulator: the StatusDetails member is absent.
Why: the reason a window execution ended is unavailable, so an operator cannot tell a cancellation from a failure.
Fix: maintenance-window execution state (record the cancellation detail) and the DescribeMaintenanceWindowExecutions serializer.
Traces: ssm-maintenance-window-execution-cancelled-while-running#task#8

Cause 2 of 7: GetMaintenanceWindowExecution omits the same StatusDetails.
AWS: recorded StatusDetails 'The orchestration has been cancelled.'
Emulator: member absent.
Why: the single-execution read is equally blind; both read paths must carry the detail.
Fix: the GetMaintenanceWindowExecution read of maintenance-window execution state.
Traces: ssm-maintenance-window-execution-cancelled-while-running#task#9

Cause 3 of 7: GetMaintenanceWindowExecutionTaskInvocation omits Parameters.
AWS: recorded Parameters as the JSON string of the invocation's task parameters - for an AUTOMATION task '{"documentName":"<runbook>","documentVersion":"$DEFAULT"}', the document name and version coming from the registered task.
Emulator: the Parameters member is absent.
Why: a client auditing what a window invocation actually ran has no record of its inputs.
Fix: maintenance-window task-invocation state and this operation's serializer.
Traces: ssm-maintenance-window-one-time-automation-run#task#10

Cause 4 of 7: CreateAssociation's response omits Status and Targets.
AWS: recorded AssociationDescription.Status {Name 'Associated', Message 'Associated with <document name>', Date} and AssociationDescription.Targets echoing the request's targets (e.g. [{Key 'InstanceIds', Values ['<instance id>']}]).
Emulator: both members absent.
Why: a client that reads the creation result (rather than re-describing) sees neither what it targeted nor the initial association status.
Fix: the CreateAssociation handler/serializer (populate Status from the new association and echo Targets).
Traces: ssm-node-compliance-items-and-association-status#setup#12

Cause 5 of 7: an association never reaches a terminal status.
AWS: recorded DescribeAssociation showing AssociationDescription.Status.Name reaching 'Success' (or 'Failed') once the association has been applied to the node.
Emulator: after 37 polls over the 180 s cap, Status is still absent - the response carries only an Overview block, with no Status member at all.
Why: any client (or fixture) that waits for an association to settle hangs; association execution appears to never complete.
Fix: association execution state - the applied association must publish a Status with a terminal Name, which DescribeAssociation then serves.
Traces: ssm-node-compliance-items-and-association-status#setup#13

Cause 6 of 7: UpdateAssociationStatus's response omits Targets.
AWS: recorded AssociationDescription.Targets [{Key 'InstanceIds', Values ['<instance id>']}].
Emulator: member absent.
Why: the update response is not a faithful AssociationDescription, so clients that key off Targets after a status update break.
Fix: association state/serializer (Targets must be persisted at creation and echoed on every AssociationDescription).
Traces: ssm-node-compliance-items-and-association-status#task#19

Cause 7 of 7: DescribeAssociation omits Targets.
AWS: recorded AssociationDescription.Targets [{Key 'InstanceIds', Values ['<instance id>']}].
Emulator: member absent.
Why: the association's targeting is unreadable, so a client cannot tell which nodes an association applies to.
Fix: the DescribeAssociation read of association state (same missing persistence as Cause 6).
Traces: ssm-node-compliance-items-and-association-status#task#20

## Evidence
Replay of simparity-wire-aws-v1, all at a matching 200:
1. DescribeMaintenanceWindowExecutions: WindowExecutions[0].StatusDetails 'The orchestration has been cancelled.' -> missing.
2. GetMaintenanceWindowExecution: StatusDetails 'The orchestration has been cancelled.' -> missing.
3. GetMaintenanceWindowExecutionTaskInvocation: Parameters '{"documentName":"sim2real-probe-ssm-mwdoc-284f51c3","documentVersion":"$DEFAULT"}' -> missing.
4. CreateAssociation: AssociationDescription.Status {Name 'Associated', Message 'Associated with <doc>'} and .Targets [{Key 'InstanceIds', Values ['i-035ca396541f6e3fe']}] -> both missing.
5. DescribeAssociation: Status.Name never in ['Success','Failed'] after 37 attempts, poll capped at 180 s; served body has Overview only.
6. UpdateAssociationStatus: AssociationDescription.Targets -> missing.
7. DescribeAssociation: AssociationDescription.Targets -> missing.

## Steps to Reproduce
Replay the corpus and inspect ssm-maintenance-window-execution-cancelled-while-running#task#8 and #task#9, ssm-maintenance-window-one-time-automation-run#task#10, ssm-node-compliance-items-and-association-status#setup#12, #setup#13, #task#19 and #task#20.
