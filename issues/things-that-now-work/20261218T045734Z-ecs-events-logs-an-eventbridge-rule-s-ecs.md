Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# ecs__events__logs: an EventBridge rule's ECS target launches no task at all, so the iam:PassRole launch differential reaches no verdict

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule with an ECS (Fargate RunTask) target never launches a task, not even for the control target whose invocation role DOES carry iam:PassRole, so the check that proves a target without iam:PassRole launches nothing while the granted twin launches is killed at its budget before its first barrier.

AWS: recorded behavior only for the delivery step — the EventBridge model binds PutTargets/PutEvents and the recording shows both accepted (FailedEntryCount 0), after which AWS assumes the target's RoleArn, calls ecs:RunTask for the ECS target and the task's awslogs driver writes the container's output to the configured log group; the task is then visible through ecs ListTasks/DescribeTasks with the target's containerOverrides. AWS documents that an ECS target whose invocation role lacks iam:PassRole for the task/execution roles launches nothing, and that granting exactly iam:PassRole (Condition iam:PassedToService = ecs-tasks.amazonaws.com) makes the same target launch for a subsequent event.

Emulator: PutTargets and PutEvents are accepted (FailedEntryCount 0) and then nothing happens on either leg. The replay reports `the check timed out: its process outlived its 60s budget and was killed` — the control target's proof barrier (`control target never ran`) never clears, so the emulator never gets as far as the negative leg, the ListTasks/DescribeTasks assertions, or the post-repair leg. No task appears for the PassRole-granted target and no log event reaches the group named in the task definition's awslogs configuration.

Why: a client that wires an EventBridge rule to an ECS target gets an accepted PutTargets and a rule that fires into the void: no task, no container output, and nothing in ListTasks/DescribeTasks. Because the control path is dead, the emulator also cannot distinguish "blocked because the role lacks iam:PassRole" from "nothing launches ever" — an authorization contract silently reads as satisfied for the wrong reason.

Fix: the EventBridge rule-target delivery path for ECS targets (the component that assumes the target RoleArn and issues ecs:RunTask) and the ECS task lifecycle/awslogs delivery it depends on, including the iam:PassRole authorization check that should gate it. Look-alike open issues 20261217T103557Z-ecs-events-logs-the-eventbridge-ecs-target-iam.md and 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md cover the same area but carry no replay key for this check; de-duplicate against them.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Expected: after PutTargets (two ECS targets on one rule, one role with iam:PassRole and one without) and PutEvents, the control target launches a Fargate task whose container writes its marker line into the configured log group within the check's 600s proof window, a second post-barrier event launches a second task in a NEW log stream, ListTasks/DescribeTasks shows >= 2 control tasks and 0 tasks for the role without iam:PassRole, and after attaching an iam:PassRole policy the previously broken target launches a task for a freshly published event.
Actual: [mismatch] ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted — `the check timed out: its process outlived its 60s budget and was killed`. The first barrier (`control target never ran`) never clears: no task is launched for the PassRole-granted control target and no marker line reaches the log group, so none of the differential assertions is ever evaluated.

## Steps to Reproduce
1. ecs CreateCluster; logs CreateLogGroup; RegisterTaskDefinition (Fargate, awslogs driver pointed at that group).
2. iam CreateRole twice for events.amazonaws.com: one with ecs:RunTask + iam:PassRole (Condition iam:PassedToService = ecs-tasks.amazonaws.com), one with ecs:RunTask only.
3. events PutRule, then PutTargets with two ECS targets (one per role) whose containerOverrides echo distinct markers; assert FailedEntryCount == 0.
4. events PutEvents matching the rule, then poll the log group and ecs ListTasks/DescribeTasks for the control target's task.
5. Observe no task and no log event for EITHER target.
6. Re-replay: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
