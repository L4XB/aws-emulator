Issue-Source: trace-sweep-divergence
Issue-Trace: batch-consumable-resource-update-repeated-client-token-applies-once
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-consumable-resource-update-repeated-client-token-applies-once batch-job-definition-device-permission-lowercase-kept batch-job-queue-time-limit-action-enum-refused batch-service-job-queue-input-validation batch-list-service-jobs-status-enum
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|UpdateConsumableResource|4xx->4xx|$.message
Issue-Key: batch|RegisterJobDefinition|2xx->4xx|$.jobDefinitionArn
Issue-Key: batch|RegisterJobDefinition|2xx->4xx|$.jobDefinitionName
Issue-Key: batch|RegisterJobDefinition|2xx->4xx|$.revision
Issue-Key: batch|RegisterJobDefinition|2xx->4xx|status
Issue-Key: batch|CreateJobQueue|4xx->4xx|$.message
Issue-Key: batch|CreateJobQueue|4xx->2xx|$.__type
Issue-Key: batch|CreateJobQueue|4xx->2xx|$.message
Issue-Key: batch|CreateJobQueue|4xx->2xx|status
Issue-Key: batch|DescribeJobQueues|2xx->2xx|$.jobQueues[*]
Issue-Key: batch|DeleteServiceEnvironment|2xx->4xx|status
Issue-Key: batch|DescribeServiceEnvironments|2xx->2xx|$
Issue-Key: batch|DescribeServiceEnvironments|2xx->2xx|$.serviceEnvironments
Issue-Key: batch|ListServiceJobs|4xx->4xx|$.message
Issue-Key: batch|ListServiceJobs|2xx->4xx|$.jobSummaryList
Issue-Key: batch|ListServiceJobs|2xx->4xx|status
Issue-Key: batch|SubmitServiceJob|2xx->4xx|$.jobArn
Issue-Key: batch|SubmitServiceJob|2xx->4xx|$.jobId
Issue-Key: batch|SubmitServiceJob|2xx->4xx|$.jobName
Issue-Key: batch|SubmitServiceJob|2xx->4xx|status
Issue-Commit: f1d60474c2072b61103f7fea6522ffa00e2e9ff0

# batch: service-job and job-queue refusal verdicts and messages diverge (10 causes)

