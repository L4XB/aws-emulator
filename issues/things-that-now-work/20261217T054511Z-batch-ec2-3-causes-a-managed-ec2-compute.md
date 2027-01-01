Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine batch__ec2.compute-environment-tags-win-over-launch-template-tags-on-instances batch__ec2.compute-environment-launch-template-by-both-id-and-name-rejected batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance
Issue-Key: batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine|_until#19|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: batch__ec2.compute-environment-tags-win-over-launch-template-tags-on-instances|_until#22|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: batch__ec2.compute-environment-launch-template-by-both-id-and-name-rejected|_refused#26|AssertionError|raise AssertionError(f"the compute environment was accepted: {result!r}")
Issue-Key: batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance|run#60|AssertionError|assert control["status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch__ec2: 3 causes — a managed EC2 compute environment launches no instance, a launch template named by both id and name is accepted, and an unplaceable multinode job ends FAILED instead of staying RUNNABLE

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment, SubmitJob

## Description
Three net-new root causes where Batch's EC2-backed compute plane diverges, all under the `batch__ec2` heading.

Cause 1 of 3: a MANAGED EC2 compute environment with jobs on its queue never launches an EC2 instance.
AWS: a MANAGED compute environment of computeResources.type EC2 with minvCpus 0, maxvCpus > 0, instanceTypes and (optionally) a launchTemplate scales out when a job is placed: exactly one EC2 instance appears, carrying the instance type the environment overrides onto the template and the union of the environment's security groups with the template's, and carrying both the environment's `tags` and the launch template's TagSpecifications (the environment's value winning on a shared key).
Emulator: no instance is ever launched — DescribeInstances filtered on the environment's label keeps reading an empty list until the check's budget expires, so neither the instance-type/security-group combination nor the tag precedence can be observed at all.
Why: every client behavior that depends on Batch actually creating EC2 capacity (instance type selection, security-group merging, instance tagging, anything reading the instance) is unobservable; the compute environment reports VALID while backing nothing.
Fix: the compute-environment scale-out path that creates EC2 instances for a managed EC2 environment (its state/EC2 projection).
Traces: batch__ec2.compute-environment-instance-type-overrides-template-and-security-groups-combine, batch__ec2.compute-environment-tags-win-over-launch-template-tags-on-instances

Cause 2 of 3: CreateComputeEnvironment accepts a launchTemplate naming both launchTemplateId and launchTemplateName.
AWS: computeResources.launchTemplate (LaunchTemplateSpecification) may name the template by id or by name, not both; naming both is refused with HTTP 400 ClientException and the message `Error executing request, Exception : One of LaunchTemplateId and LaunchTemplateName or LaunchTemplate.Overrides is required., RequestId: <request id>` (fixed text with this request's id appended), and no compute environment is created. The identical request naming the template by id alone is accepted and settles VALID.
Emulator: answers HTTP 200 and creates the environment.
Why: an ambiguous template reference is accepted, so a client never learns which reference Batch would have used and gets an environment AWS would not have created.
Fix: CreateComputeEnvironment's validation of computeResources.launchTemplate.
Traces: batch__ec2.compute-environment-launch-template-by-both-id-and-name-rejected

Cause 3 of 3: a multinode job pinned to an instance type the environment cannot launch ends FAILED with an emulator-authored reason instead of being held RUNNABLE.
AWS: a one-node multinode job whose node properties demand an instance type the compute environment does not offer stays RUNNABLE for the whole life of the environment with statusReason naming JOB_RESOURCE_REQUIREMENT, and no instance is launched for it; a job for the environment's own instance type runs and succeeds on the same queue.
Emulator: the job goes terminal FAILED with the statusReason `This emulator starts no container image, so the program the job's container declares as its own entrypoint was never started: declare a command this emulator performs.` — an emulator-authored sentence that is not a Batch status reason at all.
Why: a client polling for a stuck-in-RUNNABLE diagnosis (the documented troubleshooting path) instead sees a terminal failure with a reason no AWS tooling can interpret.
Fix: the job placement/state machine for multinode jobs whose resource requirements no instance in the environment satisfies, and the statusReason it writes.
Traces: batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance

## Evidence
1. AssertionError: timed out waiting for one launched instance; last read []  /  AssertionError: timed out waiting for one launched instance carrying both tag sets; last read [].
2. AssertionError: the compute environment was accepted: {... 'HTTPStatusCode': 200, 'computeEnvironmentName': 'sim2real-xsvc-ce-...', 'computeEnvironmentArn': '...'} — expected ClientException 'Error executing request, Exception : One of LaunchTemplateId and LaunchTemplateName or LaunchTemplate.Overrides is required., RequestId: <id>'.
3. AssertionError: the job for c6i.large ended 'FAILED': "This emulator starts no container image, so the program the job's container declares as its own entrypoint was never started: declare a command this emulator performs." — expected RUNNABLE with statusReason naming JOB_RESOURCE_REQUIREMENT and no instance launched.

## Steps to Reproduce
Replay the checks in trace_ids. (1) Create a managed EC2 compute environment over a launch template, attach a queue, submit a job and poll EC2 DescribeInstances for the environment's label. (2) CreateComputeEnvironment with computeResources.launchTemplate carrying both launchTemplateId and launchTemplateName. (3) Submit a one-node multinode job pinned to an instance type outside the environment's instanceTypes and poll DescribeJobs.
