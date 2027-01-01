Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectcases.batch-comment-duplicate-case-rejected connectcases.batch-update-case-duplicate-case-ids-rejected connectcases.batch-update-case-partial-failure-updates-existing-cases connectcases.merge-case-into-itself-rejected
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases.batch-comment-duplicate-case-rejected|run#14|AssertionError|assert message == f"Duplicate caseId found: {first}.", (
Issue-Key: connectcases.batch-update-case-duplicate-case-ids-rejected|run#18|AssertionError|assert got == ("ValidationException", f"Request can not contain duplicate case IDs. Duplicate: {refused}"), (
Issue-Key: connectcases.batch-update-case-partial-failure-updates-existing-cases|run#21|AssertionError|assert got == ("CASE_NOT_FOUND", "The case could not be found"), (
Issue-Key: connectcases.merge-case-into-itself-rejected|run#15|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connectcases: batch/merge refusal and per-entry error messages use emulator wording instead of AWS's (4 causes)

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCreateRelatedItem, BatchUpdateCase, StartMergeCases

## Description
Four net-new root causes in the Amazon Connect Cases emulator, all in the message text of a refusal or of a per-entry batch error. In each case the HTTP status and the error code are right and only the message diverges, so clients that match on AWS's documented wording (or surface it to an operator) get text no AWS region ever produces. The emulator's duplicate-id wording in Cause 1 and Cause 2 looks like one shared generic uniqueness-validator message, but AWS words the two operations differently, so each operation needs its own template; they are counted as two causes because two distinct message templates must be produced.

Cause 1 of 4 — BatchCreateRelatedItem: duplicate caseId refusal message.
AWS: Smithy: BatchCreateRelatedItem.cases -> BatchCreateRelatedItemIdentifierList @length min 1 max 100, required; modeled error ValidationException (client, httpError 400). A batch naming the same case twice is refused whole with HTTP 400 ValidationException and the message `Duplicate caseId found: <caseId>.` — fixed text `Duplicate caseId found: ` and a trailing `.`, with <caseId> the duplicated case id taken from the request's cases[].caseIdentifier.caseId. Recorded behavior confirms the whole batch is refused and nothing is attached.
Emulator: refuses with ValidationException (code correct) but the message `cases addresses more than one entry to the cases: <caseId>`.
Why: a client or operator matching AWS's documented duplicate-caseId text does not recognise the refusal; the emulator's text also names the member twice and does not read as any AWS validation message.
Fix: the BatchCreateRelatedItem handler's request validation (the duplicate-caseIdentifier check) must emit the operation-specific message template rather than a generic uniqueness message.
Traces: connectcases.batch-comment-duplicate-case-rejected.

Cause 2 of 4 — BatchUpdateCase: duplicate case-id refusal message.
AWS: Smithy: BatchUpdateCase.cases -> BatchUpdateCaseIdentifierList @length min 1 max 100, required; modeled error ValidationException (client, httpError 400). A batch naming one case twice is refused with HTTP 400 ValidationException and the message `Request can not contain duplicate case IDs. Duplicate: <caseId>` — fixed text `Request can not contain duplicate case IDs. Duplicate: ` (note: no trailing period) with <caseId> the duplicated case id from the request.
Emulator: ValidationException with the message `cases addresses more than one entry to the cases: <caseId>` — the same generic text as Cause 1, so the two operations are indistinguishable even though AWS words them differently.
Why: a client cannot distinguish the BatchUpdateCase duplicate-id refusal from any other uniqueness refusal, and no AWS-worded match succeeds.
Fix: the BatchUpdateCase handler's validation of the cases list must emit this operation's own duplicate-case-ID message.
Traces: connectcases.batch-update-case-duplicate-case-ids-rejected.

