Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datasync.s3-location-storage-class-is-described-and-stamped-on-copied-objects datasync.glacier-destination-location-lands-objects-archived datasync.archived-source-object-fails-transfer-phase datasync.efs-location-describes-access-point-role-and-tls-it-was-created-with datasync.list-tasks-location-filter-with-numeric-operator-rejected datasync.task-execution-history-pages-one-entry-at-a-time
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync.s3-location-storage-class-is-described-and-stamped-on-copied-objects|run#33|AssertionError|assert head.get("StorageClass") == want, (
Issue-Key: datasync.glacier-destination-location-lands-objects-archived|run#25|AssertionError|assert large_shape == (len(_PAYLOAD[large]), "GLACIER"), (
Issue-Key: datasync.archived-source-object-fails-transfer-phase|run#39|AssertionError|assert failed["Status"] == "ERROR", f"the run over an archived object ended {failed['Status']!r}"
Issue-Key: datasync.efs-location-describes-access-point-role-and-tls-it-was-created-with|run#40|AssertionError|assert refusal == (
Issue-Key: datasync.list-tasks-location-filter-with-numeric-operator-rejected|run#18|AssertionError|assert got == expected, f"a LessThan LocationId filter drew {got!r}, expected {expected!r}"
Issue-Key: datasync.task-execution-history-pages-one-entry-at-a-time|run#21|AssertionError|assert [len(p) for p in singles] == [1, 1, 1, 0], (
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# DataSync transfer and list surface diverges: destination S3 storage class ignored, archived source objects transfer clean, two emulator-authored refusal messages, and a full last execution page carries no NextToken (5 causes)

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTaskExecution

## Description
Five independent root causes in the booted emulator's DataSync surface, all reached on operations the emulator DOES answer (HTTP 200 or a 400 refusal). Smithy model consulted: services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json. Values quoted below (bucket names, object keys, location/task/execution ARNs, sizes) are the checks' request/state values filling the message and behaviour templates — they are not themselves requirements.

=== Cause 1 of 5: a task execution writes every destination object in STANDARD, ignoring the destination S3 location's S3StorageClass ===
AWS: CreateLocationS3 takes S3StorageClass (Smithy: CreateLocationS3.S3StorageClass -> enum S3StorageClass [STANDARD, STANDARD_IA, ONEZONE_IA, INTELLIGENT_TIERING, GLACIER, DEEP_ARCHIVE, OUTPOSTS, GLACIER_INSTANT_RETRIEVAL]) and DataSync writes the objects of a transfer into that storage class at the destination, so S3 HeadObject on a copied object reports x-amz-storage-class = the location's class (HeadObject omits StorageClass only for STANDARD). Recorded behavior only for the size rule: because S3 Standard-IA/archive classes bill a per-object minimum (128 KB), DataSync keeps objects SMALLER than that minimum in STANDARD and applies the location's class to objects at or above it; the source copy is never re-classed by a copy. Reference the checks cite: https://docs.aws.amazon.com/datasync/latest/userguide/create-s3-location.html
Emulator: DescribeLocationS3 echoes S3StorageClass correctly, but the transfer lands every object in STANDARD. Under a STANDARD_IA destination location a copied object of 163840 bytes heads back with no StorageClass at all ("copied object 'archive/nested/large.dat' of 163840 bytes is in storage class None, expected STANDARD_IA under a STANDARD_IA location"), and under a GLACIER destination location the 262144-byte object lands as (size, class) (262144, 'STANDARD') where (262144, 'GLACIER') is required. The emulator's objects below the floor do land STANDARD, which is right, so the class is simply never applied.
Why: the storage class is the whole point of an archive/IA destination location — cost tier and retrieval semantics both follow from it. A client that transfers into GLACIER and then expects S3 GetObject to refuse the object with InvalidObjectState ("The operation is not valid for the object's storage class") until it is restored instead reads it straight back, so lifecycle/restore code paths are never exercised and cost modelling built on the location's class is wrong.
Fix: the task-execution transfer path in the DataSync service (the code that writes destination objects for an execution) must read the destination location's S3StorageClass and stamp it on each written object, keeping objects under the 128 KB minimum-charge size in STANDARD.
Traces: datasync.s3-location-storage-class-is-described-and-stamped-on-copied-objects, datasync.glacier-destination-location-lands-objects-archived.

