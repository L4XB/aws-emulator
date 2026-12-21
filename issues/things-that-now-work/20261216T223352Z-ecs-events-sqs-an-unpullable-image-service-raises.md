Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# ecs__events__sqs: an unpullable-image service raises no task configuration failure, so no 'ECS Service Action' event reaches the scoped rule or is withheld from the sibling

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: a service whose task definition names an image tag that cannot be pulled never produces the SERVICE_TASK_CONFIGURATION_FAILURE 'ECS Service Action' event, so neither its delivery to the rule scoped to that service's ARN nor its withholding from a healthy sibling's rule can be observed.

AWS: recorded behavior only. A FARGATE service created with deploymentCircuitBreaker disabled on a task definition whose image tag does not exist keeps failing task starts and publishes an 'ECS Service Action' event with eventType ERROR, eventName SERVICE_TASK_CONFIGURATION_FAILURE and reason CannotPullContainerError, whose `resources` names ONLY that service's ARN (arn:aws:ecs:<region>:<account>:service/<cluster>/<serviceName>); a rule whose pattern scopes `resources` to a healthy sibling service receives only that sibling's SERVICE_STEADY_STATE and never the failure. The failure is also where Smithy's Container.reason ("additional details about a running or stopped container") and Task.stopCode/stoppedReason are populated for the stopped tasks.

Emulator: the check is killed at the harness budget — 'the check timed out: its process outlived its 60s budget and was killed'. CreateService is accepted for both the unpullable-image service and the healthy sibling (the predicted service ARNs match CreateService's own answer), but no 'ECS Service Action' event is ever delivered to any of the three rule queues (the bad-service-scoped rule, the good-service-scoped rule and the near-miss rule that additionally filters detail.eventName), so neither the positive delivery nor the negative withholding is graded.

Why: a client that watches ECS Service Action events to detect a broken deployment — an image tag that was never pushed, a bad repository reference — is never told; the service appears to be provisioning forever, and rule-scoping by service ARN cannot be validated because nothing is published at all.

Fix: the ECS service scheduler's task-start/image-pull failure path (recording CannotPullContainerError on the failing tasks) and the 'ECS Service Action' event publisher that must emit SERVICE_TASK_CONFIGURATION_FAILURE with `resources` carrying only the failing service's ARN, plus SERVICE_STEADY_STATE for a converged service.

Related open issues, which do NOT carry this check's replay key: 20261216T202848Z-ecs-events-sqs-deployment-pause-hooks-never-reach.md (its cause 2 describes the same behavior), 20261216T175229Z-ecs-events-sqs-an-unpullable-image-ecs-service.md and 20261208T152337Z-ecs-events-sqs-no-ecs-service-action-event--r2.md. This filing exists to bind the replay key of the failing check above.

Traces: the failing check listed in trace_ids.

## Evidence
Expected: the unpullable-image service publishes an 'ECS Service Action' event (eventType ERROR, eventName SERVICE_TASK_CONFIGURATION_FAILURE, reason CannotPullContainerError) whose `resources` lists only its own service ARN, delivered to the rule scoped to that ARN; the healthy sibling's rules receive only SERVICE_STEADY_STATE and never the failure.
Actual: 'the check timed out: its process outlived its 60s budget and was killed'. No 'ECS Service Action' event is delivered to any of the three queues within the check's 300 s event window, so neither the delivery nor the negative-delivery half can be asserted.

## Steps to Reproduce
1. CreateCluster and ensure the ECS service-linked role; create a public subnet and security group.
2. PutRule three rules on source aws.ecs / detail-type 'ECS Service Action' before the services exist — one scoped resources=[<bad service ARN>], one resources=[<good service ARN>], one resources=[<good service ARN>] plus detail.eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE] — each with an SQS queue target.
3. RegisterTaskDefinition twice from one family: one with a pullable image, one with a nonexistent tag.
4. CreateService for both (launchType FARGATE, desiredCount 1, awsvpc, deploymentCircuitBreaker disabled).
5. Poll the three queues for the failure and steady-state events — nothing arrives and the check is killed at its budget.
