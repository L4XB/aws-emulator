Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-job-create-get-and-batch-get
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-job-create-get-and-batch-get deadline-job-members-list deadline-job-step-listing deadline-job-step-update-and-graph-reads deadline-task-and-job-batch-updates deadline-worker-batch-get-job-entity deadline-job-listing-parameters-and-template-copy deadline-job-step-read-after-no-fleet-settles deadline-job-step-task-reads deadline-queue-job-parameters-storage-profile-and-batch-updates deadline-session-action-assigned-and-reported
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|CreateJob|2xx->2xx|$.arn
Issue-Key: deadline|CreateJob|2xx->2xx|status
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline CreateJob answers HTTP 201 instead of 200

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Two failing clusters, one root cause: CreateJob's success status code.

Cause 1 of 2: CreateJob answers HTTP 201 where AWS answers HTTP 200.
AWS: recorded behavior - the recorded Deadline Cloud response to CreateJob (POST /2023-10-12/farms/{farmId}/queues/{queueId}/jobs) is HTTP 200 with body {"jobId": "<jobId>"} (plus the `arn`, see the separate arn issue). Note that the on-disk Smithy model declares @http(code: 201) for CreateJob, so the model and the wire disagree; the recorded service response is 200 and that is what a client sees.
Emulator: answers HTTP 201 with the jobId body.
Why: 201 and 200 are different success codes to any client that switches on the exact status (a strict HTTP client, a recorded-contract test, an API gateway or a proxy that treats 201 as 'created, follow Location'). A client asserting 200 on CreateJob fails against the emulator even though the body is right.
Fix: the CreateJob handler's success status code (the operation's HTTP binding as served, not the model's 201).
Traces: deadline-job-create-get-and-batch-get#task#4 - this cluster also shows $.arn missing, which the 'deadline resource responses omit the arn member' issue owns.

Cause 2 of 2: the same 201-for-200 on CreateJob when it is driven from a fixture's setup, i.e. independently of the request's parameters or template type.
AWS: as cause 1 - HTTP 200.
Emulator: HTTP 201.
Why: as cause 1; recorded here as its own cluster because the status is the only difference in these steps, which shows the code is unconditional rather than a side effect of the particular request.
Fix: the same CreateJob status code.
Traces: deadline-job-listing-parameters-and-template-copy#setup#3 (the same cluster covers setup#3 of deadline-job-step-read-after-no-fleet-settles and deadline-job-step-task-reads, setup#5 of deadline-queue-job-parameters-storage-profile-and-batch-updates and setup#14 of deadline-session-action-assigned-and-reported).

## Evidence
Cause 1 - deadline-job-create-get-and-batch-get#task#4 (CreateJob): status expected 200, got 201; $.arn missing (expected a job ARN, got None).
Cause 2 - deadline-job-listing-parameters-and-template-copy#setup#3 (CreateJob): status expected 200, got 201 - the ONLY difference in the step; the body matched.
On-disk model for reference: com.amazonaws.deadline#CreateJob http {method: POST, uri: /2023-10-12/farms/{farmId}/queues/{queueId}/jobs, code: 201}; the recorded AWS response is 200.

## Steps to Reproduce
Boot the emulator, then: CreateFarm; CreateQueue; CreateJob with any valid template and priority. The reply is HTTP 201 with {"jobId": ...}; the recorded AWS reply for the same call is HTTP 200. Reproduces on every CreateJob, with any template type or parameter set.