=== Cause 2 of 5: a source object in an archive storage class transfers successfully instead of failing the TRANSFERRING phase ===
AWS: DataSync cannot read an object that sits in an archive storage class (GLACIER/DEEP_ARCHIVE) and has not been restored. The execution over such a source completes with DescribeTaskExecution.Status = ERROR (Smithy: TaskExecutionStatus), Result.PrepareStatus = SUCCESS, Result.TransferStatus = ERROR, Result.VerifyStatus = SUCCESS (Smithy: TaskExecutionResultDetail.{PrepareStatus,TransferStatus,VerifyStatus} -> PhaseStatus [PENDING, SUCCESS, ERROR]), and Result.ErrorCode/ErrorDetail (both modeled as string) report the partial failure: ErrorCode "CompleteWithErrorNoLogsWithNoVerificationError" with the fixed text "Transfer and verification completed. There were some errors in your task execution. To see a list of affected files in CloudWatch logs, provide a log group when creating or editing a task." Only the readable objects land (FilesTransferred counts them; here 1 of 2), and the same task run again with the archived key EXCLUDED ends SUCCESS with no ErrorCode.
Emulator: the execution over a source prefix holding one STANDARD object and one GLACIER object ends Status='SUCCESS' ("the run over an archived object ended 'SUCCESS'"). The unreadable object is treated as an ordinary transfer, so no phase ever reports ERROR and Result carries no ErrorCode/ErrorDetail.
Why: a client's error handling for partially failed transfers is never triggered — it believes an archived object was copied. Worse, the destination then holds an object the real transfer would not have written, so a pipeline that gates on execution Status proceeds on incomplete data.
Fix: the task-execution engine — when enumerating source objects, an object whose storage class is an unrestored archive class must fail the TRANSFERRING phase: set Status=ERROR with phases (SUCCESS, ERROR, SUCCESS), populate Result.ErrorCode/ErrorDetail with the no-logs partial-failure pair above, count only the objects actually transferred, and write only those to the destination.
Traces: datasync.archived-source-object-fails-transfer-phase.

=== Cause 3 of 5: CreateLocationEfs refuses AccessPointArn with InTransitEncryption=NONE using emulator-authored message text ===
AWS: CreateLocationEfs declares AccessPointArn, FileSystemAccessRoleArn and InTransitEncryption (Smithy: EfsInTransitEncryption [NONE, TLS1_2]) and the only client error is InvalidRequestException (httpError 400). A request naming an access point (and/or a file-system access role) while InTransitEncryption is NONE is refused with code InvalidRequestException and the message "Invalid parameter: AccessPointArn can only be specified when InTransitEncryption is configured as TLS1_2." — that text is fixed in full; the only variable part is the member name AccessPointArn, the request member that conflicts.
Emulator: the same request is refused with the right code but a different message: "If you specify an access point using AccessPointArn or an IAM role using FileSystemAccessRoleArn, you must set InTransitEncryption to TLS1_2." — an emulator-authored restatement of the rule, not AWS's wording (no "Invalid parameter:" prefix, names both members, different sentence).
Why: the message is part of the contract. Clients and test suites that match on the refusal text (or surface it to operators) see a string AWS never produces, so retry/branching keyed on it does not fire and diffs against recorded AWS responses fail.
Fix: the CreateLocationEfs handler's validation — emit AWS's exact message for this rejection class. Note the related RESOLVED issue 20261029T180920Z-datasync-refusals-omit-errorcode-datasyncerrorcode-and-use-emulator.md covered other emulator-authored DataSync messages; this refusal is not among them.
Traces: datasync.efs-location-describes-access-point-role-and-tls-it-was-created-with.

=== Cause 4 of 5: ListTasks refuses an unsupported filter operator with emulator-authored message text ===
AWS: ListTasks takes Filters (Smithy: TaskFilter{Name: TaskFilterName [LocationId, CreationTime], Values, Operator: Operator [Equals, NotEquals, In, LessThanOrEqual, LessThan, GreaterThanOrEqual, GreaterThan, Contains, NotContains, BeginsWith]}), and its only client error is InvalidRequestException (400). An operator the filter does not support — LessThan on the LocationId filter — is refused with code InvalidRequestException and the service's filter-validation message, whose text is fixed: "Filter validation failed for com.amazonaws.fmrs.commons.exception.FmrsFilterValidationException: Unsupported operator Unknown for the filter: Unsupported operator Unknown for the filter". The same filter with Equals lists the task on that location, before and after the refusal.
Emulator: the call is refused as InvalidRequestException but with "Operator LessThan cannot be used with filter name LocationId." — an emulator-authored sentence interpolating the operator and filter name, where AWS reports the wrapped FmrsFilterValidationException text above.
Why: same as Cause 3 — the refusal message is a requirement, and a client or parity test matching AWS's filter-validation text gets a string AWS never emits.
Fix: the ListTasks filter validation — refuse an operator the filter name does not support with AWS's filter-validation message text.
Traces: datasync.list-tasks-location-filter-with-numeric-operator-rejected.

