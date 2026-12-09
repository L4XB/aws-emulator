Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-customer-managed-worker-registration-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-customer-managed-worker-registration-lifecycle deadline-worker-batch-get-job-entity deadline-update-worker-schedule-started-worker deadline-update-worker-start-stop-host-properties deadline-farm-get-update-round-trip deadline-farm-members-disassociate deadline-farm-members-list deadline-fleet-update-and-list deadline-job-create-get-and-batch-get deadline-job-members-list deadline-task-and-job-batch-updates deadline-queue-get-and-update deadline-queue-listing-pages-and-membership deadline-queue-budget-lifecycle
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|CreateWorker|2xx->2xx|$.arn
Issue-Key: deadline|GetWorker|2xx->2xx|$.arn
Issue-Key: deadline|ListWorkers|2xx->2xx|$.workers[*].arn
Issue-Key: deadline|CreateFarm|2xx->2xx|$.arn
Issue-Key: deadline|GetFarm|2xx->2xx|$.arn
Issue-Key: deadline|CreateFleet|2xx->2xx|$.arn
Issue-Key: deadline|ListFleets|2xx->2xx|$.fleets[*].arn
Issue-Key: deadline|ListFleets|2xx->2xx|$.fleets[*].configuration.customerManaged.tagPropagationMode
Issue-Key: deadline|CreateQueue|2xx->2xx|$.arn
Issue-Key: deadline|CreateBudget|2xx->2xx|$.arn
Issue-Key: deadline|ListBudgets|2xx->2xx|$.budgets[*].arn
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline resource responses omit the arn member entirely

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorker

## Description
Deadline Cloud returns an `arn` for every resource it creates and reads; the emulator never emits one. Ten failing clusters, one per operation family; all ten must be closed.

SHARED REQUIREMENT
AWS: recorded behavior only - the Smithy model's Create*/Get*/List* output shapes for farm, fleet, queue, job, worker and budget do not declare `arn`, but the recorded AWS responses carry it on every one of them, at HTTP 200. The value is the resource's ARN, built as arn:<partition>:deadline:<region>:<accountId>:<hierarchical resource path>, where the path nests the resource under its parents, e.g. farm/<farmId>, farm/<farmId>/fleet/<fleetId>, farm/<farmId>/queue/<queueId>, farm/<farmId>/queue/<queueId>/job/<jobId>, farm/<farmId>/fleet/<fleetId>/worker/<workerId>, farm/<farmId>/budget/<budgetId>. The fixed parts are the 'arn:<partition>:deadline:' prefix and the segment names (farm/, fleet/, queue/, job/, worker/, budget/); partition, region, account id and the ids are taken from the request and the emulator's state - the recordings' us-west-2/000000000000 and specific ids are not requirements.
Emulator: every one of these responses omits `arn` (the key is absent, not null), on both the create reply and the subsequent reads/listings.
Why: a client that tags, shares, or writes an IAM/RAM policy for a Deadline resource takes the ARN straight from the create or get reply; here it gets nothing, so every ARN-consuming flow (resource tagging, cross-account sharing, policy construction, CloudFormation physical ids) breaks, and list-then-act code cannot identify the resource it just read.
Fix: the ARN construction in the deadline resource state plus the output assembly of each listed handler - one shared arn() over (partition, region, account, parent chain, id), emitted by every create/get/list serializer.

Cause 1 of 10: CreateWorker omits arn. Traces: deadline-customer-managed-worker-registration-lifecycle#task#7 (also affects task#8 and deadline-worker-batch-get-job-entity#task#9).
Cause 2 of 10: GetWorker omits arn. Traces: deadline-customer-managed-worker-registration-lifecycle#task#9 (also deadline-update-worker-schedule-started-worker#task#13 and four steps of deadline-update-worker-start-stop-host-properties).
Cause 3 of 10: ListWorkers omits workers[].arn. Traces: deadline-customer-managed-worker-registration-lifecycle#task#11 (also deadline-update-worker-start-stop-host-properties#task#14).
Cause 4 of 10: CreateFarm omits arn. Traces: deadline-farm-get-update-round-trip#task#1 (also the setup step of seven other deadline fixtures).
Cause 5 of 10: GetFarm omits arn. Traces: deadline-farm-get-update-round-trip#task#2.
Cause 6 of 10: CreateFleet omits arn. Traces: deadline-fleet-update-and-list#setup#4 (also deadline-worker-batch-get-job-entity#setup#4).
Cause 7 of 10: ListFleets omits fleets[].arn (and, in the same cluster, fleets[].configuration.customerManaged.tagPropagationMode - see the separate fleet-configuration issue). Traces: deadline-fleet-update-and-list#task#6 (also task#10).
Cause 8 of 10: CreateQueue omits arn. Traces: deadline-job-create-get-and-batch-get#setup#2 (also six further steps across the queue/job fixtures).
Cause 9 of 10: CreateBudget omits arn. Traces: deadline-queue-budget-lifecycle#task#3.
Cause 10 of 10: ListBudgets omits budgets[].arn. Traces: deadline-queue-budget-lifecycle#task#5.

The same omission also appears inside clusters filed elsewhere (GetJob/BatchGetJob/ListJobs, GetFleet, GetQueue, GetBudget); fixing the shared ARN emission closes those occurrences too, but each of those clusters is listed under its own issue for its own additional cause.

## Evidence
Cause 1 - deadline-customer-managed-worker-registration-lifecycle#task#7 (CreateWorker, 200 vs 200): $.arn missing (expected a worker ARN, got None).
Cause 2 - ...#task#9 (GetWorker, 200 vs 200): $.arn missing - expected 'arn:aws:deadline:<region>:<account>:farm/<farmId>/fleet/<fleetId>/worker/<workerId>' (recording: arn:aws:deadline:us-west-2:000000000000:farm/farm-32a2861990233b3c830e4a5d227f8682/fleet/fleet-32440314357957ba38042730113f8e4f/worker/worker-b93635ee2a81b81df6a51218f31b86bd), got None.
Cause 3 - ...#task#11 (ListWorkers): $.workers[0].arn missing, got None.
Cause 4 - deadline-farm-get-update-round-trip#task#1 (CreateFarm): $.arn missing.
Cause 5 - ...#task#2 (GetFarm): $.arn missing - expected 'arn:aws:deadline:<region>:<account>:farm/<farmId>'.
Cause 6 - deadline-fleet-update-and-list#setup#4 (CreateFleet): $.arn missing.
Cause 7 - deadline-fleet-update-and-list#task#6 (ListFleets): $.fleets[0].arn missing - expected 'arn:...:farm/<farmId>/fleet/<fleetId>'.
Cause 8 - deadline-job-create-get-and-batch-get#setup#2 (CreateQueue): $.arn missing.
Cause 9 - deadline-queue-budget-lifecycle#task#3 (CreateBudget): $.arn missing - expected 'arn:...:farm/<farmId>/budget/<budgetId>'.
Cause 10 - deadline-queue-budget-lifecycle#task#5 (ListBudgets): $.budgets[0].arn missing.
In every case the HTTP status matched (200) and the key is absent from the JSON body.

## Steps to Reproduce
Boot the emulator and replay the listed fixtures. Minimal path: CreateFarm -> read $.arn (absent); GetFarm -> $.arn absent; CreateFleet / ListFleets -> arn absent; CreateQueue -> arn absent; CreateWorker / GetWorker / ListWorkers -> arn absent; CreateBudget / ListBudgets -> arn absent. Each response is otherwise a matching 200.
