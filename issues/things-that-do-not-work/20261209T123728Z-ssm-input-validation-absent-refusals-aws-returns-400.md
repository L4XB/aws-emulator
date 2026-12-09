Issue-Source: trace-sweep-divergence
Issue-Trace: maintenance-window-task-client-token-reuse-with-changed-priority
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: maintenance-window-task-client-token-reuse-with-changed-priority ssm-association-batch-document-parameter-missing-or-undeclared-refused ssm-association-batch-rate-below-thirty-minutes-refused ssm-association-batch-target-maps-beside-rate-control-targets-refused ssm-association-batch-unknown-document-version-refused ssm-association-execution-targets-unissued-next-token-refused ssm-automation-executions-filter-key-refused ssm-automation-step-filter-values-and-parent-iteration-key ssm-change-calendar-default-closed-weekly-recurrence ssm-command-invocation-filter-keys-accepted-and-refused ssm-create-association-output-bucket-must-exist ssm-create-association-reserved-aws-tag-prefix ssm-create-association-schedule-below-half-hour-and-unsupported-forms
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|RegisterTaskWithMaintenanceWindow|4xx->2xx|$.__type
Issue-Key: ssm|RegisterTaskWithMaintenanceWindow|4xx->2xx|status
Issue-Key: ssm|CreateAssociationBatch|4xx->2xx|$.Message
Issue-Key: ssm|CreateAssociationBatch|4xx->2xx|$.__type
Issue-Key: ssm|CreateAssociationBatch|4xx->2xx|status
Issue-Key: ssm|ListAssociations|2xx->2xx|$.Associations[*]
Issue-Key: ssm|DescribeAssociationExecutionTargets|4xx->2xx|$.__type
Issue-Key: ssm|DescribeAssociationExecutionTargets|4xx->2xx|status
Issue-Key: ssm|DescribeAutomationExecutions|4xx->2xx|$.Message
Issue-Key: ssm|DescribeAutomationExecutions|4xx->2xx|$.__type
Issue-Key: ssm|DescribeAutomationExecutions|4xx->2xx|status
Issue-Key: ssm|DescribeAutomationStepExecutions|4xx->2xx|$.Message
Issue-Key: ssm|DescribeAutomationStepExecutions|4xx->2xx|$.__type
Issue-Key: ssm|DescribeAutomationStepExecutions|4xx->2xx|status
Issue-Key: ssm|CreateDocument|4xx->2xx|$.Message
Issue-Key: ssm|CreateDocument|4xx->2xx|$.__type
Issue-Key: ssm|CreateDocument|4xx->2xx|status
Issue-Key: ssm|ListCommandInvocations|4xx->2xx|$.__type
Issue-Key: ssm|ListCommandInvocations|4xx->2xx|$.message
Issue-Key: ssm|ListCommandInvocations|4xx->2xx|status
Issue-Key: ssm|CreateAssociation|4xx->2xx|$.__type
Issue-Key: ssm|CreateAssociation|4xx->2xx|status
Issue-Key: ssm|CreateAssociation|4xx->2xx|$.Message
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM input validation absent: refusals AWS returns 400 for are accepted with 200

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssociation

## Description
Ten net-new causes, all the same shape of defect: an SSM request AWS refuses with HTTP 400 and a modeled error code is instead served 200 (and, where it mutates state, the resource is created). Each cause is independent validation that must be added.

Cause 1 of 10: RegisterTaskWithMaintenanceWindow does not enforce ClientToken idempotency.
AWS: Smithy: RegisterTaskWithMaintenanceWindow.ClientToken is @idempotencyToken (length 1-64) and the operation models IdempotentParameterMismatch (client error, httpError 400). Replaying a token with different request parameters (here a changed Priority) is refused HTTP 400 with "__type": "IdempotentParameterMismatch".
Emulator: HTTP 200 with a fresh WindowTaskId; no __type member at all.
Why: a client that retries a registration after editing the task gets a second/altered task registered instead of the mismatch refusal, so maintenance windows silently gain duplicate tasks.
Fix: the RegisterTaskWithMaintenanceWindow handler's idempotency check - the stored request fingerprint for a ClientToken must be compared before registering.
Traces: maintenance-window-task-client-token-reuse-with-changed-priority#task#5

