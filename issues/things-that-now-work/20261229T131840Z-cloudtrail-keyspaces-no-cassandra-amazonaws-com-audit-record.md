Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__keyspaces.create-table-audited-as-create-table cloudtrail__keyspaces.delete-table-audited-as-drop-table cloudtrail__keyspaces.delete-type-audited-as-drop-udt cloudtrail__keyspaces.duplicate-create-keyspace-rejected-and-audited-with-error-code cloudtrail__keyspaces.get-keyspace-is-delivered-as-a-select-data-event-by-a-trail cloudtrail__keyspaces.keyspace-ddl-calls-are-logged-under-their-cql-event-names cloudtrail__keyspaces.update-keyspace-on-missing-keyspace-rejected-and-logged-as-alter-keyspace cloudtrail__keyspaces.delete-keyspace-audited-as-drop-keyspace
Issue-Key: cloudtrail__keyspaces.create-table-audited-as-create-table|_await_records#13|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__keyspaces.delete-table-audited-as-drop-table|_await_records#17|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__keyspaces.delete-type-audited-as-drop-udt|_await_records#18|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__keyspaces.duplicate-create-keyspace-rejected-and-audited-with-error-code|_await_records#15|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__keyspaces.get-keyspace-is-delivered-as-a-select-data-event-by-a-trail|run#31|KeyError|read_ids.append(got["ResponseMetadata"]["RequestId"])
Issue-Key: cloudtrail__keyspaces.keyspace-ddl-calls-are-logged-under-their-cql-event-names|_request_id#12|KeyError|rid = response["ResponseMetadata"]["RequestId"]
Issue-Key: cloudtrail__keyspaces.update-keyspace-on-missing-keyspace-rejected-and-logged-as-alter-keyspace|run#7|KeyError|created_id = created["ResponseMetadata"]["RequestId"]
Issue-Key: keyspaces|DeleteKeyspace|ConflictException
Issue-Finder-Service: com.amazonaws.keyspaces#KeyspacesService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# cloudtrail__keyspaces: no cassandra.amazonaws.com audit record ever reaches event history, Keyspaces responses carry no request id, and DeleteKeyspace is refused ConflictException right after the keyspace is readable (3 causes)

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyspace

## Description
3 net-new causes in the Keyspaces control plane and its CloudTrail auditing.

