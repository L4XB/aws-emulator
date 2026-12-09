Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.bulk-put-items-completed-run-lists-with-its-counts-and-items dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors dynamodb.bulk-put-items-wrong-key-type-record-rejected dynamodb.cancel-bulk-operation-in-terminal-state-is-refused dynamodb.cancel-bulk-put-items-reaches-cancelled dynamodb.delete-resource-policy-right-after-put-rejected dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses dynamodb.put-resource-policy-again-inside-settle-window-rejected dynamodb.second-put-resource-policy-inside-update-window-rejected dynamodb.resource-policy-delete-inside-its-update-block-rejected dynamodb.resource-policy-replaced-inside-its-update-block-rejected dynamodb.delete-table-with-pending-policy-update-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.bulk-put-items-completed-run-lists-with-its-counts-and-items|run#50|AssertionError|assert manifests == reports and len(manifests) == 1, (
Issue-Key: dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors|run#29|AssertionError|assert len(manifest_keys) == 1 and (
Issue-Key: dynamodb.bulk-put-items-wrong-key-type-record-rejected|run#29|AssertionError|assert len(manifests) == 1, f"{len(manifests)} completion manifests among {len(keys)} report objects"
Issue-Key: dynamodb.cancel-bulk-operation-in-terminal-state-is-refused|run#24|AssertionError|assert message == "Invalid Request: Operation already in terminal state: CANCELLED", (
Issue-Key: dynamodb.cancel-bulk-put-items-reaches-cancelled|run#24|AssertionError|assert settled.get("FailureCode") == "RequestCancelled", (
Issue-Key: dynamodb.delete-resource-policy-right-after-put-rejected|_error_of#9|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses|_refusal#9|AssertionError|raise AssertionError(f"the request was expected to be refused, yet it returned {answer!r}")
Issue-Key: dynamodb.put-resource-policy-again-inside-settle-window-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: dynamodb.second-put-resource-policy-inside-update-window-rejected|_rejection#12|AssertionError|raise AssertionError(f"the request should have been refused; it returned {out!r}")
Issue-Key: dynamodb.resource-policy-delete-inside-its-update-block-rejected|_refused_with#10|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: dynamodb.resource-policy-replaced-inside-its-update-block-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: dynamodb.delete-table-with-pending-policy-update-rejected|_code_and_message#13|AssertionError|raise AssertionError(f"the call was expected to fail but returned {answer!r}")
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# dynamodb: 4 net-new causes — bulk operations write no S3 output objects at all, the terminal-state cancel refusal is emulator-worded, a CANCELLED operation reports no FailureCode, and the resource-policy pending-update hold is not enforced

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBulkPutItems

## Description
THIS BUNDLE CONTAINS 4 CAUSES.

Four independent dynamodb defects found by the behavioral suite: three in the bulk-operations family (StartBulkPutItems / CancelBulkOperation / DescribeBulkOperation) and one in the resource-policy family. They share the service token `dynamodb` and are bundled for that reason only — each must be closed on its own. No open issue carries any of these twelve replay keys (list_existing_issues finds no issue mentioning bulk operations, and the resource-policy issues on file belong to signin, lambda and apigateway).

