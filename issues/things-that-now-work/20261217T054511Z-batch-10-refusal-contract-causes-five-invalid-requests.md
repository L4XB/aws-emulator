Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.cancel-jobs-blank-entry-refuses-whole-call-by-index batch.ecs-managed-instances-compute-environment-min-vcpus-rejected batch.eks-compute-environment-unsupported-kubernetes-version-rejected batch.managed-instances-job-definition-without-essential-container-rejected batch.second-quota-management-queue-on-connected-environment-rejected batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected batch.managed-instances-job-definition-with-container-properties-rejected batch.register-container-properties-job-definition-for-managed-instances-rejected batch.managed-instances-job-definition-keeps-task-execution-role batch.submit-array-job-size-one-or-over-ten-thousand-rejected batch.create-compute-environment-allocation-strategy-outside-enum-rejected batch.eks-job-definition-seccomp-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.cancel-jobs-blank-entry-refuses-whole-call-by-index|_refusal#24|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Key: batch.ecs-managed-instances-compute-environment-min-vcpus-rejected|_refusal#11|AssertionError|raise AssertionError("a compute environment setting minvCpus 0 on ECS_MANAGED_INSTANCES was accepted")
Issue-Key: batch.eks-compute-environment-unsupported-kubernetes-version-rejected|_refusal#6|AssertionError|raise AssertionError(f"the compute environment was accepted, expected a refusal: {result!r}")
Issue-Key: batch.managed-instances-job-definition-without-essential-container-rejected|_refusal#7|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {got!r}")
Issue-Key: batch.second-quota-management-queue-on-connected-environment-rejected|_refusal#17|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected|_submit_refused#31|AssertionError|raise AssertionError(f"SubmitJob of an EC2 job definition was accepted as job {got['jobId']!r}")
Issue-Key: batch.managed-instances-job-definition-with-container-properties-rejected|run#8|AssertionError|assert (code, message) == expected, (
Issue-Key: batch.register-container-properties-job-definition-for-managed-instances-rejected|run#12|AssertionError|assert (code, message) == ("ClientException", expected), (
Issue-Key: batch.managed-instances-job-definition-keeps-task-execution-role|run#10|AssertionError|assert (code, head) == (
Issue-Key: batch.submit-array-job-size-one-or-over-ten-thousand-rejected|run#30|AssertionError|assert (code, message) == (
Issue-Key: batch.create-compute-environment-allocation-strategy-outside-enum-rejected|run#10|AssertionError|assert message == (
Issue-Key: batch.eks-job-definition-seccomp-type-outside-enum-rejected|run#4|AssertionError|assert message == want, f"seccomp type {bad!r} was refused with {message!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch: 10 refusal-contract causes — five invalid requests accepted and five refusals worded by the emulator instead of by Batch

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelJobs, CreateComputeEnvironment, RegisterJobDefinition, CreateJobQueue, SubmitJob

## Description
Ten net-new root causes in the Batch control/job-API refusal contract. Five requests AWS refuses are accepted (so the resource is created or the job is submitted), and five refusals carry an emulator-authored sentence instead of Batch's own wording. All ten are in the `batch` service. The open issue 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md covers other refusal verdicts; none of the ten below is in it. Causes 9 and 10 are the same generic "<Member> must be one of [...]" template the fixed issue 20261209T102212Z-batch-enum-value-refusals-on-ten-request-members.md claimed to replace — these two members were not covered by that fix.

Cause 1 of 10: CancelJobs does not refuse the whole call for a blank job entry.
AWS: CancelJobs (Smithy: input jobs: StringList required, reason required; errors ClientException httpError 400, ServerException 500; POST /v1/canceljobs). Recorded behavior: a `jobs` list holding a blank or whitespace-only entry is refused for the WHOLE call with HTTP 400 ClientException and the message `Error executing request, Exception : Job at index <index> must be a non-blank string., RequestId: <request id>` — fixed text `Error executing request, Exception : Job at index ` / ` must be a non-blank string., RequestId: `, with <index> the zero-based position of the blank entry in the request's jobs list and <request id> this request's id. No job in the call is cancelled.
Emulator: answers HTTP 200 with `successful: ['<job id>']` and a per-entry `errors: [{job: '', code: 'ValidationException', message: 'Provided name  is not supported pattern[a-zA-Z_0-9-]{1,128}'}]` — it cancels the good entry and reports the blank one per-entry.
Why: a client that sends a list with one blank id gets the other jobs cancelled irreversibly where AWS would have cancelled nothing, and sees a per-entry code/message AWS never produces for this class.
Fix: CancelJobs' handler/validation — validate every entry of `jobs` before any cancellation and refuse the whole request.
Traces: batch.cancel-jobs-blank-entry-refuses-whole-call-by-index

