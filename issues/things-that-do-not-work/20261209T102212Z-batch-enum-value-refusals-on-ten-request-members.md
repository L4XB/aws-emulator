Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.create-compute-environment-resource-type-outside-enum-rejected batch.create-job-queue-unknown-state-rejected batch.create-quota-share-state-outside-enum-rejected batch.create-quota-share-strategy-outside-enum-rejected batch.create-quota-share-unknown-preemption-state-rejected batch.create-service-environment-rejects-state-outside-enum batch.service-environment-type-outside-enum-rejected batch.job-definition-device-permission-outside-enum-rejected batch.job-definition-unsupported-resource-requirement-type-refused batch.register-multinode-job-definition-unknown-resource-type-rejected batch.service-job-unsupported-retry-action-refused
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.create-compute-environment-resource-type-outside-enum-rejected|run#10|AssertionError|assert message == f"Error executing request, Exception : Invalid compute resource type FARGATE_ARM., RequestId: {rid}", (
Issue-Key: batch.create-job-queue-unknown-state-rejected|run#11|AssertionError|assert message == expected, f"state PAUSED was refused with message {message!r}, expected {expected!r}"
Issue-Key: batch.create-quota-share-state-outside-enum-rejected|run#8|AssertionError|assert message == expected, f"state PAUSED refused with {message!r}"
Issue-Key: batch.create-quota-share-strategy-outside-enum-rejected|run#8|AssertionError|assert message == expected, f"strategy BORROW refused with {message!r}"
Issue-Key: batch.create-quota-share-unknown-preemption-state-rejected|run#18|AssertionError|assert message == expected, (
Issue-Key: batch.create-service-environment-rejects-state-outside-enum|run#8|AssertionError|assert (code, message) == ("ClientException", expected), (
Issue-Key: batch.service-environment-type-outside-enum-rejected|run#5|AssertionError|assert message == expected, f"type {env_type!r} answered message {message!r}, expected {expected!r}"
Issue-Key: batch.job-definition-device-permission-outside-enum-rejected|run#8|AssertionError|assert message == expected, f"permission EXECUTE answered message {message!r}, expected {expected!r}"
Issue-Key: batch.job-definition-unsupported-resource-requirement-type-refused|run#3|AssertionError|assert msg == expected, f"type {bad!r}: message {msg!r}, expected {expected!r}"
Issue-Key: batch.register-multinode-job-definition-unknown-resource-type-rejected|run#6|AssertionError|assert message == expected, f"type STORAGE was refused with message {message!r}, expected {expected!r}"
Issue-Key: batch.service-job-unsupported-retry-action-refused|run#18|AssertionError|assert msg == expected, f"message {msg!r}, expected {expected!r}"
Issue-Commit: 4a5b448d6ab78f6db6722f97bbcf46df36d124e7

# batch: enum-value refusals on ten request members answer a generic "<Member> must be one of [...]" sentence instead of AWS's own refusal wording (10 causes)