Cause 1 of 4: a bulk operation writes NOTHING under its OutputS3Configuration prefix — neither the completion manifest nor the error report.
AWS: Smithy (dynamodb-20120810) — StartBulkPutItems input requires InputS3Configuration and OutputS3Configuration; OutputS3Configuration requires `OutputType` (OutputTypeList) alongside S3Bucket, with an optional S3KeyPrefix (@length 0..1024). BulkOperationStatus doc: COMPLETED = "finished without parsing or validation errors"; COMPLETED_WITH_ERRORS = "couldn't process at least one input item because of a parsing or validation error. When you enable ERROR output, DynamoDB writes the details to the configured Amazon S3 output location." The recordings establish the object layout that output location has, for every run — error-free or not: exactly ONE completion manifest, whose key ends `/manifest-files.json` and lies under a path containing `/AWSDynamoDB/BulkOperation/<accountId>:<operationId>`, written as JSON Lines with one entry per input object carrying `inputSourceArn` (`arn:<partition>:s3:::<bucket>/<input key>`), `fileProcessingStatus` (`FULLY_PROCESSED`) and `processedRanges` (`[[0, <index of last record in that object>]]`). An error-free run writes the manifest and NO other object under the prefix. A run with a bad record additionally writes exactly one error object (gzip-compressed JSON Lines) whose entries carry `itemLocation` ({`inputSourceArn`, `itemIndex` — the zero-based line index of the offending record in its input object}) and `errorMessages` (for a key whose type differs from the key schema: `One or more parameter values were invalid: Type mismatch for key <keyName> expected: <schema type> actual: <supplied type>`). Those are all fixed shapes; the bucket, keys, account id, operation id and record indexes come from the request and the staged input.
Emulator: the operations themselves run (items are written, DescribeBulkOperation reaches COMPLETED / COMPLETED_WITH_ERRORS, ListBulkOperations lists them), but a ListObjectsV2 under the configured output prefix returns ZERO objects on every run. Replay output: `AssertionError: 0 completion manifests among 0 report objects of an error-free run`; `AssertionError: the in-clean/ run wrote manifests []`; `AssertionError: 0 completion manifests among 0 report objects`. HTTP status of every API call is 200 — nothing is refused; the output side simply does not exist.
Why: the manifest is how a client learns which input objects were fully processed and which record ranges were covered — the only safe basis for a resume or a reconciliation after a partial or cancelled load. The ERROR output is the only place the per-record reason lives: FailedItemCount says how many records failed but never which ones or why. A pipeline that loads data and then reads the report to retry the rejects finds an empty prefix, concludes there were no failures, and silently drops every bad record.
Fix: the bulk-operations execution path in the dynamodb service crate (the StartBulkPutItems worker that drains the input objects) — it must write the completion manifest to `<S3KeyPrefix>.../AWSDynamoDB/BulkOperation/<account>:<operationId>/manifest-files.json` as JSON Lines when the operation reaches a terminal status, and, when OutputType includes ERROR, one gzip JSON-Lines error object under an `/output/errors/` path for the records it rejected. The manifest must be written for error-free runs too.
Traces (failing check ids): dynamodb.bulk-put-items-completed-run-lists-with-its-counts-and-items, dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors, dynamodb.bulk-put-items-wrong-key-type-record-rejected.

Cause 2 of 4: CancelBulkOperation on an operation that already settled is refused with an emulator-authored message instead of AWS's.
AWS: Smithy (dynamodb-20120810) — CancelBulkOperation input {BulkOperationArn @required, @length 37..1024}, output {BulkOperationArn, BulkOperationStatus} and modeled errors InvalidEndpointException (421) / ResourceNotFoundException (400); the terminal-state refusal rides on the service-common ValidationException, so its wording is recorded behavior only. A cancel of an operation whose BulkOperationStatus is already terminal is refused with HTTP 400, error code `ValidationException` and message `Invalid Request: Operation already in terminal state: CANCELLED`. Fixed text: `Invalid Request: Operation already in terminal state: `; the single variable part is the operation's current terminal status, read from the emulator's own state (one of COMPLETED, COMPLETED_WITH_ERRORS, CANCELLED, FAILED). The refusal must not touch the operation: a following DescribeBulkOperation still reports the same status, the same FailureCode and the same EndTime. The positive control — a cancel of a RUNNING operation — is accepted and answers BulkOperationStatus `CANCELLING`, and the emulator already serves that correctly.
Emulator: the status code and the error code are right (400 ValidationException), but the message is the emulator's own sentence and names the ARN rather than following AWS's template: `Bulk operation arn:<partition>:dynamodb:<region>:<account>:bulk-operation/<id> has already reached status CANCELLED and cannot be cancelled`. Replay output: `AssertionError: the refusal of a second cancel carried message 'Bulk operation arn:aws:dynamodb:us-west-2:000000000000:bulk-operation/01796805684225-e3b7e984 has already reached status CANCELLED and cannot be cancelled'` (the ARN, region, account and operation id in that line are this run's generated values filling the emulator's template, not part of any requirement).
Why: the message is what a client, CLI user or log scraper reads to tell "already finished, nothing to cancel" from a genuine validation fault. Code matching AWS's `Invalid Request: Operation already in terminal state: <status>` — which is the only place the status appears in the refusal — fails to parse the emulator's sentence, and tooling that keys on that prefix treats the refusal as an unknown error and retries or escalates.
Fix: the CancelBulkOperation handler's terminal-state guard in the dynamodb service crate — render the ValidationException message from AWS's template with the operation's current status substituted, instead of composing a sentence around the ARN.
Traces (failing check id): dynamodb.cancel-bulk-operation-in-terminal-state-is-refused.