Cause 2 of 10: CreateComputeEnvironment accepts minvCpus on an ECS_MANAGED_INSTANCES compute environment.
AWS: ComputeResource.minvCpus exists in the model for every CRType, but for `type: ECS_MANAGED_INSTANCES` the recording shows the request refused with HTTP 400 ClientException `Error executing request, Exception : minvCpus is not applicable for ECS_MANAGED_INSTANCES., RequestId: <request id>` (fixed text plus this request's id) and NO environment created; the identical request without minvCpus is accepted and settles VALID with no minvCpus read back.
Emulator: accepts the request with minvCpus 0 and creates the environment.
Why: a client never learns the setting is inapplicable and reads back an environment AWS would not have created.
Fix: CreateComputeEnvironment validation for computeResources.type ECS_MANAGED_INSTANCES.
Traces: batch.ecs-managed-instances-compute-environment-min-vcpus-rejected

Cause 3 of 10: CreateComputeEnvironment accepts an unsupported eksConfiguration imageKubernetesVersion.
AWS: Ec2Configuration.imageKubernetesVersion (@length 1..256) is checked against the versions Batch supports BEFORE the EKS cluster is looked up: an unsupported value is refused with HTTP 400 ClientException `Error executing request, Exception : At least one imageKubernetesVersion in EC2Configuration is not supported., RequestId: <request id>`; the same request with no imageKubernetesVersion gets past that check and is refused only for the cluster, with a message beginning `No cluster found for name: <cluster name>.`.
Emulator: answers 200 and creates the compute environment for versions outside the supported set (e.g. two obviously out-of-range values), creating an environment that then describes.
Why: a misconfigured EKS environment is created instead of being rejected at the API, and the ordering of the two refusals (version before cluster) that clients rely on to diagnose is unobservable.
Fix: CreateComputeEnvironment's eksConfiguration/ec2Configuration validation, ahead of cluster resolution. (The open issue 20261217T004949Z-batch-eks-createcomputeenvironment-validates-nothing-about-its-eksconfiguration.md carries the same family of gaps for the `batch__eks` checks; this check is reported under `batch` and is not in it.)
Traces: batch.eks-compute-environment-unsupported-kubernetes-version-rejected

Cause 4 of 10: RegisterJobDefinition accepts an ecsProperties task whose containers are all non-essential.
AWS: a MANAGED_INSTANCES job definition whose taskProperties[].containers all have `essential: false` is refused with HTTP 400 ClientException `Error executing request, Exception : At least one container must be set as essential, RequestId: <request id>` and stores no revision; marking the main container essential makes the identical definition register as revision 1.
Emulator: answers HTTP 200 with `jobDefinitionName`/`jobDefinitionArn`/`revision: 1` and stores the revision.
Why: a client registers a definition that can never produce a task outcome, and the refusal that would have told it so never arrives.
Fix: RegisterJobDefinition validation of ecsProperties.taskProperties[].containers.
Traces: batch.managed-instances-job-definition-without-essential-container-rejected

Cause 5 of 10: CreateJobQueue accepts a second quota-management queue on a service environment that already has one.
AWS: a quota-management service environment serves exactly one quota-management job queue; a second CreateJobQueue naming the same serviceEnvironmentOrder entry is refused with ClientException and the message `Service environment <service environment ARN> is already attached to another quota management job queue <existing job queue ARN>.` (fixed text, with the two ARNs taken from the request and from the queue already attached), and no queue is created.
Emulator: answers HTTP 200 with the second queue's name and ARN and creates it.
Why: two queues end up attached to one quota-management environment, a state AWS forbids, so quota behavior diverges from then on.
Fix: CreateJobQueue validation/state for serviceEnvironmentOrder on quota-management environments.
Traces: batch.second-quota-management-queue-on-connected-environment-rejected

Cause 6 of 10: SubmitJob accepts an EC2 job definition on a queue backed by an ECS_MANAGED_INSTANCES environment.
AWS: submitting a job definition whose platformCapabilities are EC2 to a queue attached to an ECS Managed Instances compute environment is refused with HTTP 400 ClientException `Job Queue is attached to Compute Environment that can not run Jobs with capability EC2.` (fixed text, no request id appended) — for every variant of the submit (with and without containerOverrides) and also while the environment is DISABLED.
Emulator: accepts the submit and answers a jobId.
Why: a job that can never be placed is admitted, and the client gets a job id instead of the refusal that names the mismatch.
Fix: SubmitJob's queue/definition capability check.
Traces: batch.submit-ec2-job-definition-to-ecs-managed-instances-queue-rejected

Cause 7 of 10: the containerProperties-on-MANAGED_INSTANCES refusal message is emulator-authored.
AWS: RegisterJobDefinition with platformCapabilities [MANAGED_INSTANCES] and containerProperties is refused with HTTP 400 ClientException and the message `Error executing request, Exception : Cannot use ECS containerProperties for MANAGED_INSTANCES, RequestId: <request id>` — fixed text with this request's id appended; nothing is stored.
Emulator: refuses with ClientException but the message `Error executing request, Exception : job definitions with the MANAGED_INSTANCES platform capability must use ecsProperties, not containerProperties, RequestId: <request id>`.
Why: clients and tests that match on Batch's refusal text (or surface it to operators) see a sentence AWS never emits.
Fix: the message template in RegisterJobDefinition's validation.
Traces: batch.managed-instances-job-definition-with-container-properties-rejected, batch.register-container-properties-job-definition-for-managed-instances-rejected, batch.managed-instances-job-definition-keeps-task-execution-role

Cause 8 of 10: SubmitJob's array-size refusals use one combined range sentence instead of Batch's two.
AWS: ArrayProperties.size out of range is refused with HTTP 400 ClientException and two distinct messages — below the minimum: `Error executing request, Exception : Array Job size must be greater than 1, RequestId: <request id>`; above the maximum: `Error executing request, Exception : Array Job size cannot be greater than 10000, RequestId: <request id>` (fixed text each, with this request's id).
Emulator: refuses both with the single sentence `Error executing request, Exception : Array size must be between 2 and 10000., RequestId: <request id>`.
Why: a client cannot distinguish the under- and over-bound refusals, and neither sentence matches Batch's wording.
Fix: SubmitJob's arrayProperties validation messages.
Traces: batch.submit-array-job-size-one-or-over-ten-thousand-rejected

Cause 9 of 10: the allocationStrategy refusal reports the enum list instead of naming the value and the compute type.
AWS: Smithy CRAllocationStrategy values are BEST_FIT, BEST_FIT_PROGRESSIVE, BEST_FIT_PROGRESSIVE_ORDERED, SPOT_CAPACITY_OPTIMIZED, SPOT_PRICE_CAPACITY_OPTIMIZED, SPOT_CAPACITY_OPTIMIZED_PRIORITIZED. A value outside them is refused with ClientException `Error executing request, Exception : Invalid compute resource allocation strategy <value> for type <computeResources.type>., RequestId: <request id>` — fixed text with the rejected strategy and the compute-resource type taken from the request.
Emulator: refuses with `Error executing request, Exception : Allocation strategy must be one of [BEST_FIT, BEST_FIT_PROGRESSIVE, BEST_FIT_PROGRESSIVE_ORDERED, SPOT_CAPACITY_OPTIMIZED, SPOT_PRICE_CAPACITY_OPTIMIZED, SPOT_CAPACITY_OPTIMIZED_PRIORITIZED]., RequestId: <request id>`.
Why: the refusal neither echoes the offending value nor the type it is invalid for, which is what AWS's message tells the caller.
Fix: the enum-refusal message for computeResources.allocationStrategy in CreateComputeEnvironment's validation.
Traces: batch.create-compute-environment-allocation-strategy-outside-enum-rejected

Cause 10 of 10: the EKS seccompProfile type refusal reports the enum list instead of AWS's sentence.
AWS: an eksProperties securityContext seccompProfile `type` outside the allowed values is refused with ClientException `Error executing request, Exception : Unsupported seccomp profile type., RequestId: <request id>` (fixed text with this request's id).
Emulator: refuses with `Error executing request, Exception : Type must be one of [RuntimeDefault, Localhost, Unconfined]., RequestId: <request id>`.
Why: same as cause 9 — a message AWS never emits for this class.
Fix: the enum-refusal message for the seccompProfile type member in RegisterJobDefinition's validation.
Traces: batch.eks-job-definition-seccomp-type-outside-enum-rejected

## Evidence
Replay output, one line per cause:
1. CancelJobs: expected refusal, got 200 {'successful': ['8b56e94e-...'], 'errors': [{'job': '', 'code': 'ValidationException', 'message': 'Provided name  is not supported pattern[a-zA-Z_0-9-]{1,128}'}]}; expected ClientException 'Error executing request, Exception : Job at index 1 must be a non-blank string., RequestId: <id>'.
2. 'a compute environment setting minvCpus 0 on ECS_MANAGED_INSTANCES was accepted'; expected ClientException 'Error executing request, Exception : minvCpus is not applicable for ECS_MANAGED_INSTANCES.' with HTTP 400.
3. 'the compute environment was accepted, expected a refusal: {... HTTPStatusCode: 200, computeEnvironmentName: sim2real-batch-eksce-..., computeEnvironmentArn: ...}'; expected ClientException 'Error executing request, Exception : At least one imageKubernetesVersion in EC2Configuration is not supported.'.
4. 'the call was expected to be refused but answered {... HTTPStatusCode: 200, jobDefinitionName: ..., revision: 1}'; expected ClientException 'Error executing request, Exception : At least one container must be set as essential'.
5. 'the request was expected to be refused but succeeded: {... HTTPStatusCode: 200, jobQueueName: sim2real-qmc-jq2-..., jobQueueArn: ...}'; expected ClientException 'Service environment <env arn> is already attached to another quota management job queue <queue arn>.'.
6. 'SubmitJob of an EC2 job definition was accepted as job ...'; expected ClientException 'Job Queue is attached to Compute Environment that can not run Jobs with capability EC2.' + HTTP 400.
7. got ('ClientException', 'Error executing request, Exception : job definitions with the MANAGED_INSTANCES platform capability must use ecsProperties, not containerProperties, RequestId: <id>'); expected ('ClientException', 'Error executing request, Exception : Cannot use ECS containerProperties for MANAGED_INSTANCES, RequestId: <id>').
8. got 'Error executing request, Exception : Array size must be between 2 and 10000.'; expected 'Error executing request, Exception : Array Job size must be greater than 1' (size 1) and '... Array Job size cannot be greater than 10000' (size 10001).
9. got 'Error executing request, Exception : Allocation strategy must be one of [BEST_FIT, ...].'; expected 'Error executing request, Exception : Invalid compute resource allocation strategy LOWEST_PRICE for type EC2.'.
10. got 'Error executing request, Exception : Type must be one of [RuntimeDefault, Localhost, Unconfined].'; expected 'Error executing request, Exception : Unsupported seccomp profile type.'.

## Steps to Reproduce
Replay the behavioral checks listed in trace_ids against the emulator. Each one issues the named Batch call (CancelJobs with a blank entry; CreateComputeEnvironment with ECS_MANAGED_INSTANCES+minvCpus, with an unsupported eksConfiguration imageKubernetesVersion, with an allocationStrategy outside the enum; RegisterJobDefinition with all-non-essential ecsProperties containers, with containerProperties+MANAGED_INSTANCES, with an out-of-enum seccompProfile type; CreateJobQueue for a second quota-management queue on an attached service environment; SubmitJob with arrayProperties.size 1 and 10001 and of an EC2 definition to an ECS_MANAGED_INSTANCES-backed queue) and compares the status, error code and message against the recorded AWS response.