> _Note: this issue was identified against the code base at commit `4a5b448d6ab78f6db6722f97bbcf46df36d124e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJobQueue, CreateComputeEnvironment, CreateQuotaShare, CreateServiceEnvironment, RegisterJobDefinition, SubmitServiceJob

## Description
TEN distinct root causes in the AWS Batch emulator, all of the same family and all grounded in failing checks of the simparity-behavioral-aws-v1 replay that the report marks neither ALREADY FILED nor OWNED. In every one of them the emulator reaches the RIGHT verdict (HTTP 400, error code ClientException, nothing stored) but renders the refusal with a single generated sentence of the form "<Humanised member name> must be one of [<the model's enum values>]." wrapped in Batch's "Error executing request, Exception : ... , RequestId: <uuid>" envelope. AWS words each of these refusals differently, and in most of them AWS ECHOES THE REJECTED VALUE (and, for a device, the device it belongs to) — the emulator's sentence never does. Each cause is numbered and carries its own failing check ids; a fixer must close all ten before submitting.

Related open issues that do NOT cover these causes and do NOT carry these checks' replay keys: '20261102T113649Z-batch-job-api-refusal-contracts-diverge-two-wrong.md' (its cause 4 covers the same formatter for RegisterJobDefinition containerProperties.logConfiguration.logDriver, from the WIRE corpus, and hypothesises a Smithy constraint message there — the behavioural recordings below show Batch's own "Invalid ..." wording for these ten members); '20261029T234420Z-batch-refusal-contracts-diverge-not-found-arn-wording.md' and '20261125T132529Z-batch-describeschedulingpolicies-malformed-arn-refusal-still-carries-an.md' (not-found/malformed-ARN wording, different members).

In every cause below, the trailing ", RequestId: <uuid>" is a per-call value, not part of the requirement; the recorded names/values quoted are the ones that run's request supplied and are shown only to mark which part of the template is variable.

=== Cause 1 of 10: CreateComputeEnvironment's out-of-enum computeResources.type refusal does not name the rejected type ===
AWS: Smithy com.amazonaws.batch#CreateComputeEnvironment binds POST /v1/createcomputeenvironment (success 200) and declares exactly ClientException (httpError 400) and ServerException (500); computeResources.type targets the enum com.amazonaws.batch#CRType with values [EC2, SPOT, FARGATE, FARGATE_SPOT, ECS_MANAGED_INSTANCES]. The refusal text is recorded behavior only: HTTP 400 / ClientException with message "Error executing request, Exception : Invalid compute resource type <rejected value>., RequestId: <uuid>". Fixed text: "Error executing request, Exception : Invalid compute resource type " + "."; variable part: the type the request sent (FARGATE_ARM in the recording).
Emulator: HTTP 400 / ClientException with message "Error executing request, Exception : Type must be one of [EC2, SPOT, FARGATE, FARGATE_SPOT, ECS_MANAGED_INSTANCES]., RequestId: <uuid>" — a sentence AWS never sends, and it does not echo the value it rejected.
Why: Batch answers every client mistake with one error shape (ClientException), so the message is the only machine-readable detail. A client that matches AWS's "Invalid compute resource type <x>" to tell a bad compute-resource type from any other create failure gets no match, and an operator reading the log cannot see WHICH type was refused when a template renders the value.
Fix: the message produced by CreateComputeEnvironment's computeResources validation in the Batch crate (services/service-com-amazonaws-batch-awsbatchv20160810/src/ops/create_compute_environment.rs and the shared enum-refusal formatter it calls), not the status or the error class, which are already right.
Traces: batch.create-compute-environment-resource-type-outside-enum-rejected.

=== Cause 2 of 10: CreateJobQueue's out-of-enum state refusal uses the wrong sentence ===
AWS: Smithy CreateJobQueue, POST /v1/createjobqueue, errors ClientException (400) / ServerException (500); state targets enum com.amazonaws.batch#JQState with values [ENABLED, DISABLED]. Recorded behavior: HTTP 400 / ClientException, message "Error executing request, Exception : Invalid job queue state <rejected value>. Valid states are [ENABLED, DISABLED]., RequestId: <uuid>". Fixed text: "Invalid job queue state " + ". Valid states are [ENABLED, DISABLED]." inside the envelope; variable part: the state the request sent (PAUSED in the recording).
Emulator: "Error executing request, Exception : State must be one of [ENABLED, DISABLED]., RequestId: <uuid>".
Why: same as cause 1 — the refusal no longer identifies the member in AWS's words nor echoes the rejected value, so text-keyed error handling diverges between the emulator and AWS.
Fix: the message produced by CreateJobQueue's state validation (src/ops/create_job_queue.rs plus the shared enum-refusal formatter).
Traces: batch.create-job-queue-unknown-state-rejected.

=== Cause 3 of 10: CreateQuotaShare's out-of-enum state refusal uses the wrong sentence ===
AWS: Smithy CreateQuotaShare, POST /v1/createquotashare, errors ClientException (400) / ServerException (500); state targets enum QuotaShareState [ENABLED, DISABLED]. Recorded behavior: HTTP 400 / ClientException, message "Error executing request, Exception : Invalid state <rejected value>. Valid states are [ENABLED, DISABLED]., RequestId: <uuid>" — note the noun here is bare "state", unlike CreateJobQueue's "job queue state" in cause 2, so one shared sentence cannot serve both. Variable part: the state the request sent (PAUSED).
Emulator: "Error executing request, Exception : State must be one of [ENABLED, DISABLED]., RequestId: <uuid>".
Why: as above; and because the two operations word the same member differently, a single generic formatter cannot be right for either.
Fix: the message produced by CreateQuotaShare's state validation (src/ops/create_quota_share.rs).
Traces: batch.create-quota-share-state-outside-enum-rejected.

=== Cause 4 of 10: CreateQuotaShare's out-of-enum resourceSharingConfiguration.strategy refusal uses the wrong sentence ===
AWS: Smithy QuotaShareResourceSharingConfiguration.strategy is @required and targets enum QuotaShareResourceSharingStrategy with values [RESERVE, LEND, LEND_AND_BORROW]. Recorded behavior: HTTP 400 / ClientException, message "Error executing request, Exception : Invalid strategy <rejected value>. Valid strategies are [RESERVE, LEND, LEND_AND_BORROW]., RequestId: <uuid>"; variable part: the strategy the request sent (BORROW).
Emulator: "Error executing request, Exception : Strategy must be one of [RESERVE, LEND, LEND_AND_BORROW]., RequestId: <uuid>".
Why: as above — the value that was refused is dropped, and BORROW vs LEND_AND_BORROW is exactly the confusion this message exists to resolve.
Fix: the message produced by CreateQuotaShare's resourceSharingConfiguration validation (src/ops/create_quota_share.rs).
Traces: batch.create-quota-share-strategy-outside-enum-rejected.

=== Cause 5 of 10: CreateQuotaShare's out-of-enum preemptionConfiguration.inSharePreemption refusal uses the wrong sentence ===
AWS: Smithy QuotaSharePreemptionConfiguration.inSharePreemption is @required and targets enum QuotaShareInSharePreemptionState [ENABLED, DISABLED]. Recorded behavior: HTTP 400 / ClientException, message "Error executing request, Exception : Invalid inSharePreemption state <rejected value>. Valid inSharePreemption states are [ENABLED, DISABLED]., RequestId: <uuid>" — AWS names the member in camelCase, verbatim from the model; variable part: the value the request sent (ALWAYS).
Emulator: "Error executing request, Exception : In share preemption must be one of [ENABLED, DISABLED]., RequestId: <uuid>" — the member name has been de-camel-cased into prose ("In share preemption"), which is the generic formatter's own transformation and appears nowhere in AWS.
Why: as above; the de-camel-cased noun also makes the message impossible to map back to a request member programmatically.
Fix: the message produced by CreateQuotaShare's preemptionConfiguration validation (src/ops/create_quota_share.rs).
Traces: batch.create-quota-share-unknown-preemption-state-rejected.

=== Cause 6 of 10: CreateServiceEnvironment's out-of-enum state refusal uses the wrong sentence ===
AWS: Smithy CreateServiceEnvironment, POST /v1/createserviceenvironment, errors ClientException (400) / ServerException (500); state targets enum ServiceEnvironmentState [ENABLED, DISABLED]. Recorded behavior: HTTP 400 / ClientException, message "Error executing request, Exception : Invalid state <rejected value>. Valid states are [ENABLED, DISABLED]., RequestId: <uuid>"; variable part: the state the request sent (PAUSED).
Emulator: "Error executing request, Exception : State must be one of [ENABLED, DISABLED]., RequestId: <uuid>".
Why: as above.
Fix: the message produced by CreateServiceEnvironment's state validation (src/ops/create_service_environment.rs).
Traces: batch.create-service-environment-rejects-state-outside-enum.

=== Cause 7 of 10: CreateServiceEnvironment's out-of-enum serviceEnvironmentType refusal uses the wrong sentence and an unquoted value list ===
AWS: Smithy CreateServiceEnvironment.serviceEnvironmentType is @required and targets enum ServiceEnvironmentType whose only value is SAGEMAKER_TRAINING. Recorded behavior: HTTP 400 / ClientException, message 'Error executing request, Exception : Invalid service environment type <rejected value>. Valid service environment types are ["SAGEMAKER_TRAINING"]., RequestId: <uuid>' — the accepted values are rendered as DOUBLE-QUOTED strings inside the brackets, which is part of the fixed text; variable part: the type the request sent (SAGEMAKER_INFERENCE).
Emulator: "Error executing request, Exception : Service environment type must be one of [SAGEMAKER_TRAINING]., RequestId: <uuid>" — different sentence, no echoed value, and the value list is unquoted.
Why: as above, plus the quoting difference breaks any exact match even for a client that only parses the valid-value list out of the message.
Fix: the message produced by CreateServiceEnvironment's serviceEnvironmentType validation (src/ops/create_service_environment.rs).
Traces: batch.service-environment-type-outside-enum-rejected.

=== Cause 8 of 10: RegisterJobDefinition's out-of-enum device permission refusal names neither the permission nor the device ===
AWS: Smithy Device.permissions targets DeviceCgroupPermissions over enum DeviceCgroupPermission with values [READ, WRITE, MKNOD]; Device.hostPath is @required; RegisterJobDefinition binds POST /v1/registerjobdefinition and declares ClientException (400) / ServerException (500). Recorded behavior for containerProperties.linuxParameters.devices[].permissions carrying a value outside that enum: HTTP 400 / ClientException, message "Error executing request, Exception : Invalid permission: <rejected value> for device <that device's hostPath>, RequestId: <uuid>". Fixed text: "Invalid permission: " + " for device " — note there is NO terminating period before the ", RequestId: " trailer. Variable parts: the rejected permission (EXECUTE) and the hostPath from the same devices[] entry (/dev/fuse).
Emulator: "Error executing request, Exception : Permissions must be one of [READ, WRITE, MKNOD]., RequestId: <uuid>" — wrong sentence, adds a period, and identifies neither the bad permission nor which device carried it.
Why: a job definition can expose many devices each with several permissions. AWS's message points at the exact offender; the emulator's says only that something, somewhere in the request, was not a device permission, so a caller cannot repair the definition from the error.
Fix: the message produced by RegisterJobDefinition's linuxParameters.devices validation (src/ops/register_job_definition.rs) — it must carry the rejected value and the owning device's hostPath.
Traces: batch.job-definition-device-permission-outside-enum-rejected.

=== Cause 9 of 10: RegisterJobDefinition's unsupported resourceRequirements[].type refusal uses the wrong sentence, in both the container and the multinode shape ===
AWS: Smithy ResourceRequirement.type is @required and targets enum ResourceType with values [GPU, VCPU, MEMORY]. Recorded behavior for a resourceRequirements entry whose type is outside that set: HTTP 400 / ClientException, message "Error executing request, Exception : <rejected value> is not a supported type for resourceRequirement., RequestId: <uuid>" — the rejected value LEADS the sentence; fixed text: " is not a supported type for resourceRequirement.". The same sentence is recorded for containerProperties.resourceRequirements (value DISK) and for nodeProperties.nodeRangeProperties[].container.resourceRequirements (value STORAGE), so one renderer serves both shapes.
Emulator: "Error executing request, Exception : Type must be one of [GPU, VCPU, MEMORY]., RequestId: <uuid>" in both cases.
Why: as above — and because the emulator's sentence is identical for the container and the node-range shape, nothing in the refusal tells the caller which part of a multinode definition was rejected.
Fix: the message produced by RegisterJobDefinition's resourceRequirements validation (src/ops/register_job_definition.rs), on the path shared by containerProperties and nodeRangeProperties[].container.
Traces: batch.job-definition-unsupported-resource-requirement-type-refused, batch.register-multinode-job-definition-unknown-resource-type-rejected.

=== Cause 10 of 10: SubmitServiceJob's out-of-enum retryStrategy.evaluateOnExit[].action refusal uses the wrong sentence and the wrong value casing ===
AWS: Smithy SubmitServiceJob binds POST /v1/submitservicejob (required jobName, jobQueue, serviceRequestPayload, serviceJobType) and declares ClientException (400) / ServerException (500); ServiceJobEvaluateOnExit.action targets enum ServiceJobRetryAction with values [RETRY, EXIT]. Recorded behavior for an action outside that set: HTTP 400 / ClientException, message "Error executing request, Exception : EvaluateOnExit action must be from [exit, retry]., RequestId: <uuid>" — AWS names the structure ("EvaluateOnExit action"), uses "must be from", and lists the values in LOWER CASE and alphabetical order (exit, retry); all of that is fixed text. (Consistently, an accepted action reads back lower-cased: the check's positive control submits EXIT and DescribeServiceJob reports action "exit".)
Emulator: "Error executing request, Exception : Action must be one of [RETRY, EXIT]., RequestId: <uuid>" — different noun, different verb phrase, and the values upper-cased in model order.
Why: as above; a client matching AWS's wording to distinguish a bad retry action from any other submit refusal gets no match, and the emulator's value list does not match the casing a caller sees when it reads the stored strategy back.
Fix: the message produced by SubmitServiceJob's retryStrategy validation (src/ops/submit_service_job.rs).
Traces: batch.service-job-unsupported-retry-action-refused.

## Evidence
All ten causes come from the simparity-behavioral-aws-v1 replay against the emulator built from this checkout (287/317 passed; batch 252/272, 20 failed). None of the eleven checks below is marked ALREADY FILED or OWNED in the report. The status (400) and error code (ClientException) matched in every one of them; only the message text diverged, so each line below is the replay's own expected-vs-actual for the message.

Cause 1 — [mismatch] batch.create-compute-environment-resource-type-outside-enum-rejected:
  AssertionError: type FARGATE_ARM refused with 'Error executing request, Exception : Type must be one of [EC2, SPOT, FARGATE, FARGATE_SPOT, ECS_MANAGED_INSTANCES]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid compute resource type FARGATE_ARM., RequestId: <uuid>'

Cause 2 — [mismatch] batch.create-job-queue-unknown-state-rejected:
  got      'Error executing request, Exception : State must be one of [ENABLED, DISABLED]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid job queue state PAUSED. Valid states are [ENABLED, DISABLED]., RequestId: <uuid>'

Cause 3 — [mismatch] batch.create-quota-share-state-outside-enum-rejected:
  got      'Error executing request, Exception : State must be one of [ENABLED, DISABLED]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid state PAUSED. Valid states are [ENABLED, DISABLED]., RequestId: <uuid>'

Cause 4 — [mismatch] batch.create-quota-share-strategy-outside-enum-rejected:
  got      'Error executing request, Exception : Strategy must be one of [RESERVE, LEND, LEND_AND_BORROW]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid strategy BORROW. Valid strategies are [RESERVE, LEND, LEND_AND_BORROW]., RequestId: <uuid>'

Cause 5 — [mismatch] batch.create-quota-share-unknown-preemption-state-rejected:
  got      'Error executing request, Exception : In share preemption must be one of [ENABLED, DISABLED]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid inSharePreemption state ALWAYS. Valid inSharePreemption states are [ENABLED, DISABLED]., RequestId: <uuid>'

Cause 6 — [mismatch] batch.create-service-environment-rejects-state-outside-enum (code ClientException on both sides):
  got      'Error executing request, Exception : State must be one of [ENABLED, DISABLED]., RequestId: <id>'
  expected 'Error executing request, Exception : Invalid state PAUSED. Valid states are [ENABLED, DISABLED]., RequestId: <id>'

Cause 7 — [mismatch] batch.service-environment-type-outside-enum-rejected:
  got      'Error executing request, Exception : Service environment type must be one of [SAGEMAKER_TRAINING]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid service environment type SAGEMAKER_INFERENCE. Valid service environment types are ["SAGEMAKER_TRAINING"]., RequestId: <uuid>'

Cause 8 — [mismatch] batch.job-definition-device-permission-outside-enum-rejected (request: containerProperties.linuxParameters.devices=[{hostPath:/dev/fuse, containerPath:/dev/fuse, permissions:[READ, EXECUTE]}]):
  got      'Error executing request, Exception : Permissions must be one of [READ, WRITE, MKNOD]., RequestId: <uuid>'
  expected 'Error executing request, Exception : Invalid permission: EXECUTE for device /dev/fuse, RequestId: <uuid>'

Cause 9 — [mismatch] batch.job-definition-unsupported-resource-requirement-type-refused (containerProperties.resourceRequirements[0].type='DISK'):
  got      'Error executing request, Exception : Type must be one of [GPU, VCPU, MEMORY]., RequestId: <uuid>'
  expected 'Error executing request, Exception : DISK is not a supported type for resourceRequirement., RequestId: <uuid>'
[mismatch] batch.register-multinode-job-definition-unknown-resource-type-rejected (nodeProperties.nodeRangeProperties[0].container.resourceRequirements[].type='STORAGE'):
  got      'Error executing request, Exception : Type must be one of [GPU, VCPU, MEMORY]., RequestId: <uuid>'
  expected 'Error executing request, Exception : STORAGE is not a supported type for resourceRequirement., RequestId: <uuid>'

Cause 10 — [mismatch] batch.service-job-unsupported-retry-action-refused (retryStrategy={attempts:2, evaluateOnExit:[{action:'IGNORE', onStatusReason:'AlgorithmError*'}]}):
  got      'Error executing request, Exception : Action must be one of [RETRY, EXIT]., RequestId: <uuid>'
  expected 'Error executing request, Exception : EvaluateOnExit action must be from [exit, retry]., RequestId: <uuid>'

Model facts used — smithy_query(model_path='services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json'): query='operation', operation='CreateComputeEnvironment,CreateJobQueue,CreateQuotaShare,CreateServiceEnvironment,RegisterJobDefinition,SubmitServiceJob' — every one binds POST /v1/<op> with success 200 and declares exactly ClientException (httpError 400) and ServerException (500). query='shape' — CRType=[EC2, SPOT, FARGATE, FARGATE_SPOT, ECS_MANAGED_INSTANCES]; JQState=[ENABLED, DISABLED]; QuotaShareState=[ENABLED, DISABLED]; QuotaShareResourceSharingStrategy=[RESERVE, LEND, LEND_AND_BORROW]; QuotaShareInSharePreemptionState=[ENABLED, DISABLED]; ServiceEnvironmentState=[ENABLED, DISABLED]; ServiceEnvironmentType=[SAGEMAKER_TRAINING]; DeviceCgroupPermission=[READ, WRITE, MKNOD]; ResourceType=[GPU, VCPU, MEMORY]; ServiceJobRetryAction=[RETRY, EXIT]; Device.hostPath @required; ResourceRequirement.type @required. The model states no message text for any of these refusals, so every sentence above is recorded behavior only: the emulator's accepted value SETS are correct and only the wording diverges.

## Steps to Reproduce
Boot the emulator from this checkout, then (each step: the refusal's status 400 and code ClientException are already correct — compare only the message):

1. Cause 1: aws batch create-compute-environment --compute-environment-name ce --type MANAGED --state ENABLED --compute-resources 'type=FARGATE_ARM,maxvCpus=1,subnets=[<subnet>],securityGroupIds=[<sg>]' -> message 'Error executing request, Exception : Type must be one of [EC2, SPOT, FARGATE, FARGATE_SPOT, ECS_MANAGED_INSTANCES]., RequestId: <uuid>'; AWS answers 'Error executing request, Exception : Invalid compute resource type FARGATE_ARM., RequestId: <uuid>'.
2. Cause 2: aws batch create-job-queue --job-queue-name jq --state PAUSED --priority 1 --compute-environment-order order=1,computeEnvironment=<ce> -> 'State must be one of [ENABLED, DISABLED].'; AWS: 'Invalid job queue state PAUSED. Valid states are [ENABLED, DISABLED].'
3. Cause 3: aws batch create-quota-share --quota-share-name qs --job-queue <jq arn> --capacity-limits maxCapacity=1,capacityUnit=ml.m5.large --resource-sharing-configuration strategy=RESERVE --preemption-configuration inSharePreemption=ENABLED --state PAUSED -> 'State must be one of [ENABLED, DISABLED].'; AWS: 'Invalid state PAUSED. Valid states are [ENABLED, DISABLED].'
4. Cause 4: the same create-quota-share with --resource-sharing-configuration strategy=BORROW -> 'Strategy must be one of [RESERVE, LEND, LEND_AND_BORROW].'; AWS: 'Invalid strategy BORROW. Valid strategies are [RESERVE, LEND, LEND_AND_BORROW].'
5. Cause 5: the same create-quota-share with --preemption-configuration inSharePreemption=ALWAYS -> 'In share preemption must be one of [ENABLED, DISABLED].'; AWS: 'Invalid inSharePreemption state ALWAYS. Valid inSharePreemption states are [ENABLED, DISABLED].'
6. Cause 6: aws batch create-service-environment --service-environment-name se --service-environment-type SAGEMAKER_TRAINING --state PAUSED --capacity-limits maxCapacity=1,capacityUnit=NUM_INSTANCES -> 'State must be one of [ENABLED, DISABLED].'; AWS: 'Invalid state PAUSED. Valid states are [ENABLED, DISABLED].'
7. Cause 7: the same create-service-environment with --service-environment-type SAGEMAKER_INFERENCE --state ENABLED -> 'Service environment type must be one of [SAGEMAKER_TRAINING].'; AWS: 'Invalid service environment type SAGEMAKER_INFERENCE. Valid service environment types are ["SAGEMAKER_TRAINING"].'
8. Cause 8: aws batch register-job-definition --job-definition-name jd --type container --container-properties '{"image":"public.ecr.aws/amazonlinux/amazonlinux:2023","command":["true"],"resourceRequirements":[{"type":"VCPU","value":"1"},{"type":"MEMORY","value":"512"}],"linuxParameters":{"devices":[{"hostPath":"/dev/fuse","containerPath":"/dev/fuse","permissions":["READ","EXECUTE"]}]}}' -> 'Permissions must be one of [READ, WRITE, MKNOD].'; AWS: 'Invalid permission: EXECUTE for device /dev/fuse' (no terminating period).
9. Cause 9: the same register-job-definition with resourceRequirements[0] = {"type":"DISK","value":"1"} -> 'Type must be one of [GPU, VCPU, MEMORY].'; AWS: 'DISK is not a supported type for resourceRequirement.'. Repeat with --type multinode and the bad type inside nodeProperties.nodeRangeProperties[0].container.resourceRequirements (value STORAGE) -> same emulator sentence; AWS: 'STORAGE is not a supported type for resourceRequirement.'
10. Cause 10: create a SAGEMAKER_TRAINING service environment and a service job queue on it, then aws batch submit-service-job --job-name j --job-queue <jq> --service-job-type SAGEMAKER_TRAINING --service-request-payload '{"TrainingJobName":"j"}' --retry-strategy '{"attempts":2,"evaluateOnExit":[{"action":"IGNORE","onStatusReason":"AlgorithmError*"}]}' -> 'Action must be one of [RETRY, EXIT].'; AWS: 'EvaluateOnExit action must be from [exit, retry].'

Then re-replay the checks in trace_ids.