=== Cause 5 of 5: ListTaskExecutions omits NextToken on an exactly-full last page, so the walk ends one page early ===
AWS: ListTaskExecutions is paginated (Smithy: paginated inputToken NextToken / outputToken NextToken / items TaskExecutions / pageSize MaxResults, MaxResults @range 0..100). When a page is filled exactly to MaxResults, DataSync still returns a NextToken; following it yields a final page with an empty TaskExecutions list and no NextToken. So a task with three executions walked at MaxResults=1 yields pages of sizes [1, 1, 1, 0], and only a page LARGER than the remaining history comes back without a token (the check also asserts MaxResults=100 over three executions carries no NextToken, and MaxResults=2 yields [2, 1]).
Emulator: the same walk at MaxResults=1 comes back as pages of [1, 1, 1] — the third page, which exactly exhausts the history, carries no NextToken ("at one entry a page the history came back as pages of [1, 1, 1]"). The token is computed as "only when items remain" rather than "whenever the page was filled".
Why: the page contents are right, so this is invisible to a simple paginator, but any client that compares its pagination trace against AWS — or that treats the presence of NextToken on a full page as the signal to continue, as the real service's recorded behaviour requires — diverges. It also makes the emulator's token semantics inconsistent with how AWS exhausts a history.
Fix: the ListTaskExecutions handler's pagination — return a NextToken whenever the page was filled to MaxResults, and serve the page it names as an empty TaskExecutions list with no token.
Traces: datasync.task-execution-history-pages-one-entry-at-a-time.

## Evidence
Replay of simparity-behavioral-aws-v1 against the booted emulator (23/40 passed; datasync 22/28). The six failing datasync checks below cluster into the five causes above. Quoted values are the checks' own request/state values.

Cause 1 — datasync.s3-location-storage-class-is-described-and-stamped-on-copied-objects [mismatch]:
  AssertionError: copied object 'archive/nested/large.dat' of 163840 bytes is in storage class None, expected STANDARD_IA under a STANDARD_IA location
  (destination location created with S3StorageClass=STANDARD_IA; DescribeLocationS3 echoed STANDARD_IA; the execution ended SUCCESS and transferred every object)
Cause 1 — datasync.glacier-destination-location-lands-objects-archived [mismatch]:
  AssertionError: the 256 KiB object landed as (size, class) (262144, 'STANDARD'), expected (262144, 'GLACIER')
  (destination location created with S3StorageClass=GLACIER; the sub-128 KB object correctly landed STANDARD; the check would next require S3 GetObject on the archived copy to refuse with ('InvalidObjectState', "The operation is not valid for the object's storage class"))

Cause 2 — datasync.archived-source-object-fails-transfer-phase [mismatch]:
  AssertionError: the run over an archived object ended 'SUCCESS'
  expected: Status='ERROR'; Result (PrepareStatus, TransferStatus, VerifyStatus) == ('SUCCESS','ERROR','SUCCESS'); Result.ErrorCode='CompleteWithErrorNoLogsWithNoVerificationError' with ErrorDetail='Transfer and verification completed. There were some errors in your task execution. To see a list of affected files in CloudWatch logs, provide a log group when creating or editing a task.'; FilesTransferred == 1 (only the STANDARD object) and the destination prefix holding only readable.txt; a re-run excluding the archived key ends SUCCESS with no ErrorCode.

Cause 3 — datasync.efs-location-describes-access-point-role-and-tls-it-was-created-with [mismatch]:
  AssertionError: an access point with InTransitEncryption NONE drew ('InvalidRequestException', 'If you specify an access point using AccessPointArn or an IAM role using FileSystemAccessRoleArn, you must set InTransitEncryption to TLS1_2.')
  expected: ('InvalidRequestException', 'Invalid parameter: AccessPointArn can only be specified when InTransitEncryption is configured as TLS1_2.')

