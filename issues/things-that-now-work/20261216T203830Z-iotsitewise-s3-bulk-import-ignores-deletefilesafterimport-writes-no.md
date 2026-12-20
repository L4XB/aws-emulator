Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotsitewise__s3.bulk-import-delete-files-after-import-removes-only-its-source iotsitewise__s3.bulk-import-non-csv-row-rejected-into-s3-error-report iotsitewise__s3.bulk-import-two-file-formats-rejected-and-source-kept
Issue-Key: iotsitewise__s3.bulk-import-delete-files-after-import-removes-only-its-source|run#41|AssertionError|assert status == 404, f"HeadObject on the purged source answered {status!r}, expected 404"
Issue-Key: iotsitewise__s3.bulk-import-non-csv-row-rejected-into-s3-error-report|run#43|AssertionError|assert len(reports) == 1, f"objects under the error prefix: {len(reports)}, expected 1"
Issue-Key: iotsitewise__s3.bulk-import-two-file-formats-rejected-and-source-kept|_refusal#36|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {answer!r}")
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iotsitewise#AWSIoTSiteWise com.amazonaws.s3#AmazonS3
Issue-Commit: b8a141416efd2dfbe5066a53ab27fe0d8c5a13de

# iotsitewise + s3: bulk import ignores deleteFilesAfterImport, writes no error report to errorReportLocation, and accepts a two-format jobConfiguration

