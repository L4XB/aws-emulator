Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.send-command-rejects-nonexistent-instance ssm.send-command-repeated-instance-id-rejected ssm.send-command-notification-arn-of-another-service-rejected ssm.send-command-notification-config-without-topic-rejected ssm.deploy-ssm-document-via-cloudformation-then-send-command ssm.describe-automation-executions-status-filter-naming-no-status-matches-nothing ssm.automation-step-status-filter-with-unknown-status-matches-no-step ssm.automation-execution-listing-with-unparseable-start-time-rejected ssm.automation-step-listing-with-two-start-time-after-values-rejected ssm.get-parameters-by-path-empty-segment-rejected ssm.ops-item-dedup-string-change-on-update-rejected ssm.ops-item-dedup-key-delete-on-update-rejected ssm.ops-item-dedup-string-holds-while-open-and-releases-once-resolved ssm.lambda-task-client-context-not-base64-rejected ssm.runbook-step-max-attempts-below-one-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.send-command-rejects-nonexistent-instance|run#9|AssertionError|assert message == "Instances not in a valid state for account", message
Issue-Key: ssm.send-command-repeated-instance-id-rejected|run#8|AssertionError|assert once == ("InvalidInstanceId", "Instances not in a valid state for account"), (
Issue-Key: ssm.send-command-notification-arn-of-another-service-rejected|run#7|AssertionError|assert control == ("InvalidInstanceId", "Instances not in a valid state for account"), (
Issue-Key: ssm.send-command-notification-config-without-topic-rejected|run#8|AssertionError|assert with_topic == absent_instance, (
Issue-Key: ssm.deploy-ssm-document-via-cloudformation-then-send-command|run#19|AssertionError|assert real_doc_message == "Instances not in a valid state for account", real_doc_message
Issue-Key: ssm|DescribeAutomationExecutions|InvalidFilterValue
Issue-Key: ssm|DescribeAutomationStepExecutions|InvalidFilterValue
Issue-Key: ssm.automation-execution-listing-with-unparseable-start-time-rejected|run#17|AssertionError|assert got == (
Issue-Key: ssm.automation-step-listing-with-two-start-time-after-values-rejected|_refused_with#13|AssertionError|raise AssertionError(f"the listing was expected to be refused, yet it answered {accepted!r}")
Issue-Key: ssm.get-parameters-by-path-empty-segment-rejected|_failure#13|AssertionError|raise AssertionError(f"the request was accepted with {reply!r}")
Issue-Key: ssm.ops-item-dedup-string-change-on-update-rejected|_error#7|AssertionError|raise AssertionError(f"expected the update to be refused, but it succeeded: {result!r}")
Issue-Key: ssm.ops-item-dedup-key-delete-on-update-rejected|_error#6|AssertionError|raise AssertionError(f"expected the update to be refused, but it succeeded: {result!r}")
Issue-Key: ssm.ops-item-dedup-string-holds-while-open-and-releases-once-resolved|run#8|AssertionError|assert (error["Code"], stated) == (
Issue-Key: ssm.lambda-task-client-context-not-base64-rejected|_refusal#6|AssertionError|raise AssertionError("the registration was accepted; it should have been refused")
Issue-Key: ssm.runbook-step-max-attempts-below-one-rejected|_refused#10|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# SSM: 10 net-new divergences — SendCommand refusal wording, automation executions stuck Pending, automation filter validation, Parameter Store path grammar, OpsItem dedup immutability

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Cause 2 of 10 ("a started Automation execution never leaves Pending") was SPLIT OUT of this
> report, with its five replay keys and trace ids, into
> `issues/things-that-do-not-work/20261218T090000Z-ssm-automation-five-behavioural-checks-still-report-a-started-execution-pending.md`:
> it is not fixed, so it is not recorded here as working. Causes 1 and 3 to 10 are fixed and
> their keys pass._

## Operation
SendCommand

## Description
Ten net-new root causes found replaying the behavioral suite against the emulator's SSM surface. Each cause is numbered and carries its own failing check ids.

