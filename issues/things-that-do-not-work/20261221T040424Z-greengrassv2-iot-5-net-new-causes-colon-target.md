Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2__iot.colon-thing-name-core-device-deployment-rejected greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected greengrassv2__iot.deployment-to-colon-named-thing-group-rejected greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution greengrassv2__iot.thing-joining-deployed-group-receives-job-execution
Issue-Key: greengrassv2__iot.colon-thing-name-core-device-deployment-rejected|run#13|AssertionError|assert got == ("ValidationException",
Issue-Key: greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected|_assert_refused#24|AssertionError|assert got == want, f"deploying to a colon-named thing answered {got!r}, expected {want!r}"
Issue-Key: greengrassv2__iot.deployment-to-colon-named-thing-group-rejected|_assert_refused#27|AssertionError|assert got == want, f"the request answered {got!r}, expected {want!r}"
Issue-Key: greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected|run#24|AssertionError|assert got == (
Issue-Key: greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected|_error#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution|_settle#21|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution|_poll#13|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot.thing-joining-deployed-group-receives-job-execution|_wait_for#26|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2 com.amazonaws.iot#AWSIotService
Issue-Commit: 7f2de553c527acc975b84ab669339da449de63d8

# greengrassv2__iot: 5 net-new causes — colon-target ValidationException message dropped the ARN and its note, ListJobExecutionsForJob's enum refusal omits the rejected value, iot DeleteJob still deletes a Greengrass-managed job, CancelDeployment never reaches the job/executions, and a thing joining the group after the deployment gains no execution

> _Note: this issue was identified against the code base at commit `7f2de553c527acc975b84ab669339da449de63d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Five net-new root causes in the greengrassv2 <-> IoT Jobs bridge, all under the suite heading `### greengrassv2__iot`. None of the eight checks they are grounded in is marked ALREADY FILED or OWNED by the replay report.