Cause 2 of 10: CreateAssociationBatch performs no per-entry validation.
AWS: Smithy: CreateAssociationBatch models InvalidParameters, InvalidDocumentVersion, InvalidSchedule and InvalidTargetMaps (all client, httpError 400). The recording shows HTTP 400 with "__type": "InvalidParameters" and Message 'Parameter "<name>" requires a value.' - the fixed text is 'Parameter "' + the declared document parameter left without a value + '" requires a value.' (the recording's value is the document's own "greeting" parameter). The same cluster covers entries carrying an undeclared parameter, a rate schedule below the 30-minute minimum, TargetMaps beside rate-control Targets, and an unknown DocumentVersion - each refused 400.
Emulator: HTTP 200, the entry is reported under Successful and no __type/Message is emitted.
Why: a client batching bad entries believes every association was created; the failure never surfaces in the Failed list.
Fix: CreateAssociationBatch validation (per-entry document-parameter, schedule, target-map and document-version checks before any entry is persisted).
Traces: ssm-association-batch-document-parameter-missing-or-undeclared-refused#task#2 (cluster also covers that fixture's task#3, ssm-association-batch-rate-below-thirty-minutes-refused#task#2, ssm-association-batch-target-maps-beside-rate-control-targets-refused#task#3, ssm-association-batch-unknown-document-version-refused#task#2)

Cause 3 of 10: an association AWS refused is still listed by ListAssociations.
AWS: recorded behavior only - after CreateAssociationBatch refuses an entry whose ScheduleExpression is below the 30-minute minimum, ListAssociations returns no association for that document.
Emulator: HTTP 200 carrying an Associations entry for the refused name, with the sub-minimum ScheduleExpression and Overview Status Pending / DetailedStatus Creating.
Why: the refusal is not just unreported, it leaves a live association that will keep scheduling; a client enumerating associations sees a resource AWS never created.
Fix: association state - entries that fail batch validation must not be written (same validation gap as Cause 2, but this cause is the state leak it leaves behind and must be re-checked on the read path).
Traces: ssm-association-batch-rate-below-thirty-minutes-refused#task#3

Cause 4 of 10: DescribeAssociationExecutionTargets accepts a NextToken the service never issued.
AWS: SSM models InvalidNextToken as the client error (httpError 400) for a pagination token the service did not issue; the recording shows HTTP 400 with "__type": "InvalidNextToken".
Emulator: HTTP 200 with a page of results, no __type.
Why: a forged or stale token is silently honoured, so a client cannot distinguish a valid continuation from a corrupted one and pagination bugs stay invisible.
Fix: the operation's NextToken validation (tokens must be verified against the issued-token set before the page is served).
Traces: ssm-association-execution-targets-unissued-next-token-refused#task#3

Cause 5 of 10: DescribeAutomationExecutions accepts duplicate filter keys.
AWS: the recording shows HTTP 400, "__type": "InvalidFilterKey", Message 'Cannot specify duplicate filter keys for DocumentNamePrefix' - fixed text 'Cannot specify duplicate filter keys for ' + the repeated filter key from the request.
Emulator: HTTP 200 with a result list.
Why: a client sending a contradictory filter set gets an arbitrary interpretation instead of a refusal.
Fix: DescribeAutomationExecutions filter validation.
Traces: ssm-automation-executions-filter-key-refused#task#2

Cause 6 of 10: DescribeAutomationStepExecutions accepts ParentStepIteration without ParentStepExecutionId.
AWS: Smithy: DescribeAutomationStepExecutions models InvalidFilterKey and InvalidFilterValue (client, httpError 400). Recorded: HTTP 400, "__type": "InvalidFilterKey", Message 'The ParentStepExecutionId filter must be provided when the ParentStepIteration filter is present.' (entirely fixed text).
Emulator: HTTP 200.
Why: the dependent-filter rule is unenforced, so a client's malformed step query returns unfiltered data.
Fix: DescribeAutomationStepExecutions filter validation (cross-filter precondition).
Traces: ssm-automation-step-filter-values-and-parent-iteration-key#task#8

Cause 7 of 10: CreateDocument accepts malformed document content.
AWS: Smithy: CreateDocument models InvalidDocumentContent (client, httpError 400). Recorded: HTTP 400, "__type": "InvalidDocumentContent", Message 'Error at line 2:Unexpected end of file' - fixed form 'Error at line <line>:' + the content parser's complaint, with the line taken from the submitted content.
Emulator: HTTP 200, the unparsable document is created.
Why: a truncated/invalid Change Calendar or Command document is stored and can later be referenced, so the failure surfaces far from its cause.
Fix: CreateDocument content validation (parse the content for the declared DocumentFormat before storing).
Traces: ssm-change-calendar-default-closed-weekly-recurrence#task#9