Cause 1 of 10: SendCommand's InvalidInstanceId refusal message is not AWS's fixed text.
AWS: recorded behavior only (the Smithy model types InvalidInstanceId only as a client error, it does not carry the message). Every recording of SendCommand naming an instance that is not a managed node answers HTTP 400, code InvalidInstanceId, message exactly "Instances not in a valid state for account" — the whole message is fixed text with NO variable part: no instance-id list, no account id.
Emulator: answers InvalidInstanceId with "Instances [[<instance-id>]] not in a valid state for account <account-id>", i.e. it interpolates the requested ids and the caller's account into the message.
Why: a client that matches or displays the refusal reason (SDK retries, CLI error parsing, scripted negative paths) sees a message AWS never emits, and any equality test on the documented wording fails. The same wrong message also leaks the request's instance ids and the account id.
Fix: the SendCommand handler's instance-resolution refusal path — build the InvalidInstanceId error with the fixed message and no interpolated values.
Traces: ssm.send-command-rejects-nonexistent-instance, ssm.send-command-repeated-instance-id-rejected, ssm.send-command-notification-arn-of-another-service-rejected, ssm.send-command-notification-config-without-topic-rejected, ssm.deploy-ssm-document-via-cloudformation-then-send-command. (The last three only reach the instance check after the notification checks pass, so they fail on the same message.)

