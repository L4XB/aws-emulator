Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__lambda__sqs.hook-status-outside-enum-refused-traffic-held
Issue-Key: codedeploy__lambda__sqs.hook-status-outside-enum-refused-traffic-held|run#35|AssertionError|assert refused == ("InvalidLifecycleEventHookExecutionStatusException",
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# codedeploy__lambda__sqs: PutLifecycleEventHookExecutionStatus refuses an out-of-enum status with a constraint-violation message instead of CodeDeploy's own wording

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleEventHookExecutionStatus

## Description
Cause 1 of 1: the refusal message for a hook status outside the enum is the generic SDK constraint text rather than the message CodeDeploy returns.

AWS: recorded behaviour only for the text (InvalidLifecycleEventHookExecutionStatusException is the modelled error). Reporting a status that is not in the LifecycleEventStatus enum is refused with code InvalidLifecycleEventHookExecutionStatusException and message `Unsupported Container lifecycle event hook execution status <status>` — the fixed text is `Unsupported Container lifecycle event hook execution status `, and the only variable part is the status value taken from the request. The deployment holds its traffic shift, the alias keeps serving the previous version.

Emulator: the code is right but the message is the generic enum-constraint rendering: `Value 'Passed' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Pending, InProgress, Succeeded, Failed, Skipped, Unknown]`.

Why: a hook implementation that matches on the message to decide whether to retry or abort does not recognise the refusal, and the error reads as a client-side shape violation rather than CodeDeploy's own rejection of the value.

Fix: the PutLifecycleEventHookExecutionStatus handler's validation in CodeDeploy — raise InvalidLifecycleEventHookExecutionStatusException with AWS's message, templated on the submitted status.

Traces: codedeploy__lambda__sqs.hook-status-outside-enum-refused-traffic-held.

## Evidence
Expected: ('InvalidLifecycleEventHookExecutionStatusException', "Unsupported Container lifecycle event hook execution status Passed").
Actual: ('InvalidLifecycleEventHookExecutionStatusException', "Value 'Passed' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Pending, InProgress, Succeeded, Failed, Skipped, Unknown]").

## Steps to Reproduce
1. Start a Lambda deployment with a lifecycle hook and capture the lifecycleEventHookExecutionId the hook is invoked with.
2. Call PutLifecycleEventHookExecutionStatus(deploymentId=..., lifecycleEventHookExecutionId=..., status='Passed').
3. Compare the error message with CodeDeploy's 'Unsupported Container lifecycle event hook execution status Passed'.
