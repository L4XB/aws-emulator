Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: a37c4b75070285c01f2501a7d9c23160aede91d5

# ecs__events__logs: an EventBridge rule's ECS target still launches no task, so the iam:PassRole launch differential reaches no verdict

> _Note: this issue was identified against the code base at commit `a37c4b75070285c01f2501a7d9c23160aede91d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose target is an ECS task never launches the task its fully entitled (control) target is allowed to launch, so the scenario never reaches its first barrier and the runner kills the check.
  AWS: recorded behavior only — EventBridge models PutRule/PutTargets/PutEvents but not the launch itself. A rule matching {source, detail-type} with two ECS targets that differ only in whether their RoleArn holds iam:PassRole on the task's execution role accepts BOTH targets (PutTargets answers FailedEntryCount 0; the PassRole evaluation happens at invocation, not at registration). Every matching PutEvents then launches a Fargate task for the control target, whose container override command writes its marker line ('<control-marker>-<token>', the token taken from the published event detail) into the task definition's configured awslogs log group, one new log stream per task; and launches nothing at all for the target whose role lacks iam:PassRole — ListTasks/DescribeTasks show no task carrying that target's override, and its marker line never appears. After exactly iam:PassRole on the execution role (condition iam:PassedToService=ecs-tasks.amazonaws.com) is granted to the broken role, a newly published event makes that SAME target launch a task whose containerOverrides carry its own command, and no pre-repair event is replayed.
  Emulator: the control target's marker line never appears in the log group. The check republishes the matching event every 60s and polls for up to 600s; it is killed first — 'the check timed out: its process outlived its 60s budget and was killed' — so the fully permitted ECS target never launched a task, and the scenario never reaches either the negative assertion (no task for the role without PassRole) or the post-repair launch. Hypothesis: the EventBridge target-invocation path never calls RunTask for an ECS target at all (or the launched task never runs its container and never delivers container stdout to awslogs); the replay output shows only that the proof line never arrives.
  Why: event-driven task launch is inert. A client that schedules or reacts to events by launching ECS tasks sees its events accepted (FailedEntryCount 0) and nothing run, with no failure anywhere to explain it, and cannot distinguish that silence from the IAM refusal the same wiring is supposed to produce for an unentitled role — so the PassRole guard it depends on for least-privilege is unverifiable.
  Fix: the EventBridge target-invocation path for ECS targets (RunTask invocation from a matched rule, carrying the target's container overrides and network configuration) and its iam:PassRole evaluation against the target's RoleArn; and the awslogs delivery of the launched container's stdout.
  Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted

Related open issues naming the same scenario from earlier sweeps — none of them is marked by the replay report as owning this check's replay key, so this cause is still live and is re-grounded here: 20261219T150317Z-ecs-events-logs-an-eventbridge-ecs-target-launches-3b032a.md, 20261219T131735Z-ecs-events-logs-an-eventbridge-rule-s-ecs-93532d.md, 20261218T071440Z-ecs-events-logs-an-eventbridge-rule-s-ecs-1e1586.md, 20261218T045734Z-ecs-events-logs-an-eventbridge-rule-s-ecs.md, 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md. Also related but distinct: 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md (awslogs delivery for awsvpc tasks).

## Evidence
From the simparity-behavioral-aws-v1 replay against this checkout.

Check ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted, verdict [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): PutTargets accepts both ECS targets (FailedEntryCount 0); each matching PutEvents launches the control target's Fargate task, which writes '<control-marker>-<token>' into the configured log group in its own new log stream; no task and no marker line for the target whose role lacks iam:PassRole; after granting iam:PassRole on the execution role, a post-repair event launches that target with its own containerOverrides command ['sh','-c','echo <bad-marker>-<token>'] and no pre-repair token is replayed.
Actual: the check is killed at barrier 1 — the control target's proof line never appears in the log group even though the event is republished every 60s (the check's own deadline is 600s), i.e. the rule invokes no RunTask at all, so nothing downstream of the first barrier is ever graded.

(The cluster/log-group/role/task-definition names and the event tokens are per-run values generated by the check and are not part of any requirement.)

## Steps to Reproduce
1. Create an ECS cluster, a CloudWatch Logs log group, a task execution role, and a Fargate task definition whose container uses the awslogs driver into that group.
2. Create two EventBridge invocation roles that differ only in holding iam:PassRole on the execution role (condition iam:PassedToService=ecs-tasks.amazonaws.com).
3. PutRule with EventPattern {"source":["sim2real.xsvc.ecs2"],"detail-type":["sim2real launch request"]}, then PutTargets with two ECS targets sharing the cluster/task definition/network configuration and differing only in RoleArn and in a distinguishing container-override command. Expect FailedEntryCount 0.
4. PutEvents a matching event (FailedEntryCount 0).
5. Poll the log group for the control target's marker line and ListTasks on the cluster.
   Observed: no log stream, no marker line, and no launched task for EITHER target — the rule invokes no RunTask — so the check exhausts the runner's budget.
   AWS: the control target's task runs and logs its marker; the target without iam:PassRole launches nothing.
6. Grant iam:PassRole to the second role and publish a new matching event: AWS launches that target's task; the emulator still launches nothing.

Then re-replay: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