Cause 2 of 10: a started Automation execution never leaves Pending. SPLIT OUT, NOT FIXED — see
the note above and `issues/things-that-do-not-work/20261218T090000Z-ssm-automation-five-behavioural-checks-still-report-a-started-execution-pending.md`,
which carries this cause's five replay keys and what has been established about the engine path
since.
AWS: recorded behavior only. StartAutomationExecution returns an execution that moves Pending -> InProgress -> a terminal status; a runbook whose only step is aws:sleep PT1S ends Success within seconds.
Emulator: GetAutomationExecution keeps reporting AutomationExecutionStatus 'Pending' until the check's deadline; no step is ever started.
Why: every caller that waits for an automation to finish (SDK waiters, CloudFormation/Quick Setup handlers, operator scripts) hangs forever and then times out. Note: open issue 20261213T034626Z-ssm-automation-a-started-execution-never-leaves-pending.md records this symptom for other checks; it does NOT carry the replay keys below, so they are filed here.
Fix: the Automation execution engine (the component that advances an execution's steps after StartAutomationExecution).
Traces: ssm.automation-api-step-typed-outputs-feed-the-next-step-and-the-run-outputs, ssm.automation-parameter-outside-its-character-bounds-rejected, ssm.automation-runs-the-requested-runbook-version-and-follows-the-default, ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound, ssm.automation-string-list-outside-its-item-bounds-rejected.

Cause 3 of 10: an ExecutionStatus / StepExecutionStatus filter value that names no status is refused instead of matching nothing.
AWS: recorded behavior only. DescribeAutomationExecutions with Filters [{Key: ExecutionStatus, Values: ['Finished']}] and DescribeAutomationStepExecutions with Filters [{Key: StepExecutionStatus, Values: ['Finished']}] both answer HTTP 200 with an empty list; the value is not validated against the status enum.
Emulator: answers HTTP 400 InvalidFilterValue "The following filter value is not valid: Finished. The ExecutionStatus filter key takes one of [Approved, Cancelled, ...]" (and the same shape for StepExecutionStatus).
Why: a caller that filters by a status string it composed (or by a status a newer API version added) gets a hard failure where AWS returns an empty page, so listing code that is correct against AWS crashes.
Fix: the Filters validation of the DescribeAutomationExecutions and DescribeAutomationStepExecutions handlers — drop the enum check on ExecutionStatus/StepExecutionStatus values and let a non-matching value simply match no row.
Traces: ssm.describe-automation-executions-status-filter-naming-no-status-matches-nothing, ssm.automation-step-status-filter-with-unknown-status-matches-no-step.

Cause 4 of 10: the InvalidFilterValue message for an unparseable StartTimeAfter is not AWS's wording.
AWS: recorded behavior only. DescribeAutomationExecutions with a StartTimeAfter value that is not an ISO 8601 instant answers HTTP 400 InvalidFilterValue with message "Fail to parse the StartTime filter value: <value>. Please use date time in format 2018-01-01T00:00:00Z" — fixed text apart from <value>, which is the rejected filter value from the request.
Emulator: same code, but message "The following filter value is not valid: <value>. The StartTimeAfter filter key takes a timestamp, for example 2024-07-07T00:00:00Z."
Why: callers that surface or match the refusal reason see text AWS never produces.
Fix: the StartTimeAfter parsing error in the DescribeAutomationExecutions handler's filter validation.
Traces: ssm.automation-execution-listing-with-unparseable-start-time-rejected.

Cause 5 of 10: two StartTimeAfter values in one DescribeAutomationStepExecutions filter are accepted.
AWS: recorded behavior only. A StartTimeAfter filter carrying two values is refused HTTP 400 InvalidFilterValue, message exactly "Cannot specify duplicate filter values for StartTimeAfter" (all fixed text).
Emulator: answers HTTP 200 and lists the run's steps as if one value had been given.
Why: a request AWS rejects silently succeeds, so a caller never learns its filter was ambiguous and reads results computed from a filter AWS would not honour.
Fix: the Filters validation of the DescribeAutomationStepExecutions handler (single-value constraint on StartTimeAfter).
Traces: ssm.automation-step-listing-with-two-start-time-after-values-rejected.

Cause 6 of 10: GetParametersByPath accepts a Path with an empty segment.
AWS: recorded behavior only. A Path containing two consecutive slashes (an empty segment, e.g. /top//tier) is refused HTTP 400 ValidationException with the fixed parameter-name-requirements message: "The parameter doesn't meet the parameter name requirements. The parameter name must begin with a forward slash \"/\". It can't be prefixed with \"aws\" or \"ssm\" (case-insensitive). It must use only letters, numbers, or the following symbols: . (period), - (hyphen), _ (underscore). Special characters are not allowed. All sub-paths, if specified, must use the forward slash symbol \"/\". Valid example: /get/parameters2-/by1./path0_." — the same refusal for Recursive=True.
Emulator: answers HTTP 200 with {"Parameters": []}, i.e. it reads the collapsed level and finds nothing.
Why: a caller that builds a path by concatenation gets a silent empty result instead of the validation error that tells it the path is malformed, so a bug in the caller is hidden and the caller concludes the hierarchy is empty.
Fix: the Path validation of the GetParametersByPath handler.
Traces: ssm.get-parameters-by-path-empty-segment-rejected.

Cause 7 of 10: an OpsItem's deduplication data is mutable.
AWS: recorded behavior only. UpdateOpsItem that changes /aws/dedup, or that lists /aws/dedup in OperationalDataToDelete, is refused HTTP 400 OpsItemInvalidParameterException with message "Dedup object in the Operational data cannot be updated." (fixed text; AWS appends its own " (Service: ...; Request ID: ...)" annotation), and the item keeps its original dedup string. Deleting any other operational-data key on the same item succeeds.
Emulator: both updates answer HTTP 200 and are applied.
Why: OpsCenter deduplication is defeated — an item's dedup string can be rewritten or removed, so a later CreateOpsItem that AWS would deduplicate creates a second item.
Fix: the UpdateOpsItem handler's operational-data validation (guard the reserved /aws/dedup key against update and delete).
Traces: ssm.ops-item-dedup-string-change-on-update-rejected, ssm.ops-item-dedup-key-delete-on-update-rejected.

Cause 8 of 10: the duplicate-OpsItem refusal neither names the existing item nor uses AWS's message.
AWS: recorded behavior only. CreateOpsItem carrying an open item's dedup string is refused HTTP 400 OpsItemAlreadyExistsException with message "OpsItem already exists., existing opsitem id: <opsItemId>" (fixed text plus the id of the open item from the emulator's own state), and the error response carries the OpsItemId member naming that item.
Emulator: refuses with OpsItemAlreadyExistsException but message "The OpsItem already exists." and no OpsItemId member in the response.
Why: a caller that handles the duplicate by acting on the existing item cannot find it — the id is in neither the message nor the response member, so the documented remediation path is unavailable.
Fix: the CreateOpsItem handler's deduplication refusal (message template and the OpsItemId member of the error shape).
Traces: ssm.ops-item-dedup-string-holds-while-open-and-releases-once-resolved.

Cause 9 of 10: RegisterTaskWithMaintenanceWindow accepts a LAMBDA ClientContext that is not base64.
AWS: recorded behavior only (Smithy: MaintenanceWindowLambdaParameters.ClientContext). A ClientContext that is not base64-encoded JSON is refused HTTP 400 ValidationException with message "The ClientContext parameter for Lambda must be valid base64-encoded JSON." (all fixed text) and no task is registered; the same task with base64-encoded JSON is stored and read back by GetMaintenanceWindowTask.
Emulator: the registration is accepted (HTTP 200) and the window then carries a task AWS would never have.
Why: an invalid client context is only discovered when the window opens and the Lambda invocation fails, instead of at registration time; a negative test asserting the refusal passes against AWS and fails here.
Fix: the RegisterTaskWithMaintenanceWindow handler's TaskInvocationParameters.Lambda validation.
Traces: ssm.lambda-task-client-context-not-base64-rejected.

Cause 10 of 10: CreateDocument accepts an Automation step whose maxAttempts is 0.
AWS: recorded behavior only. An Automation (schemaVersion 0.3) step with "maxAttempts": 0 is refused HTTP 400 InvalidDocumentContent with message '"maxAttempts" is not a positive integer in step detail.' followed by AWS's own " at Line: <n>" position suffix, and nothing is stored under that name (DescribeDocument then answers InvalidDocument "Document with name <name> does not exist."). maxAttempts 1 is accepted and reads back.
Emulator: CreateDocument answers HTTP 200 and stores the document.
Why: a runbook AWS rejects is accepted, so the divergence surfaces later as an execution that behaves differently from the real service, and the document name is consumed.
Fix: the Automation document content validation used by the CreateDocument handler.
Traces: ssm.runbook-step-max-attempts-below-one-rejected.

## Evidence
Cause 1 — expected ('InvalidInstanceId', 'Instances not in a valid state for account'); got ('InvalidInstanceId', 'Instances [[i-0123456789abcdef0]] not in a valid state for account 000000000000').
Cause 2 — AssertionError: execution still 'Pending' at the deadline (and "automation still 'Pending' after -0s").
Cause 3 — botocore.errorfactory.InvalidFilterValue: An error occurred (InvalidFilterValue) when calling the DescribeAutomationExecutions operation: The following filter value is not valid: Finished. The ExecutionStatus filter key takes one of [Approved, Cancelled, ...]; expected HTTP 200 with an empty AutomationExecutionMetadataList.
Cause 4 — got ('InvalidFilterValue', 'The following filter value is not valid: yesterday. The StartTimeAfter filter key takes a timestamp, for example 2024-07-07T00:00:00Z.'); expected ('InvalidFilterValue', 'Fail to parse the StartTime filter value: yesterday. Please use date time in format 2018-01-01T00:00:00Z').
Cause 5 — AssertionError: the listing was expected to be refused, yet it answered {'StepExecutions': [{'StepName': 'hold', ... 'StepStatus': 'Success'}], 'ResponseMetadata': {'HTTPStatusCode': 200}}.
Cause 6 — AssertionError: the request was accepted with {'Parameters': [], 'ResponseMetadata': {'HTTPStatusCode': 200}}.
Cause 7 — AssertionError: expected the update to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}} (both the dedup-string change and the dedup-key delete).
Cause 8 — AssertionError: the duplicate create was refused with {'Message': 'The OpsItem already exists.', 'Code': 'OpsItemAlreadyExistsException'}; expected ('OpsItemAlreadyExistsException', 'OpsItem already exists., existing opsitem id: <oi-id>') and response['OpsItemId'] == <oi-id>.
Cause 9 — AssertionError: the registration was accepted; it should have been refused with ('ValidationException', 'The ClientContext parameter for Lambda must be valid base64-encoded JSON.').
Cause 10 — AssertionError: expected the call to be refused, but it succeeded: {'DocumentDescription': {... 'DocumentType': 'Automation', 'SchemaVersion': '0.3' ...}, 'ResponseMetadata': {'HTTPStatusCode': 200}}; expected ('InvalidDocumentContent', '"maxAttempts" is not a positive integer in step detail.').

