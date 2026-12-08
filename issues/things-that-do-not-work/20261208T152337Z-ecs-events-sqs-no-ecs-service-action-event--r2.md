Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Key: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling|_receive#30|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=wait_s)
Issue-Commit: d3cdc3eb833ca7c473426cfa360f1f212d67d6fd

# ecs__events__sqs: no 'ECS Service Action' event is observable — an unpullable image produces no SERVICE_TASK_CONFIGURATION_FAILURE and a healthy sibling no SERVICE_STEADY_STATE, so the per-service resources scoping negative reaches no verdict

> _Note: this issue was identified against the code base at commit `d3cdc3eb833ca7c473426cfa360f1f212d67d6fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
One net-new cause under the ecs__events__sqs heading, grounded in the single failing check listed in trace_ids. The replay report did not mark it ALREADY FILED and did not mark it OWNED by an open issue. The only open issue in this heading, 20261207T053702Z-ecs-events-sqs-ecs-deployment-state-change-events-in-progress-completed.md, concerns the 'ECS Deployment State Change' detail-type and does not cover the service-level 'ECS Service Action' detail-type below. Resolved issues 20261125T024526Z-ecs-events-sqs-no-ecs-service-action-event.md and 20261206T082443Z-ecs-events-sqs-2-causes-no-ecs-deployment.md carried exactly this check id and claimed this cause fixed; a resolved issue never covers a live failure and this run shows the identical symptom, so the cause is re-grounded here. The failure is a budget cut-off, not a refusal of a call, so this is not opened as a REOPENS.

Cause 1 of 1: the 'ECS Service Action' detail-type is never observable on an EventBridge rule's SQS target, so neither a service's task-configuration failure nor a healthy service's steady state is delivered, and the per-service `resources` scoping that must withhold one service's failure from another service's rule cannot be exercised. Failing check id: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling.

AWS: Smithy models CreateService (serviceName @required, taskDefinition, desiredCount, launchType, networkConfiguration, deploymentConfiguration; errors ClientException/ClusterNotFoundException/InvalidParameterException 400, ServerException 500) and its returned serviceArn, but says nothing about eventing, so the envelope is recorded/documented behavior only (ECS developer guide, 'ECS service action events'). Recorded behavior: a FARGATE service of desiredCount 1 whose container image tag does not exist publishes to the default bus an envelope with source 'aws.ecs', detail-type 'ECS Service Action', detail.eventName 'SERVICE_TASK_CONFIGURATION_FAILURE', detail.eventType 'ERROR', detail.clusterArn equal to the cluster ARN, resources exactly [that service's ARN], and detail.reason whose fixed text begins 'CannotPullContainerError' followed by the image reference from the task definition in the request that could not be pulled; a healthy sibling service in the same cluster publishes the same detail-type with detail.eventName 'SERVICE_STEADY_STATE', detail.eventType 'INFO' and resources exactly [its own service ARN]. Because `resources` names exactly one service, a rule scoped to the healthy service's ARN receives its SERVICE_STEADY_STATE and never the sibling's failure, even when that rule additionally filters detail.eventName on SERVICE_TASK_CONFIGURATION_FAILURE.

Emulator: CreateService is accepted and returns the predicted service ARNs (the check's ARN assertions passed), but all three target queues — bad-service-scoped, good-service-scoped, and the near-miss rule scoped to the good service while filtering eventName on the failure — stay empty, and the replay is killed at the 60 s budget ('Error: Check timed out after 60.0s', the check's own event barrier allows 300 s), so no 'ECS Service Action' envelope is ever observed and neither the positive nor the negative leg is graded. Hypothesis: the ECS service scheduler records no task-configuration failure for an unpullable image and no steady-state transition, and/or there is no ECS→EventBridge emitter for the 'ECS Service Action' detail-type, so the rules match nothing.

Why: a client that alarms on SERVICE_TASK_CONFIGURATION_FAILURE gets no signal that a service cannot pull its image, and gets no SERVICE_STEADY_STATE for one that became healthy, so a permanently failing deployment is indistinguishable from a healthy one. Because every rule is silent, an absence can never be read as correct scoping either: the negative contract (one service's failure must not reach another service's rule) is unverifiable rather than satisfied.

Fix: the ECS service scheduler path that must record a task-configuration failure (CannotPullContainerError naming the offending image) and a service reaching steady state, plus the ECS→EventBridge emitter for detail-type 'ECS Service Action' (detail.eventName, detail.eventType, detail.clusterArn, detail.reason and the per-service `resources` scoping) and the rule-matching/SQS-delivery path that routes it to the target queue.

Traces: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling.

## Evidence
Failing check: [mismatch] ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Reported detail: 'Error: Check timed out after 60.0s' (no assertion reached; the check's own event barrier allows 300 s and its teardown 240 s).

Expected (AWS): with one cluster, two FARGATE services of desiredCount 1 (one on a revision whose image tag does not exist, one on a valid image, both with deploymentCircuitBreaker disabled) and three ENABLED rules on {"source":["aws.ecs"],"detail-type":["ECS Service Action"]} scoped by resources (bad ARN / good ARN / good ARN plus detail.eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE]), each targeting its own SQS queue with an events.amazonaws.com send policy:
  - the bad-scoped queue receives detail.eventName SERVICE_TASK_CONFIGURATION_FAILURE with detail.eventType 'ERROR', detail.clusterArn = the cluster ARN, resources = [the bad service's ARN] and detail.reason beginning 'CannotPullContainerError' and naming the missing image reference;
  - both good-scoped queues receive detail.eventName SERVICE_STEADY_STATE with detail.eventType 'INFO' and resources = [the good service's ARN];
  - no failure envelope appears on the near-miss queue, because its resources names only the good service.

Actual (emulator): CreateService succeeds and the serviceArns match the predicted ARNs, then none of the three queues ever receives an 'ECS Service Action' envelope; the receive loop consumes the whole replay budget and the harness terminates the check at 60 s, leaving no verdict for the delivered failure, the steady-state signal or the withholding.

## Steps to Reproduce
1. Build and boot the emulator; ensure the ECS service-linked role exists.
2. ecs create-cluster --cluster-name <cluster>.
3. ecs register-task-definition twice in one family (networkMode awsvpc, requiresCompatibilities FARGATE, cpu 256, memory 512): one container image public.ecr.aws/docker/library/busybox:latest, one public.ecr.aws/docker/library/busybox:<tag-that-does-not-exist>.
4. For each of three labels: sqs create-queue, set its Policy to allow Principal {"Service":"events.amazonaws.com"} Action sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = the rule ARN; events put-rule --state ENABLED with pattern {"source":["aws.ecs"],"detail-type":["ECS Service Action"],"resources":[<bad|good service ARN>]} (third rule: good ARN plus "detail":{"eventName":["SERVICE_TASK_CONFIGURATION_FAILURE","SERVICE_STEADY_STATE"]}); events put-targets to that queue. Do this BEFORE creating the services.
5. Create a public subnet + security group, then ecs create-service twice (launchType FARGATE, desiredCount 1, awsvpcConfiguration with assignPublicIp ENABLED, deploymentConfiguration deploymentCircuitBreaker {enable:false, rollback:false}): one on the unpullable revision, one on the good revision.
6. sqs receive-message in a loop on each queue. Observe that all three stay empty: no SERVICE_TASK_CONFIGURATION_FAILURE on the bad-scoped queue and no SERVICE_STEADY_STATE on either good-scoped queue.
