Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed
Issue-Key: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed|_settle_rule#11|Timeout|time.sleep(interval_s)
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecs__events__sqs: no 'ECS Deployment State Change' event is ever observable — the IN_PROGRESS / COMPLETED / FAILED deployment-event sequence reaches no verdict

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: an ECS service deployment emits no 'ECS Deployment State Change' events to an EventBridge rule's SQS target, so neither the healthy leg (SERVICE_DEPLOYMENT_IN_PROGRESS then SERVICE_DEPLOYMENT_COMPLETED, INFO) nor the circuit-breaker leg (SERVICE_DEPLOYMENT_FAILED, ERROR, naming the failed deploymentId) is observable and the check is cut off at its budget. Neighbouring open issues cover different behaviour and carry neither this check's replay key nor this detail type: 20261208T152337Z-ecs-events-sqs-no-ecs-service-action-event--r2.md is about the 'ECS Service Action' detail type, and 20261110T175605Z-ecs-service-deployments-never-reflect-the-circuit-breaker.md is a WIRE issue about the deployment records DescribeServices/ListServiceDeployments report, not about EventBridge delivery.
AWS: recorded behavior only (the ECS Smithy model does not describe EventBridge payloads) — AWS documents ECS service deployment events: a deployment delivers events of detail-type 'ECS Deployment State Change' from source aws.ecs to any matching EventBridge rule, with detail.eventType INFO and detail.eventName SERVICE_DEPLOYMENT_IN_PROGRESS when the deployment starts and SERVICE_DEPLOYMENT_COMPLETED when it reaches steady state, and with detail.eventType ERROR and detail.eventName SERVICE_DEPLOYMENT_FAILED naming the failed deployment's deploymentId when the deployment circuit breaker fails it; the resources array names the service ARN.
Emulator: the check is killed at 'Check timed out after 60.0s' with no event delivered and no deployment verdict reached. The rule and its SQS target are created before the service exists, so the absence is not a race: the deployment produces no ECS Deployment State Change event at all (consistent with the emulator declaring every deployment successful, so no FAILED event could exist either).
Why: deployment events are how clients drive release automation — gating promotion on SERVICE_DEPLOYMENT_COMPLETED and alarming/rolling back on SERVICE_DEPLOYMENT_FAILED. With no events on the bus, every such pipeline hangs on the emulator, and a failed rollout raises nothing.
Fix: the ECS service-deployment state machine in the ecs crate must publish 'ECS Deployment State Change' events (source aws.ecs, detail.eventType/eventName/deploymentId, resources naming the service ARN) to EventBridge at each deployment transition, including the circuit-breaker failure transition, so a matching rule's SQS target receives them.
Traces: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (827/941 passed; ecs__events__sqs 2/4).

Failing check ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed —
  Actual (emulator): 'Error: Check timed out after 60.0s'. The EventBridge rule (detail-type 'ECS Deployment State Change') and its SQS target are created BEFORE the service, and no message is ever received; the deployment never reaches an observable IN_PROGRESS/COMPLETED/FAILED verdict.
  Expected (AWS): for the healthy service created on a pullable image, an event with detail-type 'ECS Deployment State Change', detail.eventType 'INFO' and detail.eventName 'SERVICE_DEPLOYMENT_IN_PROGRESS', followed by one with eventName 'SERVICE_DEPLOYMENT_COMPLETED'; for the deployment updated onto an unpullable image tag with the circuit breaker armed, an event with detail.eventType 'ERROR' and detail.eventName 'SERVICE_DEPLOYMENT_FAILED' whose detail names the failed deploymentId, with resources naming arn:aws:ecs:<region>:<account>:service/<cluster>/<service>. The cluster, service, deployment ids and timestamps are per-run values; the detail type, event names and eventType levels are the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1 (check ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed).
2. Create an SQS queue and an EventBridge rule matching {source: ['aws.ecs'], detail-type: ['ECS Deployment State Change'], resources: [<service ARN>]} with the queue as target and a policy allowing events to send to it — before the service is created.
3. Register two revisions of a task definition, one on a pullable image and one on a tag that cannot be pulled, and CreateService on the good revision with deploymentConfiguration.deploymentCircuitBreaker {enable: true, rollback: false}.
4. Receive from the queue: AWS delivers SERVICE_DEPLOYMENT_IN_PROGRESS then SERVICE_DEPLOYMENT_COMPLETED (eventType INFO). UpdateService onto the unpullable revision and receive again: AWS delivers SERVICE_DEPLOYMENT_FAILED (eventType ERROR) naming the failed deploymentId. Against the emulator the queue stays empty and the check is killed at 60 s.
