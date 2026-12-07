Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config
Issue-Key: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config|run#14|Timeout|while time.monotonic() < deadline:
Issue-Commit: c088322033cd942eba2c009516665e1472d2b42c

# ecr__ecs__elbv2: the no-loadBalancers target-registration differential reaches no verdict — neither ECS runningCount nor the wired target group's registration settles inside the 60 s check budget

> _Note: this issue was identified against the code base at commit `c088322033cd942eba2c009516665e1472d2b42c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the ECS-service → ELBv2 target-registration differential never reaches an observable step, so neither its positive control nor its negative control is graded. Failing check: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config.

AWS: two otherwise identical awsvpc/FARGATE ECS services are created in one cluster, one with a `loadBalancers` block naming a target group and one without. AWS converges both to desiredCount: DescribeServices reports runningCount 1 for each. Only the wired service's task becomes a target: DescribeTargetHealth on its target group returns exactly one TargetHealthDescription for the task's ip, while DescribeTargetHealth on a target group no service references keeps returning an empty TargetHealthDescriptions list, sustained (the check samples it for 60 s after the control). Smithy (com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10): DescribeTargetHealth returns TargetHealthDescriptions and declares only TargetGroupNotFoundException / InvalidTargetException / HealthUnavailableException — an unreferenced but existing target group is a successful empty answer, not an error. Registration is an ECS-side effect of the service's `loadBalancers` wiring; nothing in either model makes it unobservable.

Emulator: the replay produces no verdict — the check is killed by the harness at its 60 s cap ("Error: Check timed out after 60.0s"), well inside its own waits (360 s per service for runningCount==1, then 180 s for the wired group's target count==1). So the emulator never got far enough for the suite to see either half of the differential: no runningCount convergence, no registration of the wired task as a target, and therefore no chance to confirm the unused target group stays empty. Every call in that window (ecs:CreateService/DescribeServices, elbv2:DescribeTargetHealth) is served by the emulator, so the non-convergence is the emulator's.

Why: a client cannot observe the causal link it depends on for ECS-behind-ALB deployments — that a service with `loadBalancers` puts its task into the target group and a service without it does not. Against the emulator a correctly wired service looks identical to an unwired one (both target groups stay empty / unsettled), so an operator gets no signal that their service will ever receive traffic, and the negative control proves nothing because the positive control never happened.

Fix: the ECS service lifecycle that must drive tasks to RUNNING and, when `loadBalancers` is present, register the task's ip with the named target group, plus the elbv2 target-group state DescribeTargetHealth reads from. Related open issues that do NOT cover this check: 20261110T220525Z-ecr-ecs-elbv2-the-ecs-container-health-alb.md (the container-health/target-health convergence check), 20261105T143800Z-cloudwatch-ecs-elbv2-logs-3-net-new-causes.md and 20261107T183213Z-cloudformation-ecs-elbv2-an-ecs-service-s-tasks.md (same ECS→target-group registration family under other services).

Traces: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config.

## Evidence
Expected (AWS): DescribeServices reports runningCount 1 for both the service created without `loadBalancers` and the one created with it; DescribeTargetHealth on the wired target group returns exactly 1 TargetHealthDescription (the task's ip); DescribeTargetHealth on the unreferenced target group returns TargetHealthDescriptions == [] on every sample across a 60 s window.

Actual (emulator): "[mismatch] ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config — Error: Check timed out after 60.0s". The check is cut off while polling the emulator (its own budgets are 360 s for runningCount==1 and 180 s for target count==1, neither reached), so no runningCount, no registration and no sustained-empty observation was ever recorded.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Replay check ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config: create a VPC with IGW, two public subnets and a self-referencing SG; create an ECS cluster; register an awsvpc/FARGATE task definition with a container publishing port 80; create a standalone `ip` target group (never referenced) and an ALB with its own `ip` target group and an HTTP:80 forward listener.
3. CreateService twice from the same task definition: once with no `loadBalancers`, once with `loadBalancers` naming the ALB's target group.
4. Poll ecs:DescribeServices for runningCount==1 on both services, then elbv2:DescribeTargetHealth on the wired target group for exactly one target, then sample DescribeTargetHealth on the unreferenced target group for 60 s expecting [].
Observed: step 4 never produces a verdict — the check is killed at the harness's 60 s cap.