Cause 3 of 4: a CANCELLED bulk operation is described with no FailureCode.
AWS: Smithy (dynamodb-20120810) — BulkOperationDescription.FailureCode doc: "A code that identifies why the bulk operation failed or was cancelled. DynamoDB returns this value only when BulkOperationStatus is FAILED or CANCELLED"; FailureMessage is documented the same way. For an operation stopped by an accepted CancelBulkOperation, the settled description carries BulkOperationStatus `CANCELLED` together with FailureCode `RequestCancelled`, an EndTime at or after StartTime (EndTime doc: "The time when the operation reached a terminal status"), TableDetails naming the target table, and FailedItemCount 0 when every input record was valid. The same FailureCode must be visible on the re-read after a refused second cancel (Cause 2's check asserts exactly that once its message assertion is fixed).
Emulator: the operation does reach CANCELLED with a correct ARN, a CANCELLING acknowledgement and plausible counts, but the description omits FailureCode entirely. Replay output: `AssertionError: the cancelled operation carries failure code None`.
Why: FailureCode is the machine-readable reason a terminal operation did not complete. Without it a client cannot distinguish an operation it cancelled itself (`RequestCancelled`) from one DynamoDB stopped for its own reasons, so retry/alerting logic that branches on the code takes the unknown-failure path for a deliberate cancellation and either re-runs a load that was intentionally stopped or raises a false alarm.
Fix: the CancelBulkOperation state transition plus the DescribeBulkOperation/ListBulkOperations serializers in the dynamodb service crate — when an operation settles as CANCELLED (or FAILED) set and emit FailureCode (`RequestCancelled` for a client-requested cancel) and its FailureMessage, and keep them stable across later describes and listings.
Traces (failing check id): dynamodb.cancel-bulk-put-items-reaches-cancelled.

Cause 4 of 4: the per-table hold that follows a PutResourcePolicy is not tracked, so every change inside the window is accepted instead of refused.
AWS: Smithy (dynamodb-20120810) — PutResourcePolicy and DeleteResourcePolicy both model `ResourceInUseException` (400) among their errors, and ResourceInUseException's own doc gives the case: "You tried to update a resource that was already being updated... wait for the ongoing update to complete and attempt the request again." After a PutResourcePolicy returns its RevisionId, the table is held until that policy update settles, and during the hold EVERY attempt to change the table's policy — a second PutResourcePolicy, a replacing PutResourcePolicy, or a DeleteResourcePolicy — is refused with HTTP 400 `ResourceInUseException` and message `Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <tableName>`. Fixed text: `Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: `; the variable part is the table's name, taken from the request/state. DeleteTable issued inside the same hold is likewise refused with `ResourceInUseException`, and the table stays ACTIVE and keeps serving reads. Once the hold lapses the identical calls succeed: the delete goes through and a following GetResourcePolicy answers `PolicyNotFoundException` with `Resource-based policy not found for the provided ResourceArn`, and DeleteTable then succeeds.
Emulator: there is no hold at all. Every one of those calls is answered HTTP 200 — a second PutResourcePolicy returns a fresh RevisionId, a replacing PutResourcePolicy returns a fresh RevisionId, DeleteResourcePolicy returns a RevisionId, and DeleteTable returns a TableDescription with TableStatus DELETING. Replay output: `AssertionError: expected a refusal, the call returned {'RevisionId': '...'}` (DeleteResourcePolicy, twice), `AssertionError: the call was expected to be refused but returned {'RevisionId': '...'}` (PutResourcePolicy, twice), `AssertionError: expected a refusal, the call returned {'RevisionId': '...'}` (DeleteResourcePolicy inside the update block) and `AssertionError: the call was expected to fail but returned {'TableDescription': {... 'TableStatus': 'DELETING' ...}}` (DeleteTable) — the revision ids, table names and timestamps in those lines are per-run values, not requirements.
Why: the hold is what makes resource-policy changes serialisable. Without it, two concurrent policy writers both succeed and the last writer silently wins — the ExpectedRevisionId/ResourceInUseException retry protocol every SDK and IaC tool relies on never triggers, so a policy a client believes it attached can be replaced without any error. Worse, DeleteTable inside the window is accepted: the table is destroyed while a policy update is in flight, where AWS protects it and keeps it ACTIVE, so a cleanup step that AWS refuses (and the caller retries) here deletes live data.
Fix: the resource-policy state in the dynamodb service crate — record a pending-policy-update marker on the table when PutResourcePolicy accepts a change and clear it when the revision settles, then consult it in the PutResourcePolicy, DeleteResourcePolicy and DeleteTable handlers, refusing with ResourceInUseException and AWS's message template while it is set. The post-hold behaviour the checks also assert (the delete succeeding and GetResourcePolicy then answering PolicyNotFoundException with "Resource-based policy not found for the provided ResourceArn") must keep working.
Traces (failing check ids): dynamodb.delete-resource-policy-right-after-put-rejected, dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses, dynamodb.put-resource-policy-again-inside-settle-window-rejected, dynamodb.second-put-resource-policy-inside-update-window-rejected, dynamodb.resource-policy-delete-inside-its-update-block-rejected, dynamodb.resource-policy-replaced-inside-its-update-block-rejected, dynamodb.delete-table-with-pending-policy-update-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2500/2617 passed; 117 failures, 87 of them marked OWNED by an existing open issue. The twelve failures grounding this bundle are all listed under the `### dynamodb` heading and carry no owner.

Cause 1 — no S3 output objects. Every API call answers 200; the divergence is the empty output prefix.
  check dynamodb.bulk-put-items-completed-run-lists-with-its-counts-and-items
    Two input objects under source/ (part-a.json with 2 DynamoDB-JSON records, part-b.json with 1); StartBulkPutItems with InputS3Configuration {source/, DYNAMODB_JSON, NONE} and OutputS3Configuration {result/, OutputType [ERROR]}, PerformanceTier STANDARD. The operation reaches COMPLETED, all three items read back, ListBulkOperations agrees on status/StartTime/EndTime.
    expected under result/: exactly one key ending /manifest-files.json and nothing else; JSON Lines rows sorted == [(arn:<partition>:s3:::<bucket>/source/part-a.json, FULLY_PROCESSED, [[0,1]]), (arn:<partition>:s3:::<bucket>/source/part-b.json, FULLY_PROCESSED, [[0,0]])]
    actual: zero objects
    AssertionError: 0 completion manifests among 0 report objects of an error-free run
  check dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors
    Two runs: an all-valid one (report-in-clean/) reaching COMPLETED and one with a keyless record (report-in-mixed/) reaching COMPLETED_WITH_ERRORS with FailedItemCount 1.
    expected per run: exactly one manifest key, containing "/AWSDynamoDB/BulkOperation/<account>:<operationId>", whose rows are [(arn:aws:s3:::<bucket>/<source>part-0.json, FULLY_PROCESSED)]; the clean run writes no error file; the mixed run writes a gzip JSON-Lines error object under /output/errors/ locating [{"inputSourceArn": "arn:aws:s3:::<bucket>/in-mixed/part-0.json", "itemIndex": 1}] with its errorMessages
    actual: no manifest keys at all
    AssertionError: the in-clean/ run wrote manifests []
  check dynamodb.bulk-put-items-wrong-key-type-record-rejected
    One input object records/batch.json with two valid records and one whose pk is {"N": "404"} against a string partition key; OutputType [ERROR] under errors/. The two valid records are stored (table holds exactly kept-1, kept-2).
    expected under errors/: one manifest ending /manifest-files.json with (source arn, FULLY_PROCESSED, [[0, <last index>]]) plus exactly one error object whose rows are [({"inputSourceArn": "arn:<partition>:s3:::<bucket>/records/batch.json", "itemIndex": <line index of the bad record>}, ["One or more parameter values were invalid: Type mismatch for key pk expected: S actual: N"])]
    actual: zero objects
    AssertionError: 0 completion manifests among 0 report objects

Cause 2 — terminal-state cancel message. 400 -> 400 and ValidationException -> ValidationException both match; only the message diverges.
  check dynamodb.cancel-bulk-operation-in-terminal-state-is-refused
    The cancel of the running operation is accepted and answers CANCELLING (passes); the operation settles CANCELLED (passes); the second cancel is then refused.
    expected message: "Invalid Request: Operation already in terminal state: CANCELLED"
    actual message:   "Bulk operation arn:aws:dynamodb:us-west-2:000000000000:bulk-operation/01796805684225-e3b7e984 has already reached status CANCELLED and cannot be cancelled"
    AssertionError: the refusal of a second cancel carried message 'Bulk operation arn:aws:dynamodb:us-west-2:000000000000:bulk-operation/...-e3b7e984 has already reached status CANCELLED and cannot be cancelled'
    The later assertions in the same check — that the refused cancel leaves BulkOperationStatus, FailureCode (== "RequestCancelled") and EndTime untouched — were never reached; the FailureCode half of them is Cause 3.

Cause 3 — CANCELLED without FailureCode.
  check dynamodb.cancel-bulk-put-items-reaches-cancelled
    500 valid rows staged; StartBulkPutItems then an immediate CancelBulkOperation, which is accepted and answers for the same ARN with CANCELLING (passes). The operation settles as CANCELLED (passes).
    expected: settled.FailureCode == "RequestCancelled"
    actual:   FailureCode absent
    AssertionError: the cancelled operation carries failure code None
    (The subsequent assertions — EndTime >= StartTime, TableDetails naming the one table, FailedItemCount 0, every stored row matching a source row with len(stored) <= ProcessedItemCount, and ListBulkOperations reporting CANCELLED with the same EndTime — were not reached and are not claimed either way.)
    Model: BulkOperationDescription.FailureCode — "DynamoDB returns this value only when BulkOperationStatus is FAILED or CANCELLED"; BulkOperationStatus enum = [IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, CANCELLING, CANCELLED, FAILED].

Cause 4 — no pending-policy-update hold. Expected 400 ResourceInUseException in every case; the emulator answers 200.
  check dynamodb.delete-resource-policy-right-after-put-rejected
    expected: ("ResourceInUseException", "Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table>")
    actual:   200 {'RevisionId': '1796804930847'}
    AssertionError: expected a refusal, the call returned {'RevisionId': '1796804930847', ...}
  check dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses
    same expectation (fixed text compared with the trailing resource name split off); actual 200 {'RevisionId': '1796805565211'}
    AssertionError: the request was expected to be refused, yet it returned {'RevisionId': '1796805565211', ...}
    The later leg — once the hold lapses the delete succeeds and GetResourcePolicy answers ("PolicyNotFoundException", "Resource-based policy not found for the provided ResourceArn") — was not reached.
  check dynamodb.put-resource-policy-again-inside-settle-window-rejected / dynamodb.second-put-resource-policy-inside-update-window-rejected
    a second PutResourcePolicy inside the window: expected 400 ResourceInUseException; actual 200 with a new RevisionId ('1796804844875' / '1796805459455')
  check dynamodb.resource-policy-replaced-inside-its-update-block-rejected
    a replacing PutResourcePolicy inside the window: expected 400 ResourceInUseException; actual 200 {'RevisionId': '1796804844383'}
  check dynamodb.resource-policy-delete-inside-its-update-block-rejected
    a DeleteResourcePolicy inside the window: expected 400 ResourceInUseException; actual 200 {'RevisionId': '1796804850008'}
  check dynamodb.delete-table-with-pending-policy-update-rejected
    DeleteTable inside the window: expected 400 ResourceInUseException, then DescribeTable still ACTIVE and GetItem still serving {'id': 'kept', 'n': 7}
    actual: 200 with TableDescription TableStatus 'DELETING' — the table is destroyed
    AssertionError: the call was expected to fail but returned {'TableDescription': {... 'TableStatus': 'DELETING' ...}}
  Model: PutResourcePolicy and DeleteResourcePolicy both list ResourceInUseException (400, defaulted) among their errors; ResourceInUseException doc — "You tried to update a resource that was already being updated... wait for the ongoing update to complete and attempt the request again."

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). All twelve checks are under the `### dynamodb` heading.