> _Note: this issue was identified against the code base at commit `f1d60474c2072b61103f7fea6522ffa00e2e9ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJobQueue

## Description
Ten net-new wire divergences on the AWS Batch control plane and service-job plane: refusals AWS makes are not made, requests AWS accepts are refused, and three refusal messages are emulator-authored prose instead of Batch's own wording. Every cause is a separate defect and must be closed separately. Open issues 20261102T113649Z-batch-job-api-refusal-contracts-diverge-two-wrong.md, 20261029T234420Z-batch-refusal-contracts-diverge-not-found-arn-wording.md and 20261209T102212Z-batch-enum-value-refusals-on-ten-request-members.md describe similar wording faults on OTHER operations and own their own replay keys; none of them covers the causes below.

Cause 1 of 10: UpdateConsumableResource client-token reuse refusal is emulator-authored.
AWS: Smithy: UpdateConsumableResource.clientToken is @idempotencyToken, ClientRequestToken @length 1..64; modeled error ClientException (httpError 400). Recorded behavior: replaying UpdateConsumableResource with a client token already used for DIFFERENT parameters is refused HTTP 400 ClientException with the message "Consumable resource update requests cannot have the same client token with different parameters." That whole sentence is fixed text — it interpolates nothing from the request.
Emulator: answers 400 but with its own sentence "clientToken <token> was already used for a different UpdateConsumableResource request", which is not AWS wording and embeds the request's token value in a message AWS keeps value-free.
Why: a client that branches on, logs or matches the refusal text (the only discriminator, since the error code is the generic ClientException) never recognises the idempotency-conflict case and treats it as an unknown client error.
Fix: the UpdateConsumableResource handler's client-token conflict branch — emit AWS's fixed sentence.
Traces: batch-consumable-resource-update-repeated-client-token-applies-once#task#5.

Cause 2 of 10: RegisterJobDefinition refuses lower-case device cgroup permissions that AWS accepts.
AWS: Smithy: RegisterJobDefinition -> ContainerProperties.linuxParameters.devices -> Device.permissions targets DeviceCgroupPermissions of enum DeviceCgroupPermission [READ, WRITE, MKNOD]; the member doc words them as "read, write, and mknod". Recorded behavior: a job definition whose device permissions are given in lower case registers successfully — HTTP 200 with jobDefinitionName, jobDefinitionArn (…:job-definition/<name>:<revision>) and revision 1.
Emulator: answers HTTP 400 and returns none of jobDefinitionName, jobDefinitionArn or revision, so the job definition is never created.
Why: a client or template that spells device permissions as AWS documents them in lower case cannot register any job definition at all; the whole downstream scenario (submit, run) is unreachable.
Fix: RegisterJobDefinition input validation for Device.permissions — accept the value case-insensitively as AWS does and keep it as submitted.
Traces: batch-job-definition-device-permission-lowercase-kept#task#1.

Cause 3 of 10: the jobStateTimeLimitActions action refusal is emulator-authored prose carrying a request id.
AWS: Smithy: CreateJobQueue.jobStateTimeLimitActions -> JobStateTimeLimitAction.action targets JobStateTimeLimitActionsAction [CANCEL, TERMINATE]; its doc states that for a queue bound to a SAGEMAKER_TRAINING service environment the only supported value is TERMINATE. Modeled error ClientException (400). Recorded behavior: the refusal is HTTP 400 ClientException with message "Invalid job action. Valid job actions: [TERMINATE]" — fixed text "Invalid job action. Valid job actions: " plus the bracketed list of actions valid for that queue type, taken from the request's queue type, not from the enum as a whole.
Emulator: answers 400 with "Error executing request, Exception : Action must be one of [CANCEL, TERMINATE]., RequestId: <uuid>" — generic emulator prose, the wrong valid-value list (it names the whole enum rather than the actions valid for a SAGEMAKER_TRAINING queue) and a trailing RequestId that AWS does not put in the message body.
Why: the message is the only discriminator for this refusal class, so a client cannot tell which member was rejected or which value it should have sent, and it is told CANCEL is acceptable when it is not.
Fix: CreateJobQueue validation for jobStateTimeLimitActions — emit AWS's sentence with the queue-type-specific valid list and drop the "Error executing request, Exception :" / "RequestId:" decoration.
Traces: batch-job-queue-time-limit-action-enum-refused#task#3; also batch-service-job-queue-input-validation#task#3 and #task#4.

Cause 4 of 10: CreateJobQueue accepts a jobStateTimeLimitActions action AWS refuses for a SAGEMAKER_TRAINING queue.
AWS: Smithy: JobStateTimeLimitAction.action doc — for job queues connected to a SAGEMAKER_TRAINING service environment the only supported value is TERMINATE (CANCEL is valid only for ECS/FARGATE/EKS compute environments). Recorded behavior: creating a SAGEMAKER_TRAINING job queue whose jobStateTimeLimitActions name action CANCEL is refused HTTP 400, x-amzn-errortype ClientException, message "Invalid job action. Valid job actions: [TERMINATE]" (fixed text plus the valid-action list for that queue type).
Emulator: answers HTTP 200 and creates the queue — no message and no __type are produced at all.
Why: an invalid queue configuration is accepted, so the emulator cannot be used to verify that a template or client honours the SAGEMAKER_TRAINING-only TERMINATE restriction; the resource then exists in a state AWS would never have.
Fix: CreateJobQueue validation — cross-check each jobStateTimeLimitActions action against the queue's serviceEnvironmentOrder/jobQueueType before creating state.
Traces: batch-job-queue-time-limit-action-enum-refused#task#4.

Cause 5 of 10: DescribeJobQueues reports the job queue that should never have been created.
AWS: Smithy: DescribeJobQueues returns jobQueues of JobQueueDetail. Recorded behavior: after the CANCEL-action CreateJobQueue is refused (cause 4), DescribeJobQueues for that queue name returns an EMPTY jobQueues list — the resource does not exist.
Emulator: returns one JobQueueDetail for it (state ENABLED, status VALID, jobQueueType SAGEMAKER_TRAINING, jobStateTimeLimitActions with action CANCEL), i.e. an extra element at $.jobQueues[0].
Why: a client that confirms a refusal by reading the resource back sees a live queue, so a failed create reads as a successful one and subsequent cleanup/assertions operate on a resource AWS does not have.
Fix: follows the CreateJobQueue validation above — the rejected create must leave no job-queue state behind.
Traces: batch-job-queue-time-limit-action-enum-refused#task#7.

Cause 6 of 10: DeleteServiceEnvironment refuses a deletable service environment.
AWS: Smithy: DeleteServiceEnvironment takes serviceEnvironment (required) and returns an empty body with HTTP 200; modeled errors ClientException (400) / ServerException (500). Recorded behavior: deleting a service environment that is in state DISABLED and no longer referenced by a job queue answers HTTP 200.
Emulator: answers HTTP 400, so the delete never happens. Hypothesis: the handler's precondition for deletion (state DISABLED and/or no referencing job queue) is evaluated differently from AWS's.
Why: a service environment cannot be torn down, so every scenario that creates one leaks it and any re-run that re-creates the same name hits a spurious conflict.
Fix: the DeleteServiceEnvironment handler's precondition check and state removal.
Traces: batch-job-queue-time-limit-action-enum-refused#teardown#12.

Cause 7 of 10: DescribeServiceEnvironments keeps listing the deleted service environment.
AWS: Smithy: DescribeServiceEnvironments returns serviceEnvironments of ServiceEnvironmentDetail. Recorded behavior: after a successful DeleteServiceEnvironment the environment stops being returned, so a poll on DescribeServiceEnvironments converges to zero items.
Emulator: keeps returning one item (state DISABLED, status VALID) for the whole poll — the replay gave up after 19 attempts / 180s with 1 item instead of 0.
Why: deletion is not observable, so a client (or a CloudFormation-style teardown) waiting for the resource to disappear waits forever.
Fix: service-environment state removal on delete, so the Describe path no longer serves it (paired with cause 6).
Traces: batch-job-queue-time-limit-action-enum-refused#teardown#13.

Cause 8 of 10: the ListServiceJobs invalid-jobStatus refusal is emulator-authored prose carrying a request id.
AWS: Smithy: ListServiceJobs.jobStatus targets ServiceJobStatus [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]; modeled error ClientException (400). Recorded behavior: a jobStatus outside that enum is refused HTTP 400 with the message "Invalid job status <value>. Valid statuses are [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]." — fixed text "Invalid job status ", the rejected value echoed from the request, then ". Valid statuses are [" + the modeled enum + "]."
Emulator: answers "Error executing request, Exception : Job status must be one of [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]., RequestId: <uuid>" — it never echoes the rejected value, uses its own sentence shape and appends a RequestId AWS keeps out of the message.
Why: the client cannot see WHICH value was rejected, and text matching on Batch's documented wording fails.
Fix: ListServiceJobs input validation — emit AWS's sentence with the echoed value and no envelope decoration.
Traces: batch-list-service-jobs-status-enum#task#1.

Cause 9 of 10: ListServiceJobs refuses a request AWS answers with an empty list.
AWS: Smithy: ListServiceJobs returns jobSummaryList (required) and http code 200. Recorded behavior: the follow-up listing in this fixture is answered HTTP 200 with jobSummaryList: [] — an accepted query that simply matches no service job.
Emulator: answers HTTP 400 and returns no jobSummaryList at all. Hypothesis: the same over-strict jobStatus/filter validation as cause 8 rejects a value AWS accepts.
Why: a legitimate listing fails instead of returning the empty page, so a client paging service jobs sees a client error where AWS reports "nothing matched".
Fix: ListServiceJobs input validation / handler — accept the modeled input and return the empty required list.
Traces: batch-list-service-jobs-status-enum#task#2.

Cause 10 of 10: SubmitServiceJob refuses a submission AWS accepts.
AWS: Smithy: SubmitServiceJob requires jobName, jobQueue, serviceRequestPayload and serviceJobType, and returns jobArn, jobName and jobId with HTTP 200. Recorded behavior: the submission in this fixture is accepted — HTTP 200 carrying jobId, jobArn and the submitted jobName echoed back.
Emulator: answers HTTP 400 with none of jobArn/jobId/jobName, so no service job is created. Hypothesis: an input or client-token precondition in the handler is stricter than AWS's (this fixture submits after an earlier client-token conflict in the same queue).
Why: service jobs cannot be submitted at all in this configuration, so every downstream describe/terminate assertion is unreachable.
Fix: the SubmitServiceJob handler's validation/idempotency precondition and job-state creation.
Traces: batch-service-job-queue-input-validation#task#12; also #task#13.

## Evidence
Replay of trace set simparity-wire-aws-v1 (33 fixtures, 317 steps, 280 passed, score 88.3%). Per cause, expected (recorded AWS) vs actual (emulator):
1) UpdateConsumableResource, batch-consumable-resource-update-repeated-client-token-applies-once#task#5: 400/400, $.message expected 'Consumable resource update requests cannot have the same client token with different parameters.' got 'clientToken tok-cfbb67a3f97c417a5c697d31b298cf41 was already used for a different UpdateConsumableResource request'.
2) RegisterJobDefinition, batch-job-definition-device-permission-lowercase-kept#task#1: status expected 200, got 400; $.jobDefinitionName, $.jobDefinitionArn, $.revision all missing.
3) CreateJobQueue, batch-job-queue-time-limit-action-enum-refused#task#3 (cluster also covers batch-service-job-queue-input-validation#task#3, #task#4): 400/400, $.message expected 'Invalid job action. Valid job actions: [TERMINATE]' got 'Error executing request, Exception : Action must be one of [CANCEL, TERMINATE]., RequestId: d0fb2455-32e5-4936-be12-367f7a69da45'.
4) CreateJobQueue, batch-job-queue-time-limit-action-enum-refused#task#4: status expected 400, got 200; $.message expected 'Invalid job action. Valid job actions: [TERMINATE]' got None; $.__type expected 'ClientException' got None.
5) DescribeJobQueues, batch-job-queue-time-limit-action-enum-refused#task#7: 200/200, $.jobQueues[0] extra (expected None, got the SAGEMAKER_TRAINING queue with jobStateTimeLimitActions action CANCEL).
6) DeleteServiceEnvironment, batch-job-queue-time-limit-action-enum-refused#teardown#12: status expected 200, got 400.
7) DescribeServiceEnvironments, batch-job-queue-time-limit-action-enum-refused#teardown#13: 200/200, $.serviceEnvironments polled 1 item, not 0, after 19 attempts (poll capped at 180s).
8) ListServiceJobs, batch-list-service-jobs-status-enum#task#1: 400/400, $.message expected 'Invalid job status QUEUED. Valid statuses are [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED].' got 'Error executing request, Exception : Job status must be one of [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]., RequestId: 9bb30a82-356f-43a6-8cc0-c707e7b6bab7'.
9) ListServiceJobs, batch-list-service-jobs-status-enum#task#2: status expected 200, got 400; $.jobSummaryList expected [] got None.
10) SubmitServiceJob, batch-service-job-queue-input-validation#task#12 (and #task#13): status expected 200, got 400; $.jobArn, $.jobId missing, $.jobName expected 'sim2real-probe-batch-job-0283a2cf' got None.
Model evidence: Smithy com-amazonaws-batch-awsbatchv20160810 — JobStateTimeLimitActionsAction enum [CANCEL, TERMINATE] with the SAGEMAKER_TRAINING-only-TERMINATE rule documented on JobStateTimeLimitAction.action; ServiceJobStatus enum [SUBMITTED, PENDING, RUNNABLE, SCHEDULED, STARTING, RUNNING, SUCCEEDED, FAILED]; DeviceCgroupPermission enum [READ, WRITE, MKNOD] documented as read/write/mknod; DeleteServiceEnvironment http code 200 with empty output; ClientException httpError 400 on every one of these operations.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: fixture batch-consumable-resource-update-repeated-client-token-applies-once, step task#5 — UpdateConsumableResource replaying a client token with different parameters; compare $.message.
3. Cause 2: fixture batch-job-definition-device-permission-lowercase-kept, step task#1 — RegisterJobDefinition with lower-case device permissions; expect 200 + jobDefinitionArn/revision.
4. Causes 3-7: fixture batch-job-queue-time-limit-action-enum-refused — task#3 (refusal message), task#4 (CANCEL action must be refused 400 ClientException), task#7 (DescribeJobQueues must be empty), teardown#12 (DeleteServiceEnvironment must answer 200), teardown#13 (DescribeServiceEnvironments must converge to zero items).
5. Causes 8-9: fixture batch-list-service-jobs-status-enum, steps task#1 and task#2.
6. Cause 10: fixture batch-service-job-queue-input-validation, steps task#12 and task#13 — SubmitServiceJob must answer 200 with jobId/jobArn/jobName.
7. Also re-check batch-service-job-queue-input-validation#task#3 and #task#4, which share the cause-3 cluster.
