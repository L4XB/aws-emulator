Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-data-catalog-csv-and-cancel-on-own-workgroup
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-data-catalog-csv-and-cancel-on-own-workgroup
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data|DescribeStatement|2xx->2xx|$.SubStatements[*].ResultRows
Issue-Key: redshift-data|ListDatabases|2xx->2xx|$.Databases[*]
Issue-Key: redshift-data|DescribeTable|2xx->2xx|$.ColumnList[name="destination"].isCaseSensitive
Issue-Key: redshift-data|DescribeTable|2xx->2xx|$.ColumnList[name="grams"].isSigned
Issue-Key: redshift-data|DescribeTable|2xx->2xx|$.ColumnList[name="parcel_id"].isSigned
Issue-Key: redshift-data|DescribeStatement|2xx->2xx|$.ResultSize
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# Redshift Data API catalogue and statement-metadata reads report values the recorded API does not (4 causes)

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStatement

## Description
Four separate defects in the Redshift Data API emulator, all of them reads that answer HTTP 200 with a body whose metadata/metrics members differ from the recorded AWS answer for the same request sequence (a Data-Catalog + CSV workload run on a workgroup the fixture owns). All four MUST be closed before this issue is resolved; each has its own fixture step, listed per cause and in Traces.

=== Cause 1 of 4: DescribeStatement reports a per-sub-statement ResultRows for a sub-statement that returned no result set (fixture redshift-data-catalog-csv-and-cancel-on-own-workgroup, step task#9) ===
AWS: Smithy: SubStatementData$ResultRows (Long, default 0) — "Either the number of rows returned from the SQL statement or the number of rows affected. If result size is greater than zero, the result rows can be the number of rows affected by SQL statements such as INSERT, UPDATE, DELETE, COPY, and others. A -1 indicates the value is null." So the affected-row count is reported for a sub-statement that RETURNED something; a sub-statement that returned no result set reports 0. Recorded behavior: the batch's fourth sub-statement (SubStatements[3]) is reported with ResultRows 0.
Emulator: reports ResultRows 3 for that sub-statement — the engine's returned/affected row count is written onto the sub-statement record unconditionally.
Why: a client that polls DescribeStatement on a batch and uses SubStatements[*].ResultRows to decide whether a sub-statement produced rows (or how many it is about to page through with GetStatementResult) is told a non-result-producing sub-statement yielded rows, so it fetches or reports rows for a statement that has none. Hypothesis: the emulator maps every Produced::Affected(n) outcome to ResultRows = n, where the recorded API reports 0 for a statement whose ResultSize is 0.
Fix: the per-sub-statement outcome recording in this service's state (Execution/SubStatementData construction) feeding the DescribeStatement handler's SubStatements projection.
Traces: redshift-data-catalog-csv-and-cancel-on-own-workgroup#task#9.

=== Cause 2 of 4: ListDatabases on a serverless workgroup omits awsdatacatalog and the namespace's default database (fixture redshift-data-catalog-csv-and-cancel-on-own-workgroup, step task#10) ===
AWS: Smithy: ListDatabases output Databases (DatabaseList) — "The names of databases", paginated by NextToken. Recorded behavior only for the contents: the recorded answer for this workgroup is the two-element, name-ordered list Databases[0] = "awsdatacatalog" (the Glue Data Catalog database a Redshift Serverless workgroup always exposes) and Databases[1] = "dev" (the database the namespace was created with). Both are databases of the warehouse from the moment it exists, before any statement runs.
Emulator: answers 200 with a single-element list naming neither of them — it returns one database name that the recorded answer does not contain, and no awsdatacatalog entry at all. The service's state has no notion of a Data Catalog database anywhere (services/service-com-amazonaws-redshiftdata-redshiftdata/src/state/*: no occurrence of awsdatacatalog), and the catalogue it does assemble is only "databases this emulator opened an engine for" plus "databases the owning control plane reports as provisioned", minus dropped ones.
Why: the external Data Catalog database is how a client reaches Spectrum/Glue tables; a client that enumerates databases to find it concludes the workgroup has no data-catalog database and no default database, and any subsequent connect/describe against them is refused by this emulator's own "FATAL: database ... does not exist" path, which also makes a statement's Database resolution disagree with AWS.
Fix: the ListDatabases handler's catalogue assembly — crate::state::warehouse::catalogue_databases / TargetFacts::catalogue and ComAmazonawsRedshiftdataRedshiftdataState::database_names — must include the warehouse's always-present Data Catalog database and the database its owner provisioned it with, and must not report a name the warehouse does not hold.
Traces: redshift-data-catalog-csv-and-cancel-on-own-workgroup#task#10.

=== Cause 3 of 4: DescribeTable reports isSigned/isCaseSensitive as type-derived true where the recorded answer leaves them false (fixture redshift-data-catalog-csv-and-cancel-on-own-workgroup, step task#13) ===
AWS: Smithy: ColumnMetadata$isSigned (boolean, default false) — "A value that indicates whether an integer column is signed"; ColumnMetadata$isCaseSensitive (boolean, default false) — "A value that indicates whether the column is case-sensitive". The model states no rule binding either flag to the column's type, so: recorded behavior only — the recorded DescribeTable answer for this table reports isSigned false for its numeric columns (parcel_id, grams) and isCaseSensitive false for its character column (destination), i.e. the flags stay at their modeled default on this catalogue surface. Every other member of each ColumnMetadata (typeName, precision, scale, length, nullable, name/label, schemaName/tableName) matched.
Emulator: reports isSigned true for parcel_id and grams and isCaseSensitive true for destination, because one projection serves both the result-set and the catalogue surfaces and derives the flags from the column type (services/service-com-amazonaws-redshiftdata-redshiftdata/src/state/column_metadata.rs: SIGNED_TYPE_NAMES, CASE_SENSITIVE_TYPE_NAMES, used by catalogue_column_metadata).
Why: a client that reads DescribeTable to build a type mapping (JDBC-style ResultSetMetaData, a schema generator, a differ) gets signedness and case-sensitivity flags that are the opposite of the ones the real catalogue read returns, so generated types and comparison semantics differ from AWS.
Fix: DescribeTable's catalogue column projection (catalogue_column_metadata in state/column_metadata.rs) must report these two flags as the catalogue read reports them rather than reusing the result-set type-derived values.
Traces: redshift-data-catalog-csv-and-cancel-on-own-workgroup#task#13.

=== Cause 4 of 4: DescribeStatement under-reports ResultSize for a statement's result (fixture redshift-data-catalog-csv-and-cancel-on-own-workgroup, step task#15) ===
AWS: Smithy: DescribeStatementResponse$ResultSize (Long, default 0) — "The size in bytes of the returned results. A -1 indicates the value is null." The model states no formula, so: recorded behavior only — for this statement's result the recorded answer is ResultSize 112.
Emulator: answers 90 for the same result. Its model is "sum over rows of the characters of each value's text, plus a flat 10 bytes of record framing per row" (services/service-com-amazonaws-redshiftdata-redshiftdata/src/state/result_size.rs: RECORD_FRAMING_BYTES = 10, result_size()), which systematically under-counts what the recorded API reports for the same rows. Hypothesis: the real figure carries per-VALUE overhead as well as per-record overhead, so the shortfall grows with the number of columns, not just with the number of rows.
Why: ResultSize is what a client uses to size a fetch, decide whether to page, or bill/limit a result; a size reported smaller than the bytes actually returned makes a client under-allocate or mis-decide paging, and any assertion on the reported size fails against this emulator.
Fix: the result-size accounting in state/result_size.rs that the DescribeStatement (and sub-statement) handler reports from.
Traces: redshift-data-catalog-csv-and-cancel-on-own-workgroup#task#15.

Not covered by the open issues on this service: 20261024T115115Z-redshift-sqs-... is about ExecuteStatement WithEvent publishing no EventBridge event, and 20261207T172654Z-redshift-data-api-a-statement-run-as-a... is about a statement run as a non-existent DbUser finishing instead of failing. Neither touches ListDatabases/DescribeTable column flags or the ResultRows/ResultSize metrics above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 120 steps, 116 passed, 4 mismatched, score 96.7%). All four mismatches are HTTP 200 vs 200 with body divergences:

Cause 1 — fixture redshift-data-catalog-csv-and-cancel-on-own-workgroup, step task#9, DescribeStatement:
  $.SubStatements[3].ResultRows: expected 0, got 3

Cause 2 — same fixture, step task#10, ListDatabases:
  $.Databases[0]: expected 'awsdatacatalog', got 'warehouse'
  $.Databases[1]: expected 'dev', got None (the emulator's list has only one element)

Cause 3 — same fixture, step task#13, DescribeTable:
  $.ColumnList[name="parcel_id"].isSigned: expected false, got true
  $.ColumnList[name="grams"].isSigned: expected false, got true
  $.ColumnList[name="destination"].isCaseSensitive: expected false, got true

Cause 4 — same fixture, step task#15, DescribeStatement:
  $.ResultSize: expected 112, got 90

No status, error code or error message diverged in any of the four steps; the divergence is in the 200 response bodies only. Values such as the table's column names and the concrete sizes above are the recording's instance of the rule, not the rule itself: the requirements are (1) ResultRows 0 for a sub-statement that returned no result set, (2) Databases containing the workgroup's Data Catalog database and its namespace's default database in name order, (3) isSigned/isCaseSensitive left at their modeled default on the DescribeTable catalogue surface, (4) ResultSize equal to the bytes the warehouse returned for the result.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1); the relevant fixture is redshift-data-catalog-csv-and-cancel-on-own-workgroup, which provisions its own Redshift Serverless workgroup, runs a Data-Catalog + CSV batch workload against it, reads catalogue metadata and cancels a statement.
3. Cause 1: at step task#9, call DescribeStatement for the batch submission and read SubStatements[3].ResultRows — emulator 3, recorded 0.
4. Cause 2: at step task#10, call ListDatabases for the workgroup (no NextToken) — emulator returns one database name; recorded answer is ["awsdatacatalog", "dev"].
5. Cause 3: at step task#13, call DescribeTable for the workload's table and inspect ColumnList — emulator reports isSigned true on the numeric columns and isCaseSensitive true on the character column; recorded answer has both false.
6. Cause 4: at step task#15, call DescribeStatement for the row-returning statement and read ResultSize — emulator 90, recorded 112.
Each step diverges on its own; re-replay all four (task#9, task#10, task#13, task#15) of that fixture to confirm a fix.
