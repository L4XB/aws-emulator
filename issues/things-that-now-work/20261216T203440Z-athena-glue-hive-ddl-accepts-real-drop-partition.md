Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue.athena-ddl-real-column-rejected-and-no-glue-table-while-float-registers athena__glue.athena-drop-partition-leaves-the-glue-index-active-and-drops-the-partition-from-indexed-reads athena__glue.csv-value-under-a-glue-double-column-keeps-precision-a-float-column-rounds athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query
Issue-Key: athena__glue.athena-ddl-real-column-rejected-and-no-glue-table-while-float-registers|run#18|AssertionError|assert refused["Status"]["State"] == "FAILED", (
Issue-Key: athena__glue.athena-drop-partition-leaves-the-glue-index-active-and-drops-the-partition-from-indexed-reads|_sql#29|AssertionError|assert status["State"] == "SUCCEEDED", (
Issue-Key: athena__glue.csv-value-under-a-glue-double-column-keeps-precision-a-float-column-rounds|run#27|AssertionError|assert got[2:4] == ["true", "false"], (
Issue-Key: athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query|run#33|AssertionError|assert (err.get("ErrorCategory"), err.get("ErrorType")) == (2, 1200), (
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__glue: Hive DDL accepts REAL, DROP PARTITION is a syntax error, a float column keeps double precision, and a column-less table fails with the wrong error type (4 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Four net-new root causes where Athena DDL and typing over a Glue catalog diverge.

Cause 1 of 4: CREATE EXTERNAL TABLE with a REAL column is accepted.
AWS: Athena's Hive DDL (CREATE EXTERNAL TABLE) does not accept REAL — the statement fails as a user error and no Glue table is registered — while the same column declared FLOAT registers (as a float in the Glue StorageDescriptor).
Emulator: the CREATE TABLE with a REAL column ended SUCCEEDED (and the table was registered).
Why: a DDL AWS rejects silently produces a catalog entry, so the same script behaves differently against real Athena.
Fix: the Hive-DDL type grammar in the DDL handler.
Traces: athena__glue.athena-ddl-real-column-rejected-and-no-glue-table-while-float-registers

Cause 2 of 4: ALTER TABLE ... DROP PARTITION is a syntax error.
AWS: ALTER TABLE events DROP PARTITION (dt='2023-01-05') succeeds, removes the partition from the Glue table and from indexed reads, leaving the partition index ACTIVE.
Emulator: the statement ends FAILED with 'near "(": syntax error in ALTER TABLE events DROP PARTITION (dt=''2023-01-05'') at offset 34' — the host engine's parser sees the statement verbatim.
Why: partitions can never be dropped through Athena.
Fix: the DDL grammar/handler for ALTER TABLE ... DROP PARTITION.
Traces: athena__glue.athena-drop-partition-leaves-the-glue-index-active-and-drops-the-partition-from-indexed-reads

Cause 3 of 4: a Glue float column is read with 64-bit precision.
AWS: a CSV value under a Glue 'double' column keeps its exact value, while the same value under a 'float' column is a 32-bit real and no longer compares equal to the literal 0.1 — the comparison is true for double and false for float.
Emulator: both compared equal ('true','true'): the float column is read as a 64-bit double.
Why: numeric results differ from AWS for every real/float column, so rounding-sensitive comparisons and aggregates disagree.
Fix: the Glue-type -> engine-type mapping for 'float'/'real' in the table reader.
Traces: athena__glue.csv-value-under-a-glue-double-column-keeps-precision-a-float-column-rounds

Cause 4 of 4: a query on a table whose StorageDescriptor was dropped fails with the wrong AthenaError type.
AWS: after an UpdateTable that omits the StorageDescriptor, a SELECT on that table fails as a user error with AthenaError ErrorCategory 2 and ErrorType 1200 (the malformed-metadata classification).
Emulator: FAILED with {'ErrorCategory': 2, 'ErrorType': 1000, 'Retryable': False, 'ErrorMessage': "Table '<db>.<table>' has no columns, so nothing can be read from it"} — the right category but the generic type 1000.
Why: clients branch on ErrorType to tell a metadata defect from any other user error.
Fix: the error classification raised when a catalog table has no storage descriptor/columns.
Traces: athena__glue.partial-glue-update-table-drops-the-storage-descriptor-and-athena-rejects-the-query

## Evidence
1. expected State FAILED and no Glue table | got 'SUCCEEDED'.
2. expected SUCCEEDED with the partition removed | got FAILED 'near "(": syntax error in ALTER TABLE events DROP PARTITION (dt=\'2023-01-05\') at offset 34'.
3. expected ['true', 'false'] for (double, float) | got ['true', 'true'] — "a 32-bit real cannot hold 0.1 exactly".
4. expected (ErrorCategory, ErrorType) == (2, 1200) | got (2, 1000) with ErrorMessage "Table '<db>.zones' has no columns, so nothing can be read from it".

## Steps to Reproduce
1. StartQueryExecution("CREATE EXTERNAL TABLE <db>.t (v REAL) LOCATION 's3://<bucket>/t/'") and the same with FLOAT.
2. Create a partitioned table with dt='2023-01-05' registered, then StartQueryExecution("ALTER TABLE events DROP PARTITION (dt='2023-01-05')").
3. Register two Glue tables over the same CSV with the value 0.1, one column typed double and one typed float, and run SELECT v = 0.1 on each.
4. glue:UpdateTable with a TableInput that carries only Name and Parameters (no StorageDescriptor), then SELECT a column from that table and read Status.AthenaError.
