Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3.iceberg-add-schema-update-writes-a-successor-metadata-file-and-leaves-the-first-intact glue__s3.iceberg-schema-update-on-a-hive-table-rejected-and-writes-no-metadata glue__s3.export-labels-output-path-without-s3-scheme-rejected glue__s3.export-labels-writes-the-union-of-two-appended-label-imports glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3 glue__s3.fgac-session-system-logs-url-downloads-the-logs-object-from-s3 glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result
Issue-Key: glue__s3|UpdateTable|NotImplemented
Issue-Key: glue__s3.export-labels-output-path-without-s3-scheme-rejected|_shaped#14|AssertionError|assert re.fullmatch(r"tsk-[0-9a-f]{40}", run_id), f"TaskRunId {run_id!r} is not tsk- and 40 hex digits"
Issue-Key: glue__s3.export-labels-writes-the-union-of-two-appended-label-imports|_finish#11|AssertionError|assert re.fullmatch(r"tsk-[0-9a-f]{40}", run_id), (
Issue-Key: glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3|run#24|AssertionError|assert any(under_system[i:i + 4] == want_run for i in range(len(under_system))), (
Issue-Key: glue__s3.fgac-session-system-logs-url-downloads-the-logs-object-from-s3|run#28|AssertionError|assert any(under_system[i:i + 2] == ["sessions", sid] for i in range(len(under_system))), (
Issue-Key: glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result|run#29|AssertionError|assert state["JobRunState"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Glue Iceberg schema updates are unimplemented, task-run ids and SystemLogsUrl paths are malformed, and a table location in a missing bucket is accepted

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Five causes on the Glue/S3 boundary.

Cause 1 of 5 — UpdateTable with UpdateOpenTableFormatInput is a scaffold. AWS: UpdateTable carrying UpdateOpenTableFormatInput (IcebergInput with an UpdateIceberg schema change) applies the schema update by writing a SUCCESSOR metadata file under the table's location and leaving the previous metadata file intact; the same request against a non-Iceberg (Hive) table is refused and writes no metadata at all. Emulator: the call fails with ClientError `NotImplemented` "operation UpdateTable with UpdateOpenTableFormatInput is scaffolded but not implemented in this emulator" — the operation is implemented for ordinary table updates but not for this input member, so the gap is not covered by any unimplemented-operation issue. Why: no client can evolve an Iceberg table's schema through Glue, and the negative case (Hive table) cannot be exercised either. Fix: the open-table-format path of the UpdateTable handler (metadata-file writer plus the Hive-table refusal). Traces: glue__s3.iceberg-add-schema-update-writes-a-successor-metadata-file-and-leaves-the-first-intact, glue__s3.iceberg-schema-update-on-a-hive-table-rejected-and-writes-no-metadata.

Cause 2 of 5 — ML task-run ids have the wrong shape. AWS: a Glue ML task-run id is 'tsk-' followed by 40 hex digits (recorded behavior; the model types TaskRunId as a plain string). Emulator: returns a bare 32-hex string with no prefix. Why: clients that validate or key on the id's form reject every id the emulator issues. Fix: id minting in the ML task-run state (StartImportLabelsTaskRun/StartExportLabelsTaskRun and friends). Traces: glue__s3.export-labels-output-path-without-s3-scheme-rejected, glue__s3.export-labels-writes-the-union-of-two-appended-label-imports.

Cause 3 of 5 — SystemLogsUrl does not name its resource. AWS: the SystemLogsUrl a FGAC job run / session reports carries, under its system segment, the path 'jobs/<jobName>/jobRun/<jobRunId>' for a job run and 'sessions/<sessionId>' for a session, and the object at that URL is downloadable from S3. Emulator: the URL's path does not name those segments. Why: a client building the log location from the run/session id (or correlating a downloaded object back to its run) cannot match the URL the emulator serves. Fix: the SystemLogsUrl construction in the job-run/session serializers. Traces: glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3, glue__s3.fgac-session-system-logs-url-downloads-the-logs-object-from-s3.

Cause 4 of 5 — an Iceberg table location in a bucket that does not exist is accepted. AWS: CreateTable for an Iceberg table must write its first metadata file, so a Location naming a non-existent bucket is refused and no table is registered. Emulator: answers HTTP 200 with an empty body and registers the table. Why: a typo'd bucket in a template is accepted, leaving a catalog entry that points nowhere. Fix: the CreateTable open-table-format path (verify the location before registering). Traces: glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected.

Cause 5 of 5 — the ETL runtime has no `awsgluedq` module. AWS: a Glue ETL script can `from awsgluedq.transforms import EvaluateDataQuality` and run it with publishing disabled, which withholds the result from the data-quality result store while the run succeeds. Emulator: the run ends FAILED with "ModuleNotFoundError: No module named 'awsgluedq'". Why: every ETL job using the built-in data-quality transform fails outright. Fix: the Glue job runtime's bundled libraries. Traces: glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result.

## Evidence
Cause 1: both Iceberg checks fail with botocore ClientError "An error occurred (NotImplemented) when calling the UpdateTable operation: operation UpdateTable with UpdateOpenTableFormatInput is scaffolded but not implemented in this emulator".
Cause 2: glue__s3.export-labels-output-path-without-s3-scheme-rejected — "TaskRunId 'ea39fc66e58c5d1beaec1b40e20625f7' is not tsk- and 40 hex digits"; glue__s3.export-labels-writes-the-union-of-two-appended-label-imports — "first import TaskRunId '6104cf27a66735f67547fcd55d959332' is not tsk- and 40 hex digits".
Cause 3: glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3 — "SystemLogsUrl path under its system segment does not name jobs/<job>/jobRun/<run id>"; glue__s3.fgac-session-system-logs-url-downloads-the-logs-object-from-s3 — "... does not name sessions/<session id>".
Cause 4: glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected — "expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'content-length': '2', ...}}".
Cause 5: glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result — job run ended 'FAILED': "ModuleNotFoundError: No module named 'awsgluedq'".

## Steps to Reproduce
Replay the checks in trace_ids. Minimal repros: glue.update_table(DatabaseName=..., TableInput=..., UpdateOpenTableFormatInput={'UpdateIcebergInput': ...}) — the emulator answers NotImplemented; glue.create_table(..., OpenTableFormatInput={'IcebergInput': {...}}) with a Location in a bucket that was never created — the emulator answers 200; run an ETL script importing awsgluedq.