> _Note: this issue was identified against the code base at commit `b8a141416efd2dfbe5066a53ab27fe0d8c5a13de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBulkImportJob

## Description
This issue bundles 3 distinct root causes in the IoT SiteWise bulk-import job's interaction with S3. A fixer must close ALL THREE before submitting; each cause names its own failing checks.

Cause 1 of 3: deleteFilesAfterImport=true does not remove the imported source object from S3.
AWS: when a bulk import job created with deleteFilesAfterImport=true reaches COMPLETED, every object named in its files list is deleted from its bucket, so HeadObject on that key answers 404; a job created with deleteFilesAfterImport=false leaves its own source object untouched, and no job touches another job's source (Smithy: CreateBulkImportJob.deleteFilesAfterImport, boolean; the deletion is documented behavior, the 404 is recorded behavior).
Emulator: the job reaches COMPLETED and DescribeBulkImportJob echoes deleteFilesAfterImport=true, but HeadObject on the purged source still answers 200 — the object is never deleted. The same gap shows at the end of the two-format check, which expects the csv-only job's source to be gone.
Why: a client that uses deleteFilesAfterImport as its drop-box cleanup re-imports the same file on the next run (duplicating points) or grows the staging prefix without bound, and cannot distinguish "imported and cleared" from "imported and still pending" by listing the bucket, which is the only signal the option provides.
Fix: the bulk-import job executor must, on successful completion of a job whose deleteFilesAfterImport is true, delete each file it imported from S3 (through the job role), and must leave the sources of jobs with the flag false in place.
Traces: iotsitewise__s3.bulk-import-delete-files-after-import-removes-only-its-source.

Cause 2 of 3: no error report object is written under errorReportLocation for rows the job could not process.
AWS: errorReportLocation (bucket + prefix, both required) is where the job saves the rows it rejected. A CSV file holding one well-formed row and one row that is not CSV at all ends COMPLETED_WITH_FAILURES and the job writes exactly one object under <prefix>, keyed "<prefix><jobName>_...", whose content is one line per rejected row: the row exactly as it appeared in the source, then ",partialEntry,Unable to process row." — the trailing reason is fixed text and the row is the variable part. The good row is still ingested and the source is kept when deleteFilesAfterImport is false (Smithy: ErrorReportLocation.bucket @length 3-63 required, prefix required; the report layout and the reason text are recorded behavior).
Emulator: the job does end COMPLETED_WITH_FAILURES, but the error prefix stays empty — ListObjectsV2 under the prefix returns 0 objects after polling for 120 s.
Why: COMPLETED_WITH_FAILURES is the only thing the client learns; which rows failed and why is reported ONLY through this object, so an operator has no way to repair and resubmit the rejected rows, and automated pipelines that diff the report against the source see every row as accepted.
Fix: the bulk-import job executor's error-reporting path — write the rejected rows to <errorReportLocation.bucket>/<prefix><jobName>_<...> through the job role as part of settling the job.
Traces: iotsitewise__s3.bulk-import-non-csv-row-rejected-into-s3-error-report.

Cause 3 of 3: CreateBulkImportJob accepts a jobConfiguration.fileFormat naming two formats instead of refusing it.
AWS: FileFormat is a one-of: exactly one of csv/parquet/mp4/annotation may be stated. A request whose fileFormat carries both csv and parquet is refused with HTTP 400 InvalidRequestException and the fixed message "Job configuration must contain one job format."; no job is created (the refused jobName never appears in ListBulkImportJobs) and the S3 source is left in place despite deleteFilesAfterImport=true (Smithy: JobConfiguration.fileFormat -> FileFormat with members csv, parquet, mp4, annotation; CreateBulkImportJob errors include InvalidRequestException, client, httpError 400; the one-of rule and the message are documented/recorded behavior).
Emulator: answers HTTP 202 with a minted jobId and jobStatus PENDING — the two-format request creates a job.
Why: a client sending an ambiguous configuration gets a running job whose actual parse format is whatever the emulator picked, instead of a request error; the job then consumes (and, with deleteFilesAfterImport, could remove) a source file AWS never would have read.
Fix: the fileFormat one-of validation in the CreateBulkImportJob handler, before the job record is created.
Traces: iotsitewise__s3.bulk-import-two-file-formats-rejected-and-source-kept.

## Evidence
Cause 1 — two jobs over two sources under incoming/, one with deleteFilesAfterImport=true and one false; both ended COMPLETED and DescribeBulkImportJob echoed the flag each was created with, yet HeadObject on the purged source answered 200 after polling to the 120 s budget: "HeadObject on the purged source answered 200, expected 404".
Cause 2 — CreateBulkImportJob(files=[batch/mixed.csv], errorReportLocation={bucket, prefix:'report/'}, fileFormat={csv:{columnNames:[ASSET_ID, PROPERTY_ID, DATA_TYPE, TIMESTAMP_SECONDS, VALUE]}}, adaptiveIngestion=true, deleteFilesAfterImport=false) over a file whose second line is a JSON object ended COMPLETED_WITH_FAILURES, but ListObjectsV2(Prefix='report/') returned nothing: "objects under the error prefix: 0, expected 1". Expected one key starting 'report/<jobName>_' holding exactly ['<the JSON line>,partialEntry,Unable to process row.'].
Cause 3 — CreateBulkImportJob with jobConfiguration={'fileFormat': {'csv': {'columnNames': [...]}, 'parquet': {}}} answered HTTP 202 {'jobId': '<uuid>', 'jobName': '<name>', 'jobStatus': 'PENDING'}; expected ('InvalidRequestException', 'Job configuration must contain one job format.') with no job created. The job id, names and bucket are per-run values.

## Steps to Reproduce
1. CreateBucket; CreateRole trusted by iotsitewise.amazonaws.com with s3:GetObject/PutObject/DeleteObject/ListBucket/GetBucketLocation on that bucket; CreateAssetModel with a DOUBLE measurement property; CreateAsset; wait ACTIVE.
2. Cause 1: PutObject two CSV rows as two keys under incoming/; CreateBulkImportJob for one with deleteFilesAfterImport=true and for the other with false (csv fileFormat, adaptiveIngestion=true); wait for both COMPLETED; HeadObject the purged key (expect 404) and GetObject the kept key (expect unchanged).
3. Cause 2: PutObject a file whose first line is a valid CSV row and whose second line is a JSON object; CreateBulkImportJob with errorReportLocation={bucket, prefix:'report/'} and deleteFilesAfterImport=false; wait for COMPLETED_WITH_FAILURES; ListObjectsV2 under 'report/' and read the single object.
4. Cause 3: with botocore parameter_validation disabled, CreateBulkImportJob whose jobConfiguration.fileFormat states BOTH csv and parquet; then ListBulkImportJobs and GetObject the source key.
