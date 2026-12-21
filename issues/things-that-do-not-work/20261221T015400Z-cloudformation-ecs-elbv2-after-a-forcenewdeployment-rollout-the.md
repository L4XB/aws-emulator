Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecs__elbv2.cfn-ecs-service-health-check-grace-period-positive
Issue-Key: cloudformation__ecs__elbv2.cfn-ecs-service-health-check-grace-period-positive|run#26|AssertionError|assert _task_private_ip(final_task) in healthy_ids, "the surviving new task should be the one reporting healthy"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 3fba48b9ec2b346be137eb249a2cd2b9b80e0b01

# cloudformation__ecs__elbv2: after a forceNewDeployment rollout the surviving RUNNING task is not the healthy ip target — the target group's healthy target is never the new task's awsvpc private IPv4

> _Note: this issue was identified against the code base at commit `3fba48b9ec2b346be137eb249a2cd2b9b80e0b01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1 — a rolling ECS deployment behind an ALB ends with a healthy target that is not the new task.

AWS:      Smithy, ecs UpdateService.forceNewDeployment / CreateService.healthCheckGracePeriodSeconds ("The period of time, in seconds, that the Amazon ECS service scheduler ignores unhealthy Elastic Load Balancing, VPC Lattice, and container health checks after a task has first started") and elasticloadbalancingv2 TargetHealth.State (TargetHealthStateEnum initial|healthy|unhealthy|...; "If the target state is healthy, a reason code is not provided"). When a service with an awsvpc/ip target group rolls a new task definition, the scheduler starts the new task, DescribeTasks publishes its ENI attachment with detail name 'privateIPv4Address', the service registers exactly that address in the target group and deregisters the replaced task's address; once the new task's container listens, DescribeTargetHealth reports THAT address with State 'healthy' and the same task is still lastStatus RUNNING. The healthy target id is the surviving task's private IPv4, never a stale one.

Emulator: the check now gets past the grace-period window — the new task is no longer STOPPED, so the earlier assertion (`lastStatus != "STOPPED"`) passes — and then fails on `assert _task_private_ip(final_task) in healthy_ids` with 'the surviving new task should be the one reporting healthy'. DescribeTargetHealth does report at least one target in State 'healthy' (the wait for min_count=1 healthy returned), but that healthy target id is not the private IPv4 of the RUNNING task DescribeTasks returns: either the replaced task's address is still registered and reported healthy while the new one never is, or the new RUNNING task publishes no 'privateIPv4Address' ENI detail at all (the helper returns None in that case, and None is never in the healthy id set).

Why:     a client that verifies a rollout the way AWS documents — correlate the service's running task with the healthy target in its group — concludes the wrong task is serving traffic. Deployment gates, canary/blue-green promotions and rollback decisions all key on 'is the NEW task the healthy target'; here they read healthy for an address the new task does not own, so a broken rollout looks promoted and a good one cannot be confirmed.

Fix:     the ECS service deployment's target-registration path (register the new task's awsvpc ENI address and deregister the replaced task's on a rolling update) plus the task's ENI attachment publication in DescribeTasks, and the elbv2 target-health state that must report healthy for the registered new address only.

Traces:  cloudformation__ecs__elbv2.cfn-ecs-service-health-check-grace-period-positive. Open issue 20261114T200121Z-cloudformation-ecs-elbv2-2-net-new-causes-cfn.md lists this check id, but its replay key for it is the `lastStatus != "STOPPED"` assertion (the task being stopped with 'Essential container in task exited'), which now passes; the report leaves this check unowned and the failure has moved to the target-identity assertion described here, so it is filed as its own cause.

## Evidence
Suite report, ### cloudformation__ecs__elbv2:
  #### [mismatch] cloudformation__ecs__elbv2.cfn-ecs-service-health-check-grace-period-positive
  File "check_cloudformation__ecs__elbv2_cfn_ecs_service_health_check_grace_period_positive.py", line 74, in run
    assert _task_private_ip(final_task) in healthy_ids, "the surviving new task should be the one reporting healthy"
  AssertionError: the surviving new task should be the one reporting healthy

Expected: after UpdateService(taskDefinition=<slow-start family>, forceNewDeployment=True), DescribeTasks reports the new task at lastStatus RUNNING with an ElasticNetworkInterface attachment carrying detail privateIPv4Address = <ip>, and DescribeTargetHealth for the service's target group reports Target.Id == <ip> with TargetHealth.State 'healthy' (no Reason).
Actual: a 'healthy' target exists in the group but its Target.Id is not the RUNNING task's privateIPv4Address (the task either still is not the registered target, or exposes no privateIPv4Address detail). The preceding assertion `final_task["lastStatus"] == "RUNNING"` passes, so the task survives — only its registration/identity as the healthy target diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the cloudformation, ecs and elbv2 clients.
2. CreateStack with an internet-facing ALB in two subnets, an HTTP listener forwarding to an ip-type target group (HealthCheckIntervalSeconds 5, HealthCheckTimeoutSeconds 3, healthy/unhealthy threshold 2) and an ECS cluster + Fargate (awsvpc) task definition + service with desiredCount 1 and healthCheckGracePeriodSeconds 90.
3. Wait for the service steady (runningCount == 1, PRIMARY rolloutState COMPLETED) and for a 'healthy' target.
4. RegisterTaskDefinition a new family whose only essential container has entryPoint ["sh","-c"] and command ["sleep 25 && nginx -g 'daemon off;'"], containerPort 80.
5. UpdateService(taskDefinition=<new family>, forceNewDeployment=true); ListTasks/DescribeTasks to get the new task ARN.
6. Poll DescribeTargetHealth until a target reports 'healthy', then DescribeTasks the new task.
7. Compare the healthy target ids with the new task's ElasticNetworkInterface privateIPv4Address: observe the healthy target is not that address.
