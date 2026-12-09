Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-table-restore-from-snapshot
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-table-restore-from-snapshot
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift-data|GetStatementResult|2xx->2xx|$.ColumnMetadata[*].precision
Issue-Key: redshift-data|GetStatementResult|2xx->2xx|$.ColumnMetadata[*].schemaName
Issue-Key: redshift-data|GetStatementResult|2xx->2xx|$.ColumnMetadata[*].tableName
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# redshift-data: GetStatementResult ColumnMetadata omits schemaName and tableName and reports a fixed precision instead of the column's own

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStatementResult

## Description
One net-new cause.

Cause 1 of 1: the Redshift Data API's GetStatementResult publishes incomplete column metadata. AWS: Smithy redshiftdata ColumnMetadata models schemaName ("The name of the schema that contains the table that includes the column"), tableName ("The name of the table that includes the column") and precision (Integer, default 0, "The precision value of a decimal number column, or the column length for a non-numeric column"). For a SELECT over a concrete table AWS populates schemaName and tableName on every column from the resolved relation, and sets precision per column — for a non-numeric column that is the column's declared length, not a constant. Emulator: every ColumnMetadata entry omits schemaName and tableName entirely, and precision is served as a fixed 256 regardless of the column's declared length (the recording's second column has a declared length of 16). Why: a client that builds a result-set descriptor from ColumnMetadata — a JDBC/ODBC-style shim, a schema-inference step, or anything that maps a column back to its source relation — has no schema or table to map to, and sizes buffers or renders values from a precision that does not match the column. Fix: GetStatementResult's ColumnMetadata projection in the Data API result path must carry the resolved schema and table names and take each column's precision from the column's own type/length rather than a constant default. Traces: redshift-cluster-table-restore-from-snapshot#task#12.

## Evidence
redshift-cluster-table-restore-from-snapshot#task#12 (redshift-data GetStatementResult), status 200 both sides:
  $.ColumnMetadata[0].schemaName expected 'public', got None
  $.ColumnMetadata[0].tableName expected 'orders_restored', got None
  $.ColumnMetadata[1].schemaName expected 'public', got None
  $.ColumnMetadata[1].tableName expected 'orders_restored', got None
  $.ColumnMetadata[1].precision expected 16, got 256
The names 'public'/'orders_restored' and the value 16 are this recording's schema, table and column length; the requirement is that schemaName/tableName be the relation the statement selected from and that precision be the column's own precision or length.

## Steps to Reproduce
1. Replay fixture redshift-cluster-table-restore-from-snapshot against the emulator.
2. Step task#12 calls the Redshift Data API GetStatementResult for a SELECT over a restored table.
3. Inspect the returned ColumnMetadata: no entry carries schemaName or tableName, and the non-numeric column's precision is reported as 256 instead of that column's declared length.