Cause 1 — bulk-operation S3 output (checks dynamodb.bulk-put-items-completed-run-lists-with-its-counts-and-items, dynamodb.bulk-put-items-reaches-completed-and-completed-with-errors, dynamodb.bulk-put-items-wrong-key-type-record-rejected):
1. CreateBucket; PutObject two input objects under source/, each one DynamoDB-JSON record per line (part-a.json: 2 records, part-b.json: 1).
2. CreateTable keyed pk (S), PAY_PER_REQUEST; wait ACTIVE.
3. StartBulkPutItems with InputS3Configuration {S3Bucket, S3KeyPrefix "source/", InputFormat DYNAMODB_JSON, InputCompressionType NONE} and OutputS3Configuration {S3Bucket, S3KeyPrefix "result/", OutputType ["ERROR"]}; poll DescribeBulkOperation to COMPLETED.
4. ListObjectsV2 under result/. Assert exactly one object, its key ending "/manifest-files.json" and containing "/AWSDynamoDB/BulkOperation/<accountId>:<operationId>", and NO other object. The emulator returns zero objects.
5. GetObject the manifest and parse it as JSON Lines. Assert one entry per input object with inputSourceArn "arn:<partition>:s3:::<bucket>/<key>", fileProcessingStatus "FULLY_PROCESSED" and processedRanges [[0, <index of the object's last record>]].
6. Repeat with one input object holding a record whose pk is {"N": "404"} against the string key schema. Assert the operation reaches COMPLETED_WITH_ERRORS with FailedItemCount 1 and ProcessedItemCount covering every record, the two valid records stored, the manifest present as above, and exactly one further object (gzip JSON Lines, under an /output/errors/ path) whose rows are itemLocation {inputSourceArn, itemIndex = the bad record's zero-based line index} with errorMessages ["One or more parameter values were invalid: Type mismatch for key pk expected: S actual: N"].
7. Regression guard: an all-valid run must still write the manifest and NO error object.

Cause 2 — terminal-state cancel refusal (check dynamodb.cancel-bulk-operation-in-terminal-state-is-refused):
8. Start a bulk put large enough to still be IN_PROGRESS on the next request. CancelBulkOperation once: assert 200 with BulkOperationStatus "CANCELLING". Poll to CANCELLED.
9. CancelBulkOperation again on the same ARN. Assert HTTP 400, code ValidationException, message EXACTLY "Invalid Request: Operation already in terminal state: CANCELLED" — the status is substituted from state, nothing else varies, and the ARN must not appear in the message.
10. Assert DescribeBulkOperation afterwards reports the same BulkOperationStatus, the same FailureCode and the same EndTime as before the refused cancel.
11. Regression guard: the cancel of a RUNNING operation must keep answering 200 CANCELLING.

Cause 3 — FailureCode on a cancelled operation (check dynamodb.cancel-bulk-put-items-reaches-cancelled):
12. Stage ~500 valid rows, StartBulkPutItems, then CancelBulkOperation immediately; assert the accepted cancel answers for the same ARN with CANCELLING.
13. Poll DescribeBulkOperation to a terminal status. Assert BulkOperationStatus "CANCELLED" AND FailureCode "RequestCancelled", with a FailureMessage present, EndTime >= StartTime, TableDetails naming the target table, and FailedItemCount 0.
14. Assert ListBulkOperations reports the same CANCELLED status and the same EndTime, and that every stored row matches a source row with len(stored) <= ProcessedItemCount.
15. Regression guard: an operation that reaches COMPLETED must carry NO FailureCode (the member is returned only for FAILED or CANCELLED).

Cause 4 — resource-policy pending-update hold (checks dynamodb.delete-resource-policy-right-after-put-rejected, dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses, dynamodb.put-resource-policy-again-inside-settle-window-rejected, dynamodb.second-put-resource-policy-inside-update-window-rejected, dynamodb.resource-policy-delete-inside-its-update-block-rejected, dynamodb.resource-policy-replaced-inside-its-update-block-rejected, dynamodb.delete-table-with-pending-policy-update-rejected):
16. CreateTable keyed id (S), PAY_PER_REQUEST; wait ACTIVE; PutItem {id: "kept", n: 7}.
17. PutResourcePolicy on the table ARN with a valid policy; keep the returned RevisionId (assert it matches ^[0-9]{1,255}$).
18. Immediately, inside the hold, assert EACH of these is refused with HTTP 400, code ResourceInUseException and message "Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <tableName>": (a) DeleteResourcePolicy, (b) a second PutResourcePolicy with the same document, (c) a PutResourcePolicy with a different document.
19. Also inside the hold, assert DeleteTable is refused with ResourceInUseException, then that DescribeTable still reports TableStatus ACTIVE and GetItem(ConsistentRead) still returns {id: "kept", n: 7}. The emulator currently returns 200 DELETING and destroys the table.
20. Wait for the hold to lapse (GetResourcePolicy reporting the new RevisionId). Assert the same DeleteResourcePolicy now succeeds and GetResourcePolicy then answers PolicyNotFoundException with "Resource-based policy not found for the provided ResourceArn", and that DeleteTable now succeeds.

21. All four causes must pass before closing.
