Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none
Issue-Key: codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role|run#33|AssertionError|assert keys == [f"raw/{name}/TEST/{name}-{report_uuid}/{name}-raw/unit.xml"], (
Issue-Key: codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none|run#40|AssertionError|assert keys == [key], f"bucket holds {sorted(keys)!r}; expected the S3 group's file {key!r} alone"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.s3#AmazonS3
Issue-Commit: f0c6643bbec37ac1173782226668f77e636c20b0

# codebuild__s3: a report group with an S3 export configuration and packaging NONE writes no raw result file to the export bucket

> _Note: this issue was identified against the code base at commit `f0c6643bbec37ac1173782226668f77e636c20b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
1 cause.

Cause 1 of 1: a build that writes a report into a report group whose exportConfig is {exportConfigType: 'S3', s3Destination: {bucket, path, packaging: 'NONE'}} creates the report and reports SUCCEEDED, but no object is ever written to the export bucket.

AWS: Smithy: ReportGroup.exportConfig -> ReportExportConfig {exportConfigType (enum ReportExportConfigType: S3|NO_EXPORT), s3Destination -> S3ReportExportConfig {bucket (NonEmptyString @length min 1), bucketOwner, path, packaging (enum ReportPackagingType: ZIP|NONE), encryptionKey, encryptionDisabled}}. S3ReportExportConfig.packaging documents the behavior directly: "NONE: CodeBuild creates the raw data in the output bucket. This is the default if packaging is not specified" / "ZIP: CodeBuild creates a ZIP file with the raw data in the output bucket". Recorded behavior — after a build whose buildspec declares a `reports:` block for that group's ARN completes SUCCEEDED and BatchGetReports serves the report with exportConfig.s3Destination naming the group's bucket and path, the export bucket holds exactly one object, whose key is formed from the configured path, the report group name, the report type and the report id: `<path>/<group>/<reportType>/<group>-<report-uuid>/<group>-raw/<file>` — here `<path>`, `<group>`, `<reportType>` and `<file>` come from the request (the exportConfig path, the report group's name and type, the file named by the buildspec's `files:`) and `<report-uuid>` from the report ARN the build returns; the fixed text is the literal `-raw` suffix on the last-but-one segment and the `/` separators. The object's body is byte-for-byte the raw result file the build wrote.

Emulator: the bucket is empty. Listing under the configured prefix after the build completes (and after polling to the check's setup budget) returns [] — `AssertionError: raw export keys [], expected one file under raw/<group>/TEST/<group>-<report>/` and `AssertionError: bucket holds []; expected the S3 group's file '<path>/<group>/TEST/<group>-<uuid>/<group>-raw/junit.xml' alone`. The build itself ends SUCCEEDED and the report is created and readable, so nothing signals that the export did not happen.

Why: a client that reads its test results out of the export bucket (the documented purpose of an S3 report export) finds nothing there, while every API-level signal — build status, report ARN, the report's exportConfig — says the export succeeded. Any pipeline that archives, diffs or publishes raw CodeBuild report data from S3 silently processes zero files, and the companion assertion that the exported bytes equal the file the build wrote can never be reached.

Fix: the report-export step of the build runtime — after the report is finalized, write the raw result file(s) to the configured s3Destination under the `<path>/<group>/<reportType>/<group>-<report-uuid>/<group>-raw/` prefix for packaging NONE, through the project's service role.

Traces: codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role, codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none.

Note on existing issues: open issue 20261217T015810Z-codebuild-s3-report-group-export-configuration-report-export.md lists these two check ids under Issue-Trace-Ids, but its replay keys for them are the earlier `KeyError: 'exportConfig'` / `KeyError: 'packaging'` read-back failures (its cause 1), and its cause 2 covers only the packaging ZIP archive. Those read-backs now pass — exportConfig and s3Destination are served — and the checks fail further on, at the S3 write for packaging NONE, which the replay report does not report as owned. This issue carries that remaining cause and its current replay keys.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), heading codebuild__s3, 14/23 passed. The two checks not owned by an open issue both fail on the same empty export bucket:

- codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role, in run(): `assert keys == [f"raw/{name}/TEST/{name}-{report_uuid}/{name}-raw/unit.xml"]` -> `AssertionError: raw export keys [], expected one file under raw/<group>/TEST/<group>-<report>/`. Everything before it passed: CreateReportGroup returned arn:aws:codebuild:<region>:<account>:report-group/<name>, the build id matched '<project>:<uuid>', the build ended SUCCEEDED, it named exactly one report whose ARN matched arn:aws:codebuild:<region>:<account>:report/<group>:<uuid>, and BatchGetReports served exportConfig.s3Destination with the group's bucket and path 'raw'. Only the bucket contents diverge.

- codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none, in run(): `assert keys == [key]` -> `AssertionError: bucket holds []; expected the S3 group's file 'raw/<group>-s3/TEST/<group>-s3-<report-uuid>/<group>-s3-raw/junit.xml' alone` (the group name and uuid in that string are this run's generated values filling the key template, not requirements).

Model evidence (smithy_query on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): shapes ReportExportConfig, S3ReportExportConfig, ReportPackagingType (values ZIP, NONE); S3ReportExportConfig.packaging documents NONE as "CodeBuild creates the raw data in the output bucket" and as the default when packaging is unspecified.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an S3 bucket.
3. CreateReportGroup with type 'TEST' and exportConfig {exportConfigType: 'S3', s3Destination: {bucket: <bucket>, path: 'raw', packaging: 'NONE', encryptionDisabled: true}}.
4. Create an IAM role trusted by codebuild.amazonaws.com with s3:PutObject/GetObject/ListBucket on the bucket and codebuild:CreateReport/UpdateReport/BatchPutTestCases on the group ARN.
5. CreateProject with source {type: 'NO_SOURCE', buildspec: ...} whose buildspec writes a JUnit XML file and declares a `reports:` block keyed by the group's ARN (files: [unit.xml], base-directory: results, file-format: JUNITXML), artifacts {type: 'NO_ARTIFACTS'}, and that service role.
6. StartBuild and poll BatchGetBuilds until buildComplete — the build ends SUCCEEDED and names one report ARN.
7. BatchGetReports on that ARN — exportConfig.s3Destination correctly names the bucket and path 'raw'.
8. ListObjectsV2 on the bucket with prefix 'raw/' — it is empty. Expected exactly one key, `raw/<group>/TEST/<group>-<report-uuid>/<group>-raw/unit.xml`, whose body is byte-for-byte the XML the build wrote.
9. Re-replay the two check ids in trace_ids.