Context for the fixer: the open issue 20261216T224654Z-greengrassv2-iot-8-net-new-causes-the-iot.md describes earlier causes for this heading, and its replay keys for several of these checks are stale — the checks now get FURTHER than they did (member executions for the group's existing things are created and read QUEUED) and fail at new points. Causes 2, 4 and 5 below are the new failure points; Cause 3 is the same behaviour that issue's Cause 7 names from a SIBLING check (greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected), filed here because the check listed below is marked neither ALREADY FILED nor OWNED and must be closed on its own.

Cause 1 of 5: CreateDeployment's refusal of a targetArn whose thing / thing-group name contains a colon carries the wrong message — the ARN is missing from the head of the sentence and the "Please note that" clause is gone.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment.targetArn is required with pattern ^arn:[^:]*:iot:[^:]*:[0-9]+:(thing|thinggroup)/.+$ (so a colon INSIDE the resource name passes the pattern) and the operation models ValidationException (client error, httpError 400). Recorded behavior: IoT accepts a thing/thing-group name containing `:`, but Greengrass refuses it as a deployment target with HTTP 400 ValidationException and Message "targetArn is invalid: {target}. Please note that we currently do not support `:` in the Greengrass core device name or the Iot thing group name{target}" — the fixed text is "targetArn is invalid: ", then ". Please note that we currently do not support `:` in the Greengrass core device name or the Iot thing group name", and {target} is the targetArn from the request, which AWS interpolates TWICE (once after the colon, once appended after "name"). The same message is used for a thing target and for a thinggroup target.
Emulator: the status (400) and code (ValidationException) are right, the message is not. Observed, verbatim: 'targetArn is invalid: we currently do not support `:` in the Greengrass core device name or the Iot thing group name{target}' — the request's targetArn is not interpolated after "targetArn is invalid: ", and the fixed words ". Please note that " are missing, so the sentence reads "targetArn is invalid: we currently do not support ...".
Why: the message is the only place the refusal says WHICH target was rejected. A client (or a CDK/CloudFormation provider) that surfaces Error.Message to an operator loses the offending ARN entirely, and any client pinning AWS's wording sees a different sentence for an error class it is supposed to recognise.
Fix: the greengrassv2 CreateDeployment handler's targetArn validation / its refusal-message renderer — emit the full template with the request's targetArn in both positions.
Traces: greengrassv2__iot.colon-thing-name-core-device-deployment-rejected, greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected, greengrassv2__iot.deployment-to-colon-named-thing-group-rejected.

Cause 2 of 5: iot ListJobExecutionsForJob refuses an out-of-enum `status` with a validation message that omits the rejected value.
AWS: Smithy com.amazonaws.iot#ListJobExecutionsForJob.status targets JobExecutionStatus (enum: QUEUED, IN_PROGRESS, SUCCEEDED, FAILED, TIMED_OUT, REJECTED, REMOVED, CANCELED) bound to httpQuery "status"; the operation models InvalidRequestException (client error, httpError 400). Recorded behavior for a value outside the set: HTTP 400 InvalidRequestException with Message "1 validation error detected: Value '<value>' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [REMOVED, SUCCEEDED, TIMED_OUT, IN_PROGRESS, QUEUED, CANCELED, FAILED, REJECTED]" — the fixed text is "1 validation error detected: Value '", "' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [REMOVED, SUCCEEDED, TIMED_OUT, IN_PROGRESS, QUEUED, CANCELED, FAILED, REJECTED]", and the quoted value is the one from the request.
Emulator: the code and the constraint clause match, but the rejected value and its quotes are dropped. Observed, verbatim: ('InvalidRequestException', "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [REMOVED, SUCCEEDED, TIMED_OUT, IN_PROGRESS, QUEUED, CANCELED, FAILED, REJECTED]") where AWS writes "Value 'ACTIVE' at 'status'" for a request sending status=ACTIVE.
Why: the quoted value is what tells a client which of its inputs was wrong; a request carrying several filters gives an operator a message that names no value at all, and clients that match AWS's wording do not match this one.
Fix: the iot validation-message renderer for enum constraints (shared by the Jobs list handlers) — interpolate the request's value between "Value '" and "' at '<member path>'".
Traces: greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected.

Cause 3 of 5: iot DeleteJob succeeds on the IoT job that a Greengrass deployment manages.
AWS: Smithy com.amazonaws.iot#DeleteJob (DELETE /jobs/{jobId}, force as httpQuery) models InvalidRequestException (client error, httpError 400). Recorded behavior: DeleteJob(jobId=<the deployment's iotJobId>, force=true) is refused with HTTP 400 InvalidRequestException and Message "The job <jobId> is fully managed by AWS IoT Greengrass Deployment. Please retry the operation using management feature provided by AWS IoT Greengrass Deployment." — fixed text "The job " and " is fully managed by AWS IoT Greengrass Deployment. Please retry the operation using management feature provided by AWS IoT Greengrass Deployment.", with the job id taken from the request. After the refusal the job is unchanged (DescribeJob IN_PROGRESS, the member's execution QUEUED), while a job the caller created directly with iot CreateJob on the same thing group deletes normally.
Emulator: the forced delete is carried out. Observed, verbatim: `AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}` — HTTP 200 and an empty body where AWS answers 400 InvalidRequestException.
Why: AWS makes the deployment/job invariant unbreakable by refusing the direct delete. Allowing it lets a client destroy the job carrying a live deployment, leaving a deployment that points at a job that no longer exists — a state the real service cannot reach — and the guard-rail cannot be exercised at all.
Fix: the iot DeleteJob handler's ownership check (same check belongs on the other job mutations) — when the job's owner is a Greengrass deployment, refuse with InvalidRequestException (400) and the message above and leave the job and its executions untouched.
Traces: greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected. (Same behaviour as Cause 7 of the open issue 20261216T224654Z-greengrassv2-iot-8-net-new-causes-the-iot.md, which is grounded in the sibling check greengrassv2__iot.iot-delete-job-of-deployment-managed-job-rejected; this check is not owned by it.)

Cause 4 of 5: CancelDeployment does not move the deployment, its IoT job or the member things' job executions to CANCELED — every post-cancel read keeps answering the pre-cancel value until the check is killed.
AWS: Smithy com.amazonaws.greengrassv2#CancelDeployment (POST /greengrass/v2/deployments/{deploymentId}/cancel, 200). Recorded behavior: after CancelDeployment the deployment leaves ACTIVE and GetDeployment reports deploymentStatus CANCELED; the IoT job named by the create response's iotJobId leaves IN_PROGRESS and DescribeJob reports status CANCELED; every member thing's QUEUED execution of that job leaves QUEUED and DescribeJobExecution(jobId, thingName) reports status CANCELED. An untouched twin deployment for another group keeps deploymentStatus ACTIVE, its job IN_PROGRESS and its member's execution QUEUED.
Emulator: the cancel is accepted but nothing transitions. Both checks poll a post-cancel read (deployment status != ACTIVE, job status != IN_PROGRESS, member execution status not in QUEUED/IN_PROGRESS) and are killed at the harness budget — observed, verbatim: `Check timed out after 60.0s`. The group, thing, deployment and job ids are per-run; the requirement is that the cancel reaches all three records.
Why: CancelDeployment is the documented way to stop a fleet rollout. With no transition, a client that cancels and then waits for the deployment or its devices to report CANCELED waits forever, and devices are never told to stop — the emulator reports a cancelled rollout as still running.
Fix: the greengrassv2 CancelDeployment handler and the iot Jobs state it writes — set the deployment CANCELED, cancel its IoT job, and cancel the not-yet-started (QUEUED/IN_PROGRESS) executions of that job, leaving other deployments' jobs and executions alone.
Traces: greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution, greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution.

Cause 5 of 5: a thing added to the targeted thing group AFTER the deployment gains no execution of the deployment's continuous IoT job.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment returns iotJobId/iotJobArn for a thinggroup targetArn; that job is created with targetSelection CONTINUOUS over the group, so IoT keeps the job's execution set in step with group MEMBERSHIP. Recorded behavior: after AddThingToThingGroup for a thing created but not yet in the group, ListJobExecutionsForJob(jobId) gains a row for that thing with jobExecutionSummary.status QUEUED and DescribeJobExecution(jobId, thingName=<late thing>) answers status QUEUED with thingArn equal to that thing's ARN, while a thing kept outside the group has no row and DescribeJobExecution for it answers ResourceNotFoundException with Message "Job execution for thing <thingName> cannot be found within job <jobId>." (fixed text "Job execution for thing ", " cannot be found within job ", "." with the thing name and job id from the request).
Emulator: the existing member's execution is created, but the late joiner never gains one, so the poll for its execution runs until the check is killed — observed, verbatim: `Check timed out after 60.0s`.
Why: continuous group deployments are how fleets are kept converged: a device provisioned into the group after the rollout must pick the deployment up. Here it never does, so a client that adds a device and waits for it to be notified hangs, and the fleet silently splits into devices that got the deployment and devices that never will.
Fix: the iot Jobs state behind AddThingToThingGroup (and the greengrassv2 deployment's job record) — when a thing joins a group that a CONTINUOUS job targets, materialise a QUEUED execution of that job for it, and keep non-members without one.
Traces: greengrassv2__iot.thing-joining-deployed-group-receives-job-execution.

## Evidence
Suite: 445/622 passed (71.5%). Per-service: greengrassv2__iot 6/34 (18%), 28 failed; the eight checks below are the ones not marked ALREADY FILED or OWNED.

Cause 1 — CreateDeployment colon-target message:
[mismatch] greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected
  AssertionError: deploying to a colon-named thing answered (400, 'ValidationException', 'targetArn is invalid: we currently do not support `:` in the Greengrass core device name or the Iot thing group name{target}'), expected (400, 'ValidationException', 'targetArn is invalid: {target}. Please note that we currently do not support `:` in the Greengrass core device name or the Iot thing group name{target}')
[mismatch] greengrassv2__iot.deployment-to-colon-named-thing-group-rejected
  AssertionError: the request answered (400, 'ValidationException', 'targetArn is invalid: we currently do not support `:` in the Greengrass core device name or the Iot thing group name{target}'), expected (400, 'ValidationException', 'targetArn is invalid: {target}. Please note that we currently do not support `:` in the Greengrass core device name or the Iot thing group name{target}')
[mismatch] greengrassv2__iot.colon-thing-name-core-device-deployment-rejected
  AssertionError: a deployment to the colon thing answered code 'ValidationException'; message carries the note=False, starts with the ARN form=False
  Expected: Message "targetArn is invalid: <targetArn>. Please note that we currently do not support `:` in the Greengrass core device name or the Iot thing group name<targetArn>"; the colon-free neighbour deploys and the colon thing is left unchanged in IoT.

Cause 2 — ListJobExecutionsForJob enum refusal:
[mismatch] greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected
  AssertionError: status=ACTIVE gave ('InvalidRequestException', "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [REMOVED, SUCCEEDED, TIMED_OUT, IN_PROGRESS, QUEUED, CANCELED, FAILED, REJECTED]")
  Expected: the same code and clause but "Value 'ACTIVE' at 'status' failed to satisfy constraint: ...".

Cause 3 — iot DeleteJob on a Greengrass-managed job:
[mismatch] greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}
  Expected: HTTP 400 InvalidRequestException, Message starting "The job " and ending " is fully managed by AWS IoT Greengrass Deployment. Please retry the operation using management feature provided by AWS IoT Greengrass Deployment.", with DescribeJob still IN_PROGRESS and the member's execution still QUEUED afterwards.

Cause 4 — CancelDeployment transitions:
[mismatch] greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution — Check timed out after 60.0s
[mismatch] greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution — Check timed out after 60.0s
  Expected after CancelDeployment: GetDeployment deploymentStatus 'CANCELED', DescribeJob(jobId=<iotJobId>) status 'CANCELED', DescribeJobExecution(jobId, thingName=<member>) status 'CANCELED'; an untouched twin stays ACTIVE / IN_PROGRESS / QUEUED.
  Actual: the post-cancel polls keep reading the pre-cancel values until the harness kills the check.

Cause 5 — late group member:
[mismatch] greengrassv2__iot.thing-joining-deployed-group-receives-job-execution — Check timed out after 60.0s
  Expected: after AddThingToThingGroup for a thing added once the deployment exists, ListJobExecutionsForJob(jobId) lists it with status 'QUEUED' and DescribeJobExecution(jobId, thingName=<late thing>) reads QUEUED with its thingArn, while a thing outside the group has no row and DescribeJobExecution answers ResourceNotFoundException "Job execution for thing <thing> cannot be found within job <job>.".
  Actual: the early member's execution appears, the late joiner's never does, so the wait runs until the check is killed.

## Steps to Reproduce
Common setup for causes 2-5: iot CreateThingGroup(<group>); iot CreateThing(<member>); iot AddThingToThingGroup(<group>, <member>); greengrassv2 CreateDeployment(targetArn=<groupArn>, deploymentName=<name>) and note deploymentId / iotJobId.

Cause 1:
1. iot CreateThing(thingName="<base>:edge") — accepted by IoT — and note its thingArn; likewise create a thinggroup whose name contains ':'.
2. greengrassv2 CreateDeployment(targetArn=<that thing or thinggroup ARN>, deploymentName=<base>, components={}).
3. Read Error.Message: observe "targetArn is invalid: we currently do not support `:` in ..." instead of "targetArn is invalid: <targetArn>. Please note that we currently do not support `:` in the Greengrass core device name or the Iot thing group name<targetArn>".
4. Re-replay greengrassv2__iot.colon-thing-name-core-device-deployment-rejected, greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected, greengrassv2__iot.deployment-to-colon-named-thing-group-rejected.

Cause 2:
1. iot ListJobExecutionsForJob(jobId=<iotJobId>, status="ACTIVE").
2. Observe Error.Message "1 validation error detected: Value at 'status' failed to satisfy constraint: ..." — the quoted rejected value is missing.
3. Re-replay greengrassv2__iot.deployment-job-execution-unknown-status-filter-rejected.

Cause 3:
1. Wait until iot DescribeJobExecution(jobId=<iotJobId>, thingName=<member>) reads QUEUED.
2. iot DeleteJob(jobId=<iotJobId>, force=true): observe HTTP 200 instead of HTTP 400 InvalidRequestException.
3. Confirm a job created directly by iot CreateJob on the same group still deletes successfully.
4. Re-replay greengrassv2__iot.iot-delete-job-on-deployment-managed-job-rejected.

Cause 4:
1. greengrassv2 CancelDeployment(deploymentId=<deploymentId>).
2. Poll greengrassv2 GetDeployment(deploymentId) — stays ACTIVE; iot DescribeJob(jobId=<iotJobId>) — never CANCELED; iot DescribeJobExecution(jobId, thingName=<member>) — stays QUEUED.
3. Re-replay greengrassv2__iot.cancel-deployment-cancels-backing-iot-job-and-execution and greengrassv2__iot.cancel-deployment-cancels-iot-job-and-member-execution.

Cause 5:
1. After the deployment exists and the existing member reads QUEUED, iot CreateThing(<late>) then iot AddThingToThingGroup(thingGroupName=<group>, thingName=<late>).
2. Poll iot ListJobExecutionsForJob(jobId=<iotJobId>) for a row whose thingArn is <late>'s ARN: none ever appears; DescribeJobExecution(jobId, thingName=<late>) keeps answering ResourceNotFoundException.
3. Re-replay greengrassv2__iot.thing-joining-deployed-group-receives-job-execution.