Cause 4 — datasync.list-tasks-location-filter-with-numeric-operator-rejected [mismatch]:
  AssertionError: a LessThan LocationId filter drew ('InvalidRequestException', 'Operator LessThan cannot be used with filter name LocationId.'), expected ('InvalidRequestException', 'Filter validation failed for com.amazonaws.fmrs.commons.exception.FmrsFilterValidationException: Unsupported operator Unknown for the filter: Unsupported operator Unknown for the filter')

Cause 5 — datasync.task-execution-history-pages-one-entry-at-a-time [mismatch]:
  AssertionError: at one entry a page the history came back as pages of [1, 1, 1]
  expected: [1, 1, 1, 0] — "a full last page still carries a token; the page it leads to is empty and ends the walk"

Model references: S3StorageClass enum [STANDARD, STANDARD_IA, ONEZONE_IA, INTELLIGENT_TIERING, GLACIER, DEEP_ARCHIVE, OUTPOSTS, GLACIER_INSTANT_RETRIEVAL]; PhaseStatus [PENDING, SUCCESS, ERROR]; TaskExecutionResultDetail.{PrepareStatus,TransferStatus,VerifyStatus,ErrorCode,ErrorDetail}; EfsInTransitEncryption [NONE, TLS1_2]; TaskFilterName [LocationId, CreationTime]; Operator [Equals, NotEquals, In, LessThanOrEqual, LessThan, GreaterThanOrEqual, GreaterThan, Contains, NotContains, BeginsWith]; ListTaskExecutions paginated {inputToken NextToken, outputToken NextToken, items TaskExecutions, pageSize MaxResults}. CreateLocationEfs and ListTasks declare InvalidRequestException (400) as their only client error.

Open issue that covers none of this: 20261029T180920Z-datasync-task-reads-never-settle-to-available-omit.md concerns DescribeTask/UpdateTask read-back, not transfer storage class, archived-source failure, these two refusal messages or ListTaskExecutions pagination.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 datasync checks.

Cause 1: create two S3 buckets, put a <128 KB object and a >=128 KB object in the source; CreateLocationS3 for the source (no S3StorageClass) and for the destination with S3StorageClass=STANDARD_IA (then repeat with GLACIER); CreateTask, StartTaskExecution, wait for SUCCESS, then S3 HeadObject each copied object. Observe no StorageClass (i.e. STANDARD) on the >=128 KB copies instead of the location's class. Replay: datasync.s3-location-storage-class-is-described-and-stamped-on-copied-objects and datasync.glacier-destination-location-lands-objects-archived

Cause 2: put two objects in the source prefix, one with StorageClass=GLACIER; create S3 source/destination locations and a task with VerifyMode=ONLY_FILES_TRANSFERRED; StartTaskExecution and poll DescribeTaskExecution to a terminal status. Observe Status='SUCCESS' with no Result.ErrorCode and both objects landed, instead of Status='ERROR' with TransferStatus='ERROR', the CompleteWithErrorNoLogsWithNoVerificationError pair and only the readable object at the destination. Replay: datasync.archived-source-object-fails-transfer-phase

Cause 3: create an EFS file system, mount target and access point plus a DataSync access role, then CreateLocationEfs with AccessPointArn + FileSystemAccessRoleArn and InTransitEncryption='NONE'. Observe the InvalidRequestException message text differs from AWS's "Invalid parameter: AccessPointArn can only be specified when InTransitEncryption is configured as TLS1_2." Replay: datasync.efs-location-describes-access-point-role-and-tls-it-was-created-with

Cause 4: create two S3 locations and a task between them, confirm ListTasks with Filters=[{Name:'LocationId', Values:[<destination location ARN>], Operator:'Equals'}] lists it, then call ListTasks with the same filter and Operator='LessThan'. Observe the emulator-authored message instead of the FmrsFilterValidationException text. Replay: datasync.list-tasks-location-filter-with-numeric-operator-rejected

Cause 5: create a task, start three executions (cancelling the queued two) so the history holds three entries, then walk ListTaskExecutions with MaxResults=1. Observe the walk stops after three pages because the third (exactly full) page carries no NextToken, where AWS returns a token leading to an empty fourth page. Replay: datasync.task-execution-history-pages-one-entry-at-a-time
