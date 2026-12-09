Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-automation-rate-control-target-forms
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-automation-rate-control-target-forms ssm-automation-system-variables-resolve-to-the-run-account-and-region ssm-instance-information-empty-legacy-filter-list ssm-session-resume-then-terminate-on-own-node
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeAutomationExecutions|2xx->2xx|$.AutomationExecutionMetadataList
Issue-Key: ssm|DescribeAutomationExecutions|2xx->2xx|$.AutomationExecutionMetadataList[*]
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.AutomationExecutionStatus
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.resolve.account
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.resolve.dateForm
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.resolve.dateTimeForm
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.resolve.execution
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.resolve.partition
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.resolve.region
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].ExecutionStartTime
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Inputs
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].StepStatus
Issue-Key: ssm|DescribeInstanceInformation|2xx->2xx|$.InstanceInformationList[*].AvailabilityZone
Issue-Key: ssm|DescribeInstanceInformation|2xx->2xx|$.InstanceInformationList[*].AvailabilityZoneId
Issue-Key: ssm|StartSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ResumeSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|DescribeSessions|2xx->2xx|$.Sessions[*].OutputUrl
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM automation metadata, node availability zone and session stream URLs diverge

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAutomationExecutions

## Description
Six net-new causes: automation execution records and system-variable resolution, the managed-node availability zone, and the Session Manager stream/output URLs.

Cause 1 of 6: DescribeAutomationExecutions' metadata records carry the wrong rate-control members.
AWS: recorded AutomationExecutionMetadata for a rate-controlled run: the PARENT execution carries MaxConcurrency, MaxErrors, TargetParameterName and Targets [{Key 'ParameterValues', Values [<the parameter values>]}]; each CHILD execution carries Target (the single resolved value) and no MaxConcurrency/MaxErrors/TargetParameterName.
Emulator: the child records also carry TargetParameterName, MaxConcurrency '1' and MaxErrors '0', and the parent's Targets list is empty, so no served record matches the recorded one.
Why: a client distinguishing a rate-control parent from its children (and reading what each child was targeted with) cannot do so.
Fix: the automation execution store's metadata projection (parent vs child member sets) in DescribeAutomationExecutions.
Traces: ssm-automation-rate-control-target-forms#task#9

Cause 2 of 6: an aws:executeScript step that reads automation system variables fails.
AWS: recorded GetAutomationExecution with AutomationExecutionStatus 'Success', Outputs for the step's declared outputs (execution, account, region, partition, dateForm, dateTimeForm), and StepExecutions[0] carrying Inputs (Handler, Runtime, Script and an InputPayload in which {{automation:EXECUTION_ID}}, {{global:ACCOUNT_ID}}, {{global:REGION}}, {{global:AWS_PARTITION}}, {{global:DATE}} and {{global:DATE_TIME}} are resolved to the run's execution id, the caller's account, the request's region, the partition, and dates in YYYY-MM-DD / YYYY-MM-DD_HH.MM.SS form) plus Outputs (OutputPayload, ExecutedRuntime, ScriptExecutionId).
Emulator: AutomationExecutionStatus 'Failed', no Outputs, and StepExecutions[0] has neither Inputs nor Outputs nor an ExecutionStartTime.
Why: runbooks that use SSM system variables - the documented way to reach account/region/execution context - cannot run at all.
Fix: the automation engine's variable resolution for the automation:/global: namespaces and the aws:executeScript step's input/output recording.
Traces: ssm-automation-system-variables-resolve-to-the-run-account-and-region#task#4

Cause 3 of 6: DescribeInstanceInformation omits the node's availability zone.
AWS: recorded InstanceInformationList[0].AvailabilityZone (the zone name of the node's EC2 instance, e.g. '<region>a') and AvailabilityZoneId.
Emulator: both members absent.
Why: zone-aware placement and reporting over managed nodes is impossible; clients that group nodes by AZ see nothing.
Fix: the managed-node record (carry the instance's AZ/AZ id from EC2 state) and the DescribeInstanceInformation serializer.
Traces: ssm-instance-information-empty-legacy-filter-list#task#8 (cluster also covers task#9)

Cause 4 of 6: StartSession returns a StreamUrl on a loopback address with an emulator-minted channel id.
AWS: recorded StreamUrl is a wss:// URL on the Session Manager messages endpoint for the request's region, with path /v1/data-channel/<SessionId> (the SessionId the same response returns) and a token query parameter - i.e. an address the client is reached on, naming the session.
Emulator: 'wss://127.0.0.1:38365/v1/data-channel/emulator-<uuid>?stream=input' - a loopback host (not the address the caller reached the service on) and an internal channel id unrelated to SessionId.
Why: a client cannot open the data channel: the announced address is not routable from where it called, and the path does not name its session. Hosts and ports are environment-specific, so the requirement is the form - the endpoint the caller is served on and the SessionId in the path - not this literal URL. Related open issues 20261117T140330Z-ec2-ssm-the-session-manager-data-channel-is.md and 20261207T131118Z-ec2-ssm-the-session-manager-data-channel-now.md describe the channel's behaviour once opened; neither owns this cluster.
Fix: the StartSession handler's StreamUrl construction (advertise the serving endpoint and the SessionId).
Traces: ssm-session-resume-then-terminate-on-own-node#task#15

Cause 5 of 6: ResumeSession returns the same malformed StreamUrl.
AWS: recorded StreamUrl of the same form as Cause 4, naming the resumed SessionId.
Emulator: the identical loopback URL with the internal channel id - and the same value as StartSession returned, so a resumed session is indistinguishable from the original.
Why: resuming a session yields an unusable address.
Fix: the ResumeSession handler's StreamUrl construction (share Cause 4's builder, keyed by the session being resumed).
Traces: ssm-session-resume-then-terminate-on-own-node#task#16

Cause 6 of 6: DescribeSessions omits OutputUrl.
AWS: recorded Sessions[0].OutputUrl present as an (empty) structure when no S3/CloudWatch output is configured.
Emulator: the OutputUrl member is absent.
Why: clients that read session output locations must handle a missing member instead of the modeled structure.
Fix: the DescribeSessions serializer (always emit the OutputUrl structure).
Traces: ssm-session-resume-then-terminate-on-own-node#task#18

## Evidence
Replay of simparity-wire-aws-v1, all at a matching 200:
1. DescribeAutomationExecutions: AutomationExecutionMetadataList[0..2] mismatched - child records gained TargetParameterName/MaxConcurrency '1'/MaxErrors '0'; parent Targets [] instead of [{Key 'ParameterValues', Values ['PT1S']}].
2. GetAutomationExecution: AutomationExecutionStatus 'Success' -> 'Failed'; Outputs.resolve.* missing; StepExecutions[0].Inputs/.Outputs/.ExecutionStartTime missing.
3. DescribeInstanceInformation: AvailabilityZone 'us-west-2a' and AvailabilityZoneId -> both missing (2 steps).
4. StartSession: StreamUrl expected to satisfy the recorded shape; got 'wss://127.0.0.1:38365/v1/data-channel/emulator-b3454eb5-6704-4b98-be8e-c5ddaf4c0d7d?stream=input'.
5. ResumeSession: same expected shape; got the identical loopback URL.
6. DescribeSessions: Sessions[0].OutputUrl {} -> missing.

## Steps to Reproduce
Replay the corpus and inspect ssm-automation-rate-control-target-forms#task#9, ssm-automation-system-variables-resolve-to-the-run-account-and-region#task#4, ssm-instance-information-empty-legacy-filter-list#task#8, ssm-session-resume-then-terminate-on-own-node#task#15, #task#16 and #task#18.