## Steps to Reproduce
Replay the behavioral suite (run_behavioral_suite) and re-run the checks listed in trace_ids. Minimal reproductions:
1. ssm.send_command(DocumentName='AWS-RunShellScript', InstanceIds=['i-0123456789abcdef0'], Parameters={'commands':['echo x']}) -> inspect Error.Message.
2. Create an Automation document whose only step is aws:sleep PT1S, StartAutomationExecution, then poll GetAutomationExecution.
3. ssm.describe_automation_executions(Filters=[{'Key':'ExecutionStatus','Values':['Finished']}]).
4. ssm.describe_automation_executions(Filters=[{'Key':'StartTimeAfter','Values':['yesterday']}]).
5. ssm.describe_automation_step_executions(AutomationExecutionId=<id>, Filters=[{'Key':'StartTimeAfter','Values':[t1,t2]}]).
6. ssm.put_parameter(Name='/top/tier/item',...); ssm.get_parameters_by_path(Path='/top//tier').
7. create_ops_item with OperationalData {'/aws/dedup': {...}}, then update_ops_item changing or deleting '/aws/dedup'.
8. create_ops_item twice with the same dedup string while the first is Open.
9. ssm.register_task_with_maintenance_window(..., TaskType='LAMBDA', TaskInvocationParameters={'Lambda': {'ClientContext': 'custom=refused'}}).
10. ssm.create_document(DocumentType='Automation', Content with mainSteps[0].maxAttempts = 0).
