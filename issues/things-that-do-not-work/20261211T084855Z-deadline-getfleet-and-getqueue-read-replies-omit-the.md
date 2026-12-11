Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-fleet-update-and-list
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-fleet-update-and-list deadline-service-managed-fleet-persistent-volume-listing deadline-queue-get-and-update
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetFleet|2xx->2xx|$.arn
Issue-Key: deadline|GetQueue|2xx->2xx|$.arn
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 61bc67fffe17c4bc6418242f087337193a7145dd

# deadline GetFleet and GetQueue read replies omit the arn member

> _Note: this issue was identified against the code base at commit `61bc67fffe17c4bc6418242f087337193a7145dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFleet

## Description
Deadline Cloud's single-resource read replies carry the resource's ARN; the emulator's GetFleet and GetQueue replies omit the member entirely. Two failing clusters, both must be closed.

SHARED REQUIREMENT
AWS: recorded behavior only. Smithy (model services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json): GetFleet -> GetFleetResponse and GetQueue -> GetQueueResponse, both HTTP GET with http code 200, declare fleetId/farmId/displayName/... and roleArn but do NOT declare an `arn` member; the recorded AWS responses nonetheless carry `arn` on both, at HTTP 200. Its value is the resource's hierarchical Deadline ARN, built as arn:<partition>:deadline:<region>:<accountId>:farm/<farmId>/fleet/<fleetId> for a fleet and arn:<partition>:deadline:<region>:<accountId>:farm/<farmId>/queue/<queueId> for a queue. The fixed parts of that template are the literal 'arn:' prefix, the 'deadline' service segment and the path segment names 'farm/', 'fleet/' and 'queue/'; partition, region, account id and the farm/fleet/queue ids are variable parts taken from the request path and the emulator's state. The recordings' us-west-2, 000000000000 and specific farm-/fleet-/queue- ids are one run's values filling that template, not requirements.
Emulator: both read replies return a matching HTTP 200 whose JSON body has no `arn` key at all (absent, not null), while every other asserted member matches.
Why: a client that tags a fleet or queue, shares it through RAM, builds an IAM policy statement for it, or records a CloudFormation physical id takes the ARN straight from the Get reply. Here it reads nothing, so read-then-act code cannot name the resource it just fetched and every ARN-consuming flow fails with a null identifier.
Fix: the shared Deadline ARN construction in the deadline resource state, plus the output assembly of the GetFleet and GetQueue handlers' serializers, which must emit that member like the create/list serializers are expected to.

Cause 1 of 2: GetFleet omits $.arn on a 200 fleet read. Traces: deadline-fleet-update-and-list#task#9 (same cluster also deadline-service-managed-fleet-persistent-volume-listing#task#6).
Cause 2 of 2: GetQueue omits $.arn on a 200 queue read. Traces: deadline-queue-get-and-update#task#3 (same cluster also deadline-queue-get-and-update#task#5 and #task#8).

Related but NOT covering: the open issue 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md files the same omission for CreateWorker/GetWorker/ListWorkers/CreateFarm/GetFarm/CreateFleet/ListFleets/CreateQueue/CreateBudget/ListBudgets and explicitly defers the GetFleet and GetQueue clusters to "their own issue"; neither of these two clusters carries its replay key, so they are filed here. Fixing the shared ARN emission is expected to close both.

## Evidence
Cause 1 - deadline-fleet-update-and-list#task#9 (GetFleet, expected 200, actual 200, verdict mismatch): $.arn missing - expected a fleet ARN of the form 'arn:<partition>:deadline:<region>:<account>:farm/<farmId>/fleet/<fleetId>' (the recording shows arn:aws:deadline:us-west-2:000000000000:farm/farm-c72c79244624ea072c6a03f6c15d0d65/fleet/fleet-cac5474ac72082d17d305ff5ff3405c9), got None. Cluster also covers deadline-service-managed-fleet-persistent-volume-listing#task#6 (affected_count 2).

Cause 2 - deadline-queue-get-and-update#task#3 (GetQueue, expected 200, actual 200, verdict mismatch): $.arn missing - expected a queue ARN of the form 'arn:<partition>:deadline:<region>:<account>:farm/<farmId>/queue/<queueId>' (the recording shows arn:aws:deadline:us-west-2:000000000000:farm/farm-d27c711ad9f85b0ac54f19cc662432b2/queue/queue-68c4249246a48ca92c6ad90bf86d1da3), got None. Cluster also covers deadline-queue-get-and-update#task#5 and #task#8 (affected_count 3).

In both clusters the HTTP status matched (200) and no error was returned; the only divergence is the absent `arn` key.

## Steps to Reproduce
Boot the emulator and replay the wire corpus simparity-wire-aws-v1.
Cause 1: replay deadline-fleet-update-and-list through step task#9 - CreateFarm, CreateFleet, then GET /2023-10-12/farms/{farmId}/fleets/{fleetId}; the 200 body has no `arn` key.
Cause 2: replay deadline-queue-get-and-update through step task#3 - CreateFarm, CreateQueue, then GET /2023-10-12/farms/{farmId}/queues/{queueId}; the 200 body has no `arn` key. Repeating the read after UpdateQueue (task#5, task#8) shows the same omission.