Cause 1 of 3: Keyspaces control-plane calls are never recorded in CloudTrail event history — no record with eventSource cassandra.amazonaws.com is ever returned by LookupEvents.
AWS: recorded behavior only (Keyspaces CloudTrail integration, https://docs.aws.amazon.com/keyspaces/latest/devguide/logging-using-cloudtrail.html). Keyspaces records each SDK control-plane call under its CQL event name from eventSource cassandra.amazonaws.com: CreateTable as `CreateTable`, DeleteTable as `DropTable`, CreateType as `CreateUdt`, DeleteType as `DropUdt`, CreateKeyspace as `CreateKeyspace`, UpdateKeyspace as `AlterKeyspace`, DeleteKeyspace as `DropKeyspace`. Each record is eventCategory `Management`, readOnly false for a write, carries recipientAccountId = the caller's account, awsRegion = the call's Region, resources naming the affected resource's ARN and type (e.g. AWS::Cassandra::Keyspace), and a refused call additionally carries errorCode (e.g. ALREADY_EXISTS for a duplicate CreateKeyspace) with its errorMessage. Both the accepted and the refused attempt of the same name appear as separate records.
Emulator: LookupEvents returns zero matching records for every one of these event names within the checks' multi-minute budget — the polls exhaust and report `0 of N <EventName> record(s) from cassandra.amazonaws.com matching {...} reached event history`. CreateTable, DropTable, CreateUdt and the 2 CreateKeyspace records (accepted + refused) are all absent.
Why: an auditing client gets an empty audit trail for Keyspaces: compliance queries, drift detection and anything correlating a mutation with its audit record find nothing, and refusal auditing (errorCode) is unobservable.
Fix: the Keyspaces control-plane handlers' audit emission — each control-plane operation must publish a management event under its CQL event name with eventSource cassandra.amazonaws.com into the store LookupEvents reads, including refused calls with errorCode/errorMessage. Related but not covering Keyspaces: open issues 20261029T173328Z-cloudtrail-records-and-delivers-no-audit-record-for.md and 20261031T171713Z-cloudtrail-audit-records-are-attributed-to-the-ambient.md.
Traces: cloudtrail__keyspaces.create-table-audited-as-create-table, cloudtrail__keyspaces.delete-table-audited-as-drop-table, cloudtrail__keyspaces.delete-type-audited-as-drop-udt, cloudtrail__keyspaces.duplicate-create-keyspace-rejected-and-audited-with-error-code.

Cause 2 of 3: Keyspaces responses carry no request id, so ResponseMetadata has no RequestId on success or on a refusal.
AWS: recorded behavior only — every Keyspaces response (the service speaks awsJson1_0) carries an x-amzn-RequestId response header, which botocore surfaces as ResponseMetadata.RequestId, a UUID of the form 8-4-4-4-12 hex. CloudTrail records the same value as the record's requestID, which is how a call is correlated with its audit record.
Emulator: the response headers are only content-type, content-length and date; ResponseMetadata holds HTTPStatusCode/HTTPHeaders/RetryAttempts and no RequestId, so reading response["ResponseMetadata"]["RequestId"] raises KeyError('RequestId') on GetKeyspace, CreateKeyspace and on a refused UpdateKeyspace alike.
Why: no client can correlate a Keyspaces call with its audit record or quote a request id to support; SDK retry/debug logging and any code path that reads ResponseMetadata.RequestId crashes rather than degrades.
Fix: the Keyspaces service's response serialization / request-id middleware — emit x-amzn-RequestId on every response, success and error, and use the same value as the audit record's requestID.
Traces: cloudtrail__keyspaces.get-keyspace-is-delivered-as-a-select-data-event-by-a-trail, cloudtrail__keyspaces.keyspace-ddl-calls-are-logged-under-their-cql-event-names, cloudtrail__keyspaces.update-keyspace-on-missing-keyspace-rejected-and-logged-as-alter-keyspace.

Cause 3 of 3: DeleteKeyspace is refused ConflictException because the keyspace is still CREATING even though GetKeyspace already answers for it.
AWS: Smithy: DeleteKeyspace models ConflictException (httpError 409) and ResourceNotFoundException (404). Recorded behavior: once CreateKeyspace has returned and GetKeyspace answers for the keyspace, DeleteKeyspace is accepted and the keyspace then stops being readable (GetKeyspace -> ResourceNotFoundException, message `Keyspace <keyspaceName> does not exist`). There is no readable-but-undeletable window in the recording.
Emulator: DeleteKeyspace immediately after a successful GetKeyspace is refused with ConflictException and the message `Keyspace '<keyspaceName>' is in status CREATING and cannot be deleted until it is ACTIVE.` — the emulator publishes a keyspace through GetKeyspace while holding it in a CREATING state that rejects its own delete, and the check aborts on that unexpected error.
Why: the documented create-then-delete sequence fails against the emulator; a client that follows AWS's own readiness signal (GetKeyspace answering) is handed a 409 it has no reason to retry, and teardown of test resources breaks.
Fix: the Keyspaces CreateKeyspace/GetKeyspace/DeleteKeyspace state transitions — a keyspace must not be readable through GetKeyspace while it still refuses DeleteKeyspace; either settle it to ACTIVE before it becomes readable or accept the delete.
Traces: cloudtrail__keyspaces.delete-keyspace-audited-as-drop-keyspace.

## Evidence
Cause 1 — AssertionError: `0 of 1 CreateTable record(s) from cassandra.amazonaws.com matching {'keyspaceName': 'sim2real_xsvc_ct_2ae8a8144284', 'tableName': 'audited_rows'} reached event history`; `0 of 1 DropTable record(s) from cassandra.amazonaws.com matching {'keyspaceName': 'sim2real_xsvc_dt_e0d7346f191c', 'tableName': 'dropped_rows'} reached event history`; `0 of 1 CreateUdt record(s) from cassandra.amazonaws.com matching {'keyspaceName': 'sim2real_xsvc_du_c1fcf9a2ede2'} reached event history`; `0 of 2 CreateKeyspace record(s) from cassandra.amazonaws.com matching {'keyspaceName': 'sim2real_xsvc_dup_b0c4bb2fd857'} reached event history`. Expected: one record per call (two for the duplicate-create check: the accepted call and the ALREADY_EXISTS refusal), eventCategory Management, readOnly false, resources naming the resource ARN.
Cause 2 — KeyError: 'RequestId' raised at `got["ResponseMetadata"]["RequestId"]`, `response["ResponseMetadata"]["RequestId"]` and `created["ResponseMetadata"]["RequestId"]`. Recorded emulator response headers are only {'content-type': 'application/x-amz-json-1.0', 'content-length': ..., 'date': ...}; expected an additional x-amzn-RequestId matching [0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}.
Cause 3 — botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the DeleteKeyspace operation: Keyspace 'sim2real_xsvc_dk_0a9f7c2a78b9' is in status CREATING and cannot be deleted until it is ACTIVE. Expected: DeleteKeyspace accepted, then GetKeyspace -> ResourceNotFoundException with message `Keyspace sim2real_xsvc_dk_0a9f7c2a78b9 does not exist`.

## Steps to Reproduce
Cause 1: CreateKeyspace, wait for GetKeyspace to answer, CreateTable/DeleteTable (and CreateType/DeleteType) in it; then poll CloudTrail LookupEvents filtered on EventName CreateTable / DropTable / CreateUdt and match requestParameters on the keyspace+table names — no record from cassandra.amazonaws.com ever appears. Separately, CreateKeyspace twice with the same name (the second refused ConflictException 'Cannot add existing keyspace <name>') and look up EventName CreateKeyspace — neither the accepted nor the refused (errorCode ALREADY_EXISTS) record appears.
Cause 2: call GetKeyspace / CreateKeyspace / UpdateKeyspace (the last on a missing keyspace) and read response['ResponseMetadata']['RequestId'] — KeyError; inspect the response headers, no x-amzn-RequestId.
Cause 3: CreateKeyspace(name), poll GetKeyspace(name) until it answers, then DeleteKeyspace(name) -> ConflictException 409 instead of success.