Cause 3 of 4 — BatchUpdateCase: per-entry CASE_NOT_FOUND message in failedCases.
AWS: Smithy: BatchUpdateCase output member failedCases -> BatchUpdateCaseErrorEntryList, required. A batch that names a case that does not exist alongside existing cases succeeds (HTTP 200), updates the existing cases, and reports the missing one as a failedCases entry whose errorCode is `CASE_NOT_FOUND` and whose message is `The case could not be found` — the whole string is fixed text, with no interpolated id.
Emulator: produces the right errorCode `CASE_NOT_FOUND` but the message `No case exists with the specified case ID.`
Why: a client that branches on, logs or surfaces the per-entry message for a partially-failed batch sees text AWS never returns; only the errorCode is usable.
Fix: the BatchUpdateCase handler's failedCases entry construction (the per-entry error serializer / message table) must carry AWS's fixed CASE_NOT_FOUND text.
Traces: connectcases.batch-update-case-partial-failure-updates-existing-cases.

Cause 4 of 4 — StartMergeCases: merging a case into itself.
AWS: Smithy: StartMergeCases.caseId (httpLabel, required) and secondaryCaseIds -> CaseIdList @length min 1 max 1, required; modeled error ValidationException (client, httpError 400). Naming the same case as both the primary caseId and the single secondaryCaseIds element is refused with HTTP 400 ValidationException and the message `Primary case ID and secondary case ID must be different.` — the entire string is fixed text, with no case id interpolated.
Emulator: ValidationException (code correct) with the message `The primary case and the secondary case of a merge must be different cases, but both are '<caseId>'.` — emulator-authored prose that additionally interpolates the case id AWS does not include.
Why: a client matching AWS's fixed self-merge text fails to classify the refusal, and the extra interpolated id makes the message non-constant across runs where AWS's is constant.
Fix: the StartMergeCases handler's validation of secondaryCaseIds against caseId must emit AWS's fixed message.
Traces: connectcases.merge-case-into-itself-rejected.

## Evidence
Cause 1 — connectcases.batch-comment-duplicate-case-rejected
  expected: ('ValidationException', 'Duplicate caseId found: <caseId>.')
  actual:   ('ValidationException', 'cases addresses more than one entry to the cases: efd3c8a9-12a8-49e1-aec2-3f4155cdb3d7')
  (the UUID is this run's case id, a value from the request — only the fixed text 'Duplicate caseId found: ' + '.' is the requirement)

Cause 2 — connectcases.batch-update-case-duplicate-case-ids-rejected
  expected: ('ValidationException', 'Request can not contain duplicate case IDs. Duplicate: <caseId>')
  actual:   ('ValidationException', 'cases addresses more than one entry to the cases: 720de5c5-f778-46c2-b85c-46c620088140')

Cause 3 — connectcases.batch-update-case-partial-failure-updates-existing-cases
  expected: ('CASE_NOT_FOUND', 'The case could not be found')
  actual:   ('CASE_NOT_FOUND', 'No case exists with the specified case ID.')
  (errorCode matches; the failedCases entry message does not. AWS's message carries no variable part.)

Cause 4 — connectcases.merge-case-into-itself-rejected
  expected: ('ValidationException', 'Primary case ID and secondary case ID must be different.')
  actual:   ('ValidationException', "The primary case and the secondary case of a merge must be different cases, but both are 'b82ee8eb-34e0-478c-989d-89399cfba9b8'.")
  (the UUID is this run's case id; AWS's message interpolates nothing)

## Steps to Reproduce
Common setup for every cause: CreateDomain, poll GetDomain until domainStatus is 'Active', CreateTemplate(status='Active'), then CreateCase twice to obtain two distinct case ids (first, second).

Cause 1: call BatchCreateRelatedItem(domainId, cases=[{caseIdentifier:{caseId:first}},{caseIdentifier:{caseId:first}}], content={comment:{body:'...',contentType:'Text/Plain'}}). Observe the ValidationException message.

Cause 2: call BatchUpdateCase(domainId, cases naming `first` twice, fields=[...]). Observe the ValidationException message.

Cause 3: call BatchUpdateCase(domainId, cases=[{caseIdentifier:{caseId:first}},{caseIdentifier:{caseId:<a random UUID that is not a case>}}], fields=[...]). The call returns HTTP 200; inspect failedCases[0].errorCode and failedCases[0].message.

Cause 4: call StartMergeCases(domainId, caseId=first, secondaryCaseIds=[first]). Observe the ValidationException message.
