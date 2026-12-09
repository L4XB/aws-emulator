Issue-Source: trace-sweep-divergence
Issue-Trace: batch-service-job-held-runnable-priority-and-bulk-terminate
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-service-job-held-runnable-priority-and-bulk-terminate batch-service-job-queue-input-validation
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|DescribeServiceJob|2xx->2xx|$.attempts
Issue-Key: batch|DescribeServiceJob|2xx->2xx|$.capacityUsage
Issue-Key: batch|DescribeJobQueues|2xx->2xx|$.jobQueues[*].statusReason
Issue-Commit: f1d60474c2072b61103f7fea6522ffa00e2e9ff0

# batch: DescribeServiceJob and DescribeJobQueues omit modeled response members (2 causes)

> _Note: this issue was identified against the code base at commit `f1d60474c2072b61103f7fea6522ffa00e2e9ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServiceJob

## Description
Two net-new wire divergences where a 200 response is structurally short of AWS's: modeled members that AWS always populates are absent. Both are separate defects and must be closed separately.

Cause 1 of 2: DescribeServiceJob omits attempts and capacityUsage.
AWS: Smithy: DescribeServiceJobResponse declares attempts (ServiceJobAttemptDetails, list) and capacityUsage (ServiceJobCapacityUsageDetailList of ServiceJobCapacityUsageDetail {capacityUnit: String — for service jobs the instance type; quantity: Double}). Recorded behavior: a described service job carries attempts as a list (empty while the job has not been attempted) and capacityUsage as a one-element list naming the capacity unit the job consumes and its quantity.
Emulator: both members are absent from the 200 body (attempts missing, capacityUsage missing), on every describe of the job across the fixture.
Why: a client that reads attempts to count retries, or capacityUsage to account for the capacity a service job holds, gets null instead of a list — attempt counting and capacity accounting are impossible, and typed SDKs that treat the absent list as unset rather than empty diverge from a real call.
Fix: the DescribeServiceJob serializer/state — carry the job's attempt list (empty when there is none) and derive capacityUsage from the job's requested capacity.
Traces: batch-service-job-held-runnable-priority-and-bulk-terminate#task#11; also #task#14 and #task#16.

Cause 2 of 2: DescribeJobQueues omits statusReason on a healthy queue.
AWS: Smithy: JobQueueDetail.statusReason is "A short, human-readable string to provide additional details for the current status of the job queue" and accompanies status. Recorded behavior: a queue whose status is VALID is described with statusReason "JobQueue Healthy" — fixed text for the healthy state, not a per-run value.
Emulator: returns the JobQueueDetail with no statusReason at all ($.jobQueues[0].statusReason missing).
Why: a client that surfaces or asserts on the queue's status detail (the documented companion of status) sees nothing, so a healthy queue is indistinguishable from one whose reason the service has not published.
Fix: the DescribeJobQueues serializer / job-queue state — populate statusReason alongside status.
Traces: batch-service-job-queue-input-validation#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 88.3%). Expected (recorded AWS) vs actual (emulator):
1) DescribeServiceJob, batch-service-job-held-runnable-priority-and-bulk-terminate#task#11 (cluster also covers #task#14 and #task#16): status 200/200; $.attempts expected [] got None; $.capacityUsage expected [{'capacityUnit': 'ml.m5.large', 'quantity': 2}] got None. (The instance type and quantity shown are this recording's values; the requirement is that the member is present and describes the job's own capacity.)
2) DescribeJobQueues, batch-service-job-queue-input-validation#task#6: status 200/200; $.jobQueues[0].statusReason expected 'JobQueue Healthy' got None.
Model evidence: Smithy com-amazonaws-batch-awsbatchv20160810 — DescribeServiceJobResponse members attempts (ServiceJobAttemptDetails) and capacityUsage (ServiceJobCapacityUsageDetailList); ServiceJobCapacityUsageDetail {capacityUnit, quantity}; JobQueueDetail.statusReason documented as the human-readable detail for the queue's current status.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: fixture batch-service-job-held-runnable-priority-and-bulk-terminate, step task#11 (also task#14, task#16) — DescribeServiceJob; assert attempts and capacityUsage are present in the 200 body.
3. Cause 2: fixture batch-service-job-queue-input-validation, step task#6 — DescribeJobQueues on a VALID queue; assert $.jobQueues[0].statusReason is present and reads 'JobQueue Healthy'.
