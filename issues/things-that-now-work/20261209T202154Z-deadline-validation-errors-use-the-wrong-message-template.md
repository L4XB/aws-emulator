Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-farm-members-disassociate
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-farm-members-disassociate deadline-farm-members-list deadline-fleet-members-disassociate deadline-job-step-listing deadline-job-step-task-reads deadline-limit-listing-and-paging deadline-memberships-list-refused-for-an-unknown-identity-store deadline-queue-listing-pages-and-membership deadline-queue-members-list-empty-then-not-found-after-delete deadline-fleet-update-and-list
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|DisassociateMemberFromFarm|4xx->4xx|$.fieldList
Issue-Key: deadline|DisassociateMemberFromFarm|4xx->4xx|$.message
Issue-Key: deadline|DisassociateMemberFromFarm|4xx->4xx|$.reason
Issue-Key: deadline|ListFarmMembers|4xx->4xx|$.fieldList
Issue-Key: deadline|ListFarmMembers|4xx->4xx|$.message
Issue-Key: deadline|ListFarmMembers|4xx->4xx|$.reason
Issue-Key: deadline|DisassociateMemberFromFleet|4xx->4xx|$.fieldList
Issue-Key: deadline|DisassociateMemberFromFleet|4xx->4xx|$.message
Issue-Key: deadline|DisassociateMemberFromFleet|4xx->4xx|$.reason
Issue-Key: deadline|ListSteps|4xx->4xx|$.fieldList
Issue-Key: deadline|ListSteps|4xx->4xx|$.message
Issue-Key: deadline|ListSteps|4xx->4xx|$.reason
Issue-Key: deadline|GetTask|4xx->4xx|$.fieldList
Issue-Key: deadline|GetTask|4xx->4xx|$.reason
Issue-Key: deadline|ListLimits|4xx->4xx|$.fieldList
Issue-Key: deadline|ListLimits|4xx->4xx|$.message
Issue-Key: deadline|ListLimits|4xx->4xx|$.reason
Issue-Key: deadline|ListMemberships|4xx->4xx|$.fieldList
Issue-Key: deadline|ListMemberships|4xx->4xx|$.message
Issue-Key: deadline|ListMemberships|4xx->4xx|$.reason
Issue-Key: deadline|ListQueues|4xx->4xx|$.fieldList
Issue-Key: deadline|ListQueues|4xx->4xx|$.message
Issue-Key: deadline|ListQueues|4xx->4xx|$.reason
Issue-Key: deadline|ListQueueMembers|4xx->4xx|$.fieldList
Issue-Key: deadline|ListQueueMembers|4xx->4xx|$.message
Issue-Key: deadline|ListQueueMembers|4xx->4xx|$.reason
Issue-Key: deadline|UpdateFleet|4xx->4xx|$.fieldList[*]
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline validation errors use the wrong message template and omit reason/fieldList

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateMemberFromFarm

## Description
The emulator's ValidationException body is built from a generic EC2/Query-style validation template instead of Deadline Cloud's. Every cause below is the SAME defect surfacing on a different operation, but each is a separate failing cluster and all ten must be closed.

SHARED REQUIREMENT (applies to causes 1-9)
AWS: Smithy com.amazonaws.deadline#ValidationException (httpError 400) declares message (required), reason (required, enum ValidationExceptionReason) and fieldList (list of ValidationExceptionField{name,message}). For a member that fails a modeled constraint Deadline answers HTTP 400, x-amzn-errortype ValidationException, with
  reason = "FIELD_VALIDATION_FAILED",
  fieldList = [{"name": "<memberName>", "message": "<detail>"}] - one entry per failing member, and
  message = "Total <N> validation error found\n <memberName>\n <detail>".
Fixed text: "Total ", " validation error found", then a newline + single space before the member name and again before the detail. The per-member <detail> is the constraint's own phrasing: "ensure this value is less than or equal to <max>" for a @range max, "ensure this value is greater than or equal to <min>" for a @range min, and "string does not match regex \"<pattern>\"" for a @pattern. <N>, <memberName>, <max>/<min> and <pattern> are taken from the request and from the model - never literal values from one run.
Emulator: answers 400 but with the generic single-line message "1 validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>" (or "... must satisfy regular expression pattern: <pattern>"), and with NO reason and NO fieldList member at all.
Why: reason is a required member of the modeled error, so an SDK that deserializes ValidationException gets a null in a non-optional field; clients that branch on reason == FIELD_VALIDATION_FAILED or that read fieldList to point the user at the offending input see nothing, and the message text does not match what Deadline documents, so message-matching clients break.
Fix: the deadline ValidationException serializer / the shared field-validation rejection path that all these handlers call - it must emit Deadline's three-member envelope (message, reason, fieldList) and Deadline's message template, not the generic one.

Cause 1 of 10: DisassociateMemberFromFarm, principalId fails its @pattern. Detail must be 'string does not match regex "^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$"'. Traces: deadline-farm-members-disassociate#task#4.

Cause 2 of 10: ListFarmMembers, maxResults above its @range max 100. Detail must be 'ensure this value is less than or equal to 100'. Traces: deadline-farm-members-list#task#3. (The open issue 20261209T111752Z-deadline-listfarmmembers-stub.md covers the UNIMPLEMENTED success path of ListFarmMembers; it does not carry this step's replay key, so the error envelope is filed here.)