Cause 8 of 10: ListCommandInvocations accepts InstanceId as both argument and filter.
AWS: recorded HTTP 400 with "__type": "ValidationException" and message (lower-case member) 'Cannot provide InstanceId as both argument and filter' - entirely fixed text.
Emulator: HTTP 200 with invocations.
Why: the mutually exclusive request forms are not policed, so a client gets results for a request AWS rejects.
Fix: ListCommandInvocations request validation.
Traces: ssm-command-invocation-filter-keys-accepted-and-refused#task#2 (cluster also covers task#3)

Cause 9 of 10: CreateAssociation does not check that the OutputLocation bucket exists.
AWS: Smithy: CreateAssociation models InvalidOutputLocation (client, httpError 400). Recorded: HTTP 400 with "__type": "InvalidOutputLocation" when the S3 bucket named in OutputLocation.S3Location does not exist.
Emulator: HTTP 200, association created with the unusable output location.
Why: association output silently goes nowhere; the misconfiguration is only discovered after executions start.
Fix: CreateAssociation validation (resolve OutputLocation against S3 state before creating).
Traces: ssm-create-association-output-bucket-must-exist#task#3

Cause 10 of 10: CreateAssociation accepts reserved aws:-prefixed tags and unsupported schedule forms.
AWS: Smithy: CreateAssociation models InvalidTag and InvalidSchedule (client, httpError 400). Recorded for a tag whose key uses the reserved aws: prefix: HTTP 400, "__type": "InvalidTag", Message 'Caller is an end user and not allowed to mutate system tags' (entirely fixed text). The same cluster covers schedule expressions below the half-hour minimum and unsupported schedule forms, likewise refused 400.
Emulator: HTTP 200, association created with the system tag / rejected schedule.
Why: a caller can mint system tags and sub-minimum schedules that AWS would never accept, so tag-based policy and schedule limits diverge from production.
Fix: CreateAssociation validation (tag-key prefix rule and schedule-expression grammar/minimum).
Traces: ssm-create-association-reserved-aws-tag-prefix#task#2 (cluster also covers ssm-create-association-schedule-below-half-hour-and-unsupported-forms#task#2 and #task#3)

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (score 94.4%, 117 mismatched steps). Expected vs actual per cause:
1. RegisterTaskWithMaintenanceWindow: expected 400 / __type IdempotentParameterMismatch; actual 200, __type missing.
2. CreateAssociationBatch: expected 400 / __type InvalidParameters / Message 'Parameter "greeting" requires a value.'; actual 200, both members missing (5 steps in cluster).
3. ListAssociations: expected no Associations entry; actual 200 with {'Name': '<doc>', 'ScheduleExpression': 'rate(29 minutes)', 'Overview': {'Status': 'Pending', 'DetailedStatus': 'Creating'}}.
4. DescribeAssociationExecutionTargets: expected 400 / __type InvalidNextToken; actual 200.
5. DescribeAutomationExecutions: expected 400 / InvalidFilterKey / 'Cannot specify duplicate filter keys for DocumentNamePrefix'; actual 200.
6. DescribeAutomationStepExecutions: expected 400 / InvalidFilterKey / 'The ParentStepExecutionId filter must be provided when the ParentStepIteration filter is present.'; actual 200.
7. CreateDocument: expected 400 / InvalidDocumentContent / 'Error at line 2:Unexpected end of file'; actual 200.
8. ListCommandInvocations: expected 400 / ValidationException / 'Cannot provide InstanceId as both argument and filter'; actual 200 (2 steps).
9. CreateAssociation: expected 400 / InvalidOutputLocation; actual 200.
10. CreateAssociation: expected 400 / InvalidTag / 'Caller is an end user and not allowed to mutate system tags'; actual 200 (3 steps).

## Steps to Reproduce
Replay the wire corpus (replay_wire_corpus) and inspect the listed fixture steps: maintenance-window-task-client-token-reuse-with-changed-priority#task#5, ssm-association-batch-document-parameter-missing-or-undeclared-refused#task#2, ssm-association-batch-rate-below-thirty-minutes-refused#task#3, ssm-association-execution-targets-unissued-next-token-refused#task#3, ssm-automation-executions-filter-key-refused#task#2, ssm-automation-step-filter-values-and-parent-iteration-key#task#8, ssm-change-calendar-default-closed-weekly-recurrence#task#9, ssm-command-invocation-filter-keys-accepted-and-refused#task#2, ssm-create-association-output-bucket-must-exist#task#3, ssm-create-association-reserved-aws-tag-prefix#task#2. Each step sends a request AWS refuses 400 and the emulator answers 200.
