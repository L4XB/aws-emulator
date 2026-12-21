Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql|run#19|KeyError|assert batch["QueryString"] == "".join(_BATCH_SQL), (
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: fcb5c9b8fdba8618ec0b6c5c91df0125c2e4120d

# redshift-data: a batch statement's ListStatements entry carries no QueryString, so the batch's SQL cannot be read from the listing

> _Note: this issue was identified against the code base at commit `fcb5c9b8fdba8618ec0b6c5c91df0125c2e4120d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStatements

## Description
Cause 1 of 1: ListStatements omits the QueryString member from the StatementData entry of a statement started by BatchExecuteStatement.

AWS: Smithy (services/service-com-amazonaws-redshiftdata-redshiftdata/smithy-model/com-amazonaws-redshiftdata-redshiftdata.json) models StatementData.QueryString -> StatementString, documented '<p>The SQL statement.</p>', alongside StatementData.QueryStrings -> StatementStringList, '<p>One or more SQL statements. Each query string in the array corresponds to one of the queries in a batch query request.</p>'. Recorded behavior: for a batch statement, real Redshift Data API serves a ListStatements entry whose QueryString is the batch's SQL statements run together, in the order they were submitted, concatenated with no separator (and whose IsBatchStatement is true). A single statement's entry — which the emulator does serve correctly in this same check — carries its own Sql in QueryString.

Emulator: the entry for the batch id is serialized without any QueryString member at all. The check's dict lookup on the listed batch entry raises `KeyError: 'QueryString'` at the assertion `batch["QueryString"] == "".join(_BATCH_SQL)`. Every other member the check reads off that same entry (Id, StatementName, Status, IsBatchStatement, CreatedAt, UpdatedAt) is present, so the entry is being built by a path that populates QueryString only for non-batch statements.

Why: a client that lists statements to show or audit what SQL a batch ran gets an entry with no SQL at all. Because the member is not @required, SDKs do not fail the parse — botocore simply has no 'QueryString' key — so consumers raise KeyError/NullPointerException (as the check does) or silently display a blank query for every batch statement. The listing becomes unusable as a record of batch work, and code that round-trips the listing's QueryString back into ExecuteStatement loses the statement text entirely.

Fix: the ListStatements handler/serializer for redshift-data — the code that projects stored statement records into StatementData must populate QueryString for batch statements (the sub-statements' SQL joined in submission order) exactly as it already does for single statements, and should populate QueryStrings with the per-query list. If the stored batch record keeps only the per-sub-statement SQL, the projection, not the store, is the place to join it.

Traces: redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql (errored on the batch entry; the single-statement entry's QueryString, QueryParameters and ResultFormat all passed in the same run). Not covered by any open redshift-data issue: 20261216T115908Z-redshift-data-every-statement-authenticated-by-a-redshift.md is about serverless admin-secret authentication and 20261217T042609Z-redshift-data-listsessions-accepts-a-workgroup-that-does.md is about ListSessions, neither touches ListStatements serialization.

## Evidence
Check redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql, after BatchExecuteStatement(WorkgroupName=<wg>, Database='dev', Sqls=["SELECT 11 AS eleven", "SELECT 'twelve' AS twelve"], StatementName=<prefix>-batch) reaches FINISHED:

Expected (AWS): the ListStatements entry for that id contains QueryString = "SELECT 11 AS elevenSELECT 'twelve' AS twelve" (the batch's statements joined in order; the literal SQL strings here are this check's inputs, the requirement is 'the submitted statements, in order') with IsBatchStatement = true.

Actual (emulator): the entry contains no QueryString member.
  File "check_redshift_data_list_statements_lists_a_batch_and_a_single_statement_just_run_with_their_own_sql.py", line 152, in run
    assert batch["QueryString"] == "".join(_BATCH_SQL), (
  KeyError: 'QueryString'

The same page's single-statement entry carried QueryString, QueryParameters and ResultFormat='csv' as expected, and DescribeStatement(batch_id) was reached only after this assertion, so the divergence is isolated to the batch entry of the ListStatements projection.

## Steps to Reproduce
1. Create a redshift-serverless namespace (dbName='dev') and an 8-RPU workgroup; wait for AVAILABLE.
2. rd.batch_execute_statement(WorkgroupName=<wg>, Database='dev', Sqls=["SELECT 11 AS eleven", "SELECT 'twelve' AS twelve"], StatementName='<prefix>-batch') and poll describe_statement until Status=FINISHED.
3. rd.list_statements(StatementName='<prefix>', Status='ALL', MaxResults=2), paging NextToken.
4. Find the entry whose Id is the batch id and read entry['QueryString'].
Expected: the batch's two SQL statements joined in submission order. Actual: KeyError — the member is absent from the serialized entry.
