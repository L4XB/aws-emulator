Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query
Issue-Key: athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query|run#38|AssertionError|assert props == [[f"{_PROP}\ttrue"]], (
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue
Issue-Commit: 8faa7f706c8a1829a3a839a34a1bf692701934bd

# athena__glue: SHOW TBLPROPERTIES tbl('key') returns only the property value, dropping the tab-separated property name

> _Note: this issue was identified against the code base at commit `8faa7f706c8a1829a3a839a34a1bf692701934bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResults

## Description
Cause 1 of 1: a single-property `SHOW TBLPROPERTIES <table>('<key>')` renders only the value instead of AWS's tab-separated `<key>\t<value>` row. Failing check: athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query.

AWS: recorded behavior only — the Smithy model (services/service-com-amazonaws-athena-amazonathena) describes the result envelope (ResultSet.Rows/Datum.VarCharValue) but says nothing about how DDL statements render; the recording is the authority. Athena answers `SHOW TBLPROPERTIES <table>('<key>')` with exactly one row holding one Datum whose VarCharValue is the requested property name, a single TAB character, then the property's value as stored in the Glue table's Parameters, and no header row. Fixed text of the row: the single TAB separator and the absence of any other column or header. Variable parts: the property name, taken verbatim from the request's statement, and the value, taken from the table's Glue Parameters map.

Emulator: the same statement, run on a Glue table whose Parameters hold the requested property, returns one row whose only Datum is the bare value — the replay shows [['true']] where AWS gives [['read_restored_glacier_objects\ttrue']]. The property name and the tab separator are missing. Every other assertion of the check (the UpdateTable whole-table overwrite, the emptied StorageDescriptor, Athena's FAILED query with AthenaError ErrorCategory 2 / ErrorType 1200, and the re-read of the rows after a full TableInput) passed, so the divergence is confined to SHOW TBLPROPERTIES row rendering.

Why: a client that reads table properties through Athena DDL — the usual path for Hive-style properties that GetTableMetadata does not surface — parses `key\tvalue` pairs. Against the emulator it gets a value with no key, so property lookups mis-key, multi-property SHOW TBLPROPERTIES output cannot be split, and any tooling that asserts on the property name (schema linters, migration scripts, glacier/restore tooling keyed on read_restored_glacier_objects) silently reads the wrong thing or fails to parse.

Fix: the Athena query-execution handler's DDL path that materializes SHOW TBLPROPERTIES into a ResultSet (and the same rows written to the result CSV at the output location) — it must emit `<requested property name>\t<value from the table's Parameters>` as a single column, not just the value.

Traces: athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query (assertion at line 184 of the check: `SHOW TBLPROPERTIES returned [['true']], expected one tab-separated read_restored_glacier_objects true row`).

## Evidence
Expected (AWS): get_query_results for `SHOW TBLPROPERTIES zones('read_restored_glacier_objects')` yields rows == [["read_restored_glacier_objects\ttrue"]] — one row, one Datum, property name + TAB + value, no header row.
Actual (emulator): rows == [["true"]] — the property name and the tab separator are absent.
AssertionError from the replay: "SHOW TBLPROPERTIES returned [['true']], expected one tab-separated read_restored_glacier_objects true row" (check_athena__glue_partial_glue_update_table_drops_the_storage_descriptor_and_athena_rejects_the_query.py line 184).
The property name and the value are request/state-derived; the TAB-joined single-column shape is the requirement.

## Steps to Reproduce
1. Create an S3 bucket, put a CSV object under s3://<bucket>/data/, and create an Athena workgroup with ResultConfiguration.OutputLocation s3://<bucket>/results/.
2. glue.create_database, then glue.create_table with an EXTERNAL_TABLE TableInput (columns region_id int, zone string; Location s3://<bucket>/data/; LazySimpleSerDe with field.delim ','), Parameters {"classification": "csv"}.
3. glue.update_table with the full TableInput plus Parameters {"classification": "csv", "read_restored_glacier_objects": "true"}.
4. athena.start_query_execution(QueryString="SHOW TBLPROPERTIES zones('read_restored_glacier_objects')", WorkGroup=<wg>, QueryExecutionContext={Catalog: AwsDataCatalog, Database: <db>}) and poll to SUCCEEDED.
5. athena.get_query_results on that QueryExecutionId: observe [["true"]] instead of [["read_restored_glacier_objects\ttrue"]].
