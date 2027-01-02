Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key
Issue-Key: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key|run#36|AssertionError|assert time.monotonic() < deadline, f"build still {build.get('currentPhase')!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.kms#TrentService
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# codebuild__kms: a build whose buildspec declares a report group never leaves currentPhase QUEUED, so no report is ingested and no SSE-KMS report export is ever written

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: StartBuild on a NO_SOURCE project whose buildspec declares a `reports:` block for a TEST report group with an S3 exportConfig returns a build that stays in currentPhase QUEUED forever, so the report-export path (report ingestion -> raw-file upload to the group's S3 destination -> SSE-KMS sealing under the group's customer key) is never reachable.

AWS: Smithy (com.amazonaws.codebuild#Build) models `buildStatus` as StatusType with terminal values SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED plus the transient IN_PROGRESS, and `buildComplete` (Boolean, default false) as "Whether the build is complete. True if complete; otherwise, false" — i.e. a started build is required to progress out of its queued/in-progress state and set buildComplete=true. Beyond that, recorded behavior only: the recording shows a build started on such a project reaching buildComplete=true with buildStatus 'SUCCEEDED', Build.reportArns carrying exactly one report ARN, the report group's raw JUnit XML landing as exactly one object under the group's s3Destination path (bucket + path 'exports', packaging NONE), that object answering HeadObject with ServerSideEncryption 'aws:kms' and SSEKMSKeyId equal to the report group's configured encryptionKey ARN, and BatchGetReports echoing the group's exportConfig.s3Destination bucket and encryptionKey (Smithy: ReportExportConfig.exportConfigType 'S3', S3ReportExportConfig.bucket/path/packaging/encryptionKey/encryptionDisabled). The export is additionally required to be written by the project's serviceRole: the bucket carries a Deny on s3:PutObject for every principal whose aws:PrincipalArn is not the service role, so an object that lands proves the service role wrote it.

Emulator: BatchGetBuilds keeps answering currentPhase 'QUEUED' with buildComplete never set, until the check's deadline expires (harness: AssertionError: build still 'QUEUED'). Because the build never completes, reportArns is never populated, nothing is ever uploaded under exports/, and neither the SSE-KMS sealing (expected ('aws:kms', <report group key ARN>)) nor the service-role-only write path can be observed at all. The setup calls on the path all succeeded — kms:CreateKey, s3:CreateBucket/PutBucketPolicy (the Deny is enforced: a write by the check's own principal is correctly refused with AccessDenied and the message "User: <caller arn> is not authorized to perform: s3:PutObject on resource: \"arn:aws:s3:::<bucket>/<key>\" with an explicit deny in a resource-based policy", where only the principal ARN, bucket and key are request/state values), iam:CreateRole/PutRolePolicy, and codebuild:CreateReportGroup with the S3 exportConfig — only the build's progression diverges.

Why: any client that starts a build and waits for it — the normal CodeBuild contract, and what every CI integration does — waits forever. No report is ever created for the group, BatchGetReports returns nothing for the build, and a consumer that reads exported raw results out of the group's S3 destination (or relies on them being sealed under its own KMS key) sees an empty prefix and cannot distinguish that from a build that produced no tests.

Fix: the build execution/state machine behind StartBuild and BatchGetBuilds — phase progression out of QUEUED to a terminal buildStatus with buildComplete=true — and, downstream of it, the buildspec `reports:` ingestion that must populate Build.reportArns and write the report group's raw export to its s3Destination with SSE-KMS under S3ReportExportConfig.encryptionKey.

Note: this is the same QUEUED symptom family as the open issues 20270101T084352Z-codebuild-startbuild-builds-never-leave-queued-in-progress.md, 20261229T160451Z-codebuild-kms-codebuild-a-build-on-a-project-whose-encryptionkey.md and 20270101T084352Z-codebuild-iam-a-build-started-under-an-iam.md; none of them carries this check's replay key, so the report-export-under-customer-key path is filed here.

Traces: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key

## Evidence
Expected (recording): codebuild:BatchGetBuilds -> buildComplete true, buildStatus 'SUCCEEDED'; build.reportArns has exactly one ARN; s3:ListObjectsV2 under '<bucket>/exports/' -> exactly one key; s3:HeadObject on it -> (ServerSideEncryption, SSEKMSKeyId) == ('aws:kms', '<the report group's encryptionKey ARN>'); s3:GetObject body == the buildspec's JUnit XML; codebuild:BatchGetReports -> exportConfig.s3Destination.bucket == '<bucket>' and .encryptionKey == '<key arn>'.
Actual (emulator): codebuild:BatchGetBuilds keeps returning currentPhase 'QUEUED' with buildComplete unset past the deadline — AssertionError: build still 'QUEUED' (check_codebuild__kms_report_export_is_written_by_the_project_service_role_under_the_customer_key.py line 220). reportArns, the exports/ object, its SSE-KMS headers and the report's exportConfig are all unreachable.

## Steps to Reproduce
1. kms:CreateKey.
2. s3:CreateBucket <bucket>; s3:PutBucketPolicy denying s3:PutObject on arn:aws:s3:::<bucket>/* for every principal whose aws:PrincipalArn is not the service role ARN.
3. iam:CreateRole trusted by codebuild.amazonaws.com; iam:PutRolePolicy granting codebuild:CreateReport/UpdateReport/BatchPutTestCases on the report group, s3:PutObject on the bucket, and kms:GenerateDataKey/Encrypt/Decrypt on the key.
4. codebuild:CreateReportGroup type=TEST with exportConfig {exportConfigType: S3, s3Destination: {bucket: <bucket>, path: 'exports', packaging: NONE, encryptionKey: <key arn>, encryptionDisabled: false}}.
5. codebuild:CreateProject with source NO_SOURCE whose buildspec writes a JUnit XML file and declares a `reports:` entry keyed by the report group ARN (file-format JUNITXML), artifacts NO_ARTIFACTS, serviceRole = the role above.
6. codebuild:StartBuild, then poll codebuild:BatchGetBuilds — currentPhase stays 'QUEUED' and buildComplete is never set.
7. s3:ListObjectsV2 Prefix='exports/' — empty; no export object exists to HeadObject.
