Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config
Issue-Key: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config|run#14|Timeout|while time.monotonic() < deadline:
Issue-Commit: 1d325755acd9d8bf489e265f2dcfc84ab07a574a

# ecr__ecs__elbv2: an ECS service created with a loadBalancers block never registers its task as an ELBv2 target, so the no-loadBalancers negative control reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `1d325755acd9d8bf489e265f2dcfc84ab07a574a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1 — ECS→ELBv2 target registration never happens, so the positive control of the "no loadBalancers ⇒ no registration" differential never settles and the check is cut off at its 60 s budget with no verdict. Failing check: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config.

AWS: an ECS service whose CreateService request carries a `loadBalancers` entry (targetGroupArn + containerName + containerPort) has each of its running tasks registered as a target in that target group. Smithy (ECS, com-amazonaws-ecs-amazonec2containerservicev20141113): shape `LoadBalancer` — "The load balancer configuration to use with a service or task set. When you add, update, or remove a load balancer configuration, Amazon ECS starts a new deployment with the updated Elastic Load Balancing configuration. This causes tasks to register to and deregister from load balancers." For an `awsvpc`/FARGATE service against a `TargetType: ip` target group, elbv2 DescribeTargetHealth on that target group therefore returns one TargetHealthDescription per running task (Target.Id = the task ENI's private IP, Target.Port = the container port), transitioning initial → healthy once the health check passes. A target group that no service references stays empty: DescribeTargetHealth returns `TargetHealthDescriptions: []`. The pairing of those two facts is the behaviour under test — the emptiness of the unwired group only means something once the wired group is observed non-empty.

Emulator: the wired service's task never appears in its target group. The check drives the whole scenario against the emulator (VPC/subnets/SG, cluster, awsvpc FARGATE task definition, one target group left unwired, one ALB + target group + listener, then two identical services — one without `loadBalancers`, one with it), waits for both services to report runningCount == 1, and then polls DescribeTargetHealth on the WIRED target group for one target (budget 180 s). That positive control never becomes non-empty, so the check never reaches its sustained 60 s assertion on the unwired group and is killed: "Error: Check timed out after 60.0s". No elbv2 refusal and no ECS refusal is returned — the registration effect simply does not occur, which is the same shape of defect already open for other service groupings (e.g. 20261107T183213Z-cloudformation-ecs-elbv2-an-ecs-service-s-tasks.md, 20261105T143800Z-cloudwatch-ecs-elbv2-logs-3-net-new-causes.md); neither of those open issues carries this check's replay key, and this grouping (ecr__ecs__elbv2) is not covered by them.

Why: a client that wires an ECS service to a target group and then waits (directly, or via a CFN/CDK deploy, a deployment-circuit-breaker, or an ALB health gate) for its tasks to show up in DescribeTargetHealth waits forever against the emulator, and never sees the task's IP/port registered or its health transition. Negative controls built on the same signal are also unusable: because the wired group is empty too, an empty unwired group proves nothing, so a user cannot distinguish "my loadBalancers wiring is missing" from "registration is not implemented".

Fix: the ECS service/deployment reconciler that owns a service's `loadBalancers` list must, when a task reaches RUNNING, register that task's awsvpc ENI address and the mapped containerPort into the referenced target group's membership in ELBv2 state (and deregister it when the task stops or the loadBalancers entry is removed), so elbv2 DescribeTargetHealth serves one TargetHealthDescription per running task and continues to serve an empty list for target groups no service references.

Traces: ecr__ecs__elbv2.elbv2-no-target-registration-without-service-lb-config (mismatch; killed at the 60 s budget while polling DescribeTargetHealth on the wired target group).

## Evidence
Expected (AWS): after CreateService with loadBalancers=[{targetGroupArn: <wired TG>, containerName: app, containerPort: 80}] and runningCount == 1, elbv2.DescribeTargetHealth(TargetGroupArn=<wired TG>) returns exactly one TargetHealthDescription (Target.Id = the task's ENI private IPv4, Target.Port = 80), while DescribeTargetHealth on the target group no service references returns TargetHealthDescriptions: [] for the whole observation window.

Actual (emulator): DescribeTargetHealth(TargetGroupArn=<wired TG>) keeps returning TargetHealthDescriptions: [] — the positive control `_wait_target_count(ctx, tg_wired, 1, timeout_s=180)` never satisfies its predicate, the check's sustained 60 s assertion on the unwired group is never reached, and the run ends with "Error: Check timed out after 60.0s". Both services do report runningCount == 1, so the stall is specifically the registration effect, not task placement.

## Steps to Reproduce
1. ec2: create a VPC (10.99.0.0/16), two subnets in two AZs with MapPublicIpOnLaunch, an IGW + default route, and a security group allowing tcp 0-65535 from itself.
2. ecs: CreateCluster; RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512 and one container `app` (busybox httpd) with portMappings containerPort 80/tcp.
3. elbv2: CreateTargetGroup A (HTTP:80, TargetType=ip, in that VPC) and leave it unreferenced. CreateLoadBalancer (application, internet-facing, both subnets) + CreateTargetGroup B (same settings, with an HTTP / health check) + CreateListener forwarding to B.
4. ecs: CreateService #1 with launchType=FARGATE, awsvpcConfiguration over those subnets/SG, desiredCount=1 and NO loadBalancers. CreateService #2 identical but with loadBalancers=[{targetGroupArn: B, containerName: app, containerPort: 80}] and healthCheckGracePeriodSeconds=120.
5. Poll DescribeServices until both services report runningCount == 1 (both do).
6. Poll elbv2 DescribeTargetHealth(TargetGroupArn=B) for one TargetHealthDescription: it stays [] until the budget ends, so the sustained check that DescribeTargetHealth(TargetGroupArn=A) stays [] is never graded.

## Resolution
Cause 1 of 1 — "ECS→ELBv2 target registration never happens" — is DECLINED: the registration
effect is present and is made per RUNNING TASK of the binding, which is now pinned over a set of
placements rather than for the one shape the report describes.

Where the effect lives:
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/state/load_balancer_targets.rs`
(`load_balancer_target_registrations` builds the set of targets the live tasks of every ACTIVE
service's bindings owe, `reconcile_target_group_registrations` writes it into the Elastic Load
Balancing v2 store through the one shared engine, and `settle_load_balancer_targets` is called by
every Amazon ECS door that moves a task plus the clock pump in
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/state/task_events.rs`,
so a client that makes no further Amazon ECS call still sees the registration appear). A task of a
load-balanced service is `ACTIVATING` until the group HOLDS its target
(`state/load_balancer_target_health.rs`), so the order the report states as its observable —
`runningCount == 1` first, one `TargetHealthDescription` after — holds by construction.

Driven end to end over the reported network (VPC 10.99.0.0/16, two public subnets in two zones, an
internet gateway with a default route, a security group admitting itself, an `awsvpc`/FARGATE
revision whose container serves HTTP on 80, one unreferenced `ip` target group beside an
ALB + `ip` target group + listener, then the two identical services), the wired group reports one
`TargetHealthDescription` (`Target.Id` = the task ENI's private IPv4 address, `Target.Port` = 80)
about one and a half seconds after `CreateService`, while the unreferenced group stays empty on
every read.

Pinned by `core/router/tests/all/ecs_binding_registers_every_running_task.rs` (added here: one
registration per running task, over rows that differ in `desiredCount` and in how many subnets the
placement spans, beside a service that declares no `loadBalancers` and a group nothing binds) and
by the suites that already covered the other generalisations of the same rule:
`core/router/tests/all/elbv2_unbound_group_stays_empty_beside_its_registered_ecs_task.rs`,
`core/router/tests/all/ecs_service_registers_its_task_in_every_bound_group.rs`,
`core/router/tests/all/ecs_load_balanced_task_runs_once_its_target_is_registered.rs` and
`core/router/tests/all/ecs_target_registration_over_every_path_to_the_registry.rs`.

Why the replay key cannot clear, and why a later scan should not re-file this as a missing
registration: the check body ENDS with a 60 s sustained-emptiness window over the unreferenced
group (`_wait_running_count` -> `_wait_target_count(tg_wired, 1, 180)` -> a 60 s loop asserting
`describe_target_health(tg_unused) == []`), while the replay harness kills a check at 60.0 s, so
the check cannot complete inside its own budget however fast the emulator converges. The replay
run confirms where the budget goes: the kill lands in that trailing loop (`run#14`, at its
`while time.monotonic() < deadline:` line) and not in the poll helpers earlier filings of this same
check named (`_poll_until#9`, `_poll_until#11`), i.e. both `runningCount` waits and the
positive-control target poll are satisfied first. Earlier filings of the same check reached the
same conclusion (`issues/things-that-now-work/20261201T142336Z-ecr-ecs-elbv2-an-ecs-service-with-a-1775fe.md`,
`issues/things-that-now-work/20261128T225213Z-ecr-ecs-elbv2-an-ecs-service-with-a.md`,
`issues/things-that-now-work/20261121T212846Z-ecr-ecs-elbv2-the-no-loadbalancers-target-registration.md`).