Cause 3 of 10: DisassociateMemberFromFleet, principalId @pattern, same detail as cause 1. Traces: deadline-fleet-members-disassociate#task#9.

Cause 4 of 10: ListSteps, maxResults below its @range min 1. Detail must be 'ensure this value is greater than or equal to 1'. Traces: deadline-job-step-listing#task#7.

Cause 5 of 10: GetTask, taskId fails its @pattern. The emulator's message happens to match here, but reason and fieldList are still absent; fieldList must be [{"name": "taskId", "message": "string does not match regex \"^task-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$\""}]. Traces: deadline-job-step-task-reads#task#12.

Cause 6 of 10: ListLimits, maxResults above max 100. Traces: deadline-limit-listing-and-paging#task#7.

Cause 7 of 10: ListMemberships, maxResults above max 100. Traces: deadline-memberships-list-refused-for-an-unknown-identity-store#task#4.

Cause 8 of 10: ListQueues, maxResults below min 1. Traces: deadline-queue-listing-pages-and-membership#task#10. (The open ListQueues stub issue 20261209T111752Z-deadline-listqueues-stub.md does not carry this step's key.)

Cause 9 of 10: ListQueueMembers, maxResults below min 1. Traces: deadline-queue-members-list-empty-then-not-found-after-delete#task#5. (Likewise the open ListQueueMembers stub issue.)

Cause 10 of 10: UpdateFleet reports only ONE fieldList entry for a cross-member bound violation.
AWS: when minWorkerCount exceeds maxWorkerCount, Deadline answers 400 ValidationException whose fieldList carries an entry for EACH member implicated, including {"name": "maxWorkerCount", "message": "minWorkerCount (<min>) must be less than or equal to maxWorkerCount (<max>)"}. Fixed text: "minWorkerCount (", ") must be less than or equal to maxWorkerCount (", ")"; the two numbers come from the request.
Emulator: emits fieldList[0] only; fieldList[1] (the maxWorkerCount entry) is absent.
Why: a client that walks fieldList to highlight every bad input misses the second member, so the cross-field rule is invisible.
Fix: UpdateFleet's validation - the min/max cross-member check must append an entry for both members.
Traces: deadline-fleet-update-and-list#task#7.

## Evidence
Cause 1 - deadline-farm-members-disassociate#task#4 (DisassociateMemberFromFarm, 400 vs 400):
  expected message 'Total 1 validation error found\n principalId\n string does not match regex "^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$"', reason 'FIELD_VALIDATION_FAILED', fieldList [{'name': 'principalId', 'message': 'string does not match regex "..."'}]
  actual   message "1 validation error detected: Value 'not-a-principal-id' at 'principalId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([0-9a-f]{10}-|)...$", reason missing, fieldList missing

Causes 2/6/7 - maxResults above 100 (ListFarmMembers, ListLimits, ListMemberships):
  expected message 'Total 1 validation error found\n maxResults\n ensure this value is less than or equal to 100', reason 'FIELD_VALIDATION_FAILED', fieldList [{'name': 'maxResults', 'message': 'ensure this value is less than or equal to 100'}]
  actual   message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", reason missing, fieldList missing

Causes 4/8/9 - maxResults below 1 (ListSteps, ListQueues, ListQueueMembers):
  expected message 'Total 1 validation error found\n maxResults\n ensure this value is greater than or equal to 1', reason 'FIELD_VALIDATION_FAILED', fieldList [{'name': 'maxResults', 'message': 'ensure this value is greater than or equal to 1'}]
  actual   message "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", reason missing, fieldList missing

Cause 3 - deadline-fleet-members-disassociate#task#9: identical to cause 1 for principalId on DisassociateMemberFromFleet.

Cause 5 - deadline-job-step-task-reads#task#12 (GetTask, 400 vs 400): reason missing (expected 'FIELD_VALIDATION_FAILED'), fieldList missing (expected [{'name': 'taskId', 'message': 'string does not match regex "^task-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$"'}]).

Cause 10 - deadline-fleet-update-and-list#task#7 (UpdateFleet, 400 vs 400): $.fieldList[1] missing - expected {'name': 'maxWorkerCount', 'message': 'minWorkerCount (3) must be less than or equal to maxWorkerCount (2)'}, got None.

## Steps to Reproduce
Boot the emulator and replay the listed wire fixtures.
Cause 1: CreateFarm, then DisassociateMemberFromFarm with principalId='not-a-principal-id' -> inspect the 400 body for reason and fieldList.
Causes 2/6/7: CreateFarm (plus a limit for ListLimits), then call ListFarmMembers / ListLimits / ListMemberships with maxResults=101.
Causes 4/8/9: call ListSteps / ListQueues / ListQueueMembers with maxResults=0.
Cause 5: GetTask with taskId='not-a-task-id'.
Cause 10: CreateFleet with minWorkerCount=0/maxWorkerCount=2, then UpdateFleet with minWorkerCount=3 (maxWorkerCount stays 2) and read fieldList - only one entry is returned.
