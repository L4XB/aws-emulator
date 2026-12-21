Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-rds-load-from-s3-role-missing-read-policy-negative rds__s3.cli-rds-add-role-to-db-instance-then-verify-s3-access rds__s3.cli-rds-export-task-status-poll-until-complete rds__s3.cli-rds-remove-role-from-db-instance-then-import-fails-negative rds__s3.rds-export-task-parquet-format-schema-preserved rds__s3.rds-export-task-partial-table-list-positive rds__s3.rds-export-task-respects-s3-prefix-positive rds__s3.rds-export-task-writes-to-s3-positive rds__s3.rds-postgres-aws-s3-extension-import-positive rds__s3.rds-s3-export-query-export-to-s3-positive rds__s3.rds-s3-import-feature-name-mismatch-negative rds__s3.rds-s3-import-load-data-from-s3-positive rds__s3.rds-s3-import-missing-role-association-negative rds__s3.rds-s3-import-role-missing-s3-getobject-negative rds__s3.rds-s3-import-role-removed-during-operation-negative rds__s3.rds-s3-import-role-trust-missing-rds-principal-negative rds__s3.rds-start-export-task-writes-objects-to-s3-positive rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative rds__s3.deploy-rds-instance-missing-associated-role-negative
Issue-Key: rds__s3.cfn-rds-load-from-s3-role-missing-read-policy-negative|run#21|PublishedUrlRejected|host, port = ctx.endpoint_host(endpoint["Endpoint"], int(endpoint["Port"]))
Issue-Key: rds__s3.cli-rds-add-role-to-db-instance-then-verify-s3-access|run#21|PublishedUrlRejected|endpoint_address_dial, endpoint_port_dial = ctx.endpoint_host(endpoint["Address"], int(endpoint["Port"]))
Issue-Key: rds__s3.cli-rds-export-task-status-poll-until-complete|_mysql_exec#11|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds__s3.cli-rds-remove-role-from-db-instance-then-import-fails-negative|run#19|PublishedUrlRejected|endpoint_address_dial, endpoint_port_dial = ctx.endpoint_host(endpoint["Address"], int(endpoint["Port"]))
Issue-Key: rds__s3.rds-export-task-parquet-format-schema-preserved|run#10|PublishedUrlRejected|endpoint_dial, port_dial = ctx.endpoint_host(endpoint, int(port))
Issue-Key: rds__s3.rds-export-task-partial-table-list-positive|run#9|PublishedUrlRejected|endpoint_dial, port_dial = ctx.endpoint_host(endpoint, int(port))
Issue-Key: rds__s3.rds-export-task-respects-s3-prefix-positive|_mysql_exec#9|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds__s3.rds-export-task-writes-to-s3-positive|_seed_table_data#10|PublishedUrlRejected|host, port = ctx.endpoint_host(host, port)
Issue-Key: rds__s3.rds-postgres-aws-s3-extension-import-positive|_postgres_import_from_s3#9|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds__s3.rds-s3-export-query-export-to-s3-positive|_create_postgres_instance#6|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds__s3.rds-s3-import-feature-name-mismatch-negative|_create_postgres_instance#7|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds__s3.rds-s3-import-load-data-from-s3-positive|_create_postgres_instance#10|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds__s3.rds-s3-import-missing-role-association-negative|_create_postgres_instance#7|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds__s3.rds-s3-import-role-missing-s3-getobject-negative|run#12|PublishedUrlRejected|endpoint_dial, port_dial = ctx.endpoint_host(endpoint, int(port))
Issue-Key: rds__s3.rds-s3-import-role-removed-during-operation-negative|_create_postgres_instance#8|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds__s3.rds-s3-import-role-trust-missing-rds-principal-negative|_create_postgres_instance#8|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Key: rds__s3.rds-start-export-task-writes-objects-to-s3-positive|_mysql_exec#8|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Key: rds__s3.deploy-rds-instance-missing-associated-role-negative|_poll_until#29|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8

# rds__s3: 2 causes — RDS S3 import/export checks cannot open a SQL session because Endpoint.Address is an unserved *.rds.amazonaws.com host, and two CFN-deployed RDS+S3 stacks never finish inside the check budget

> _Note: this issue was identified against the code base at commit `1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Two net-new root causes in this service's checks.

Cause 1 of 2: the DB instance's published Endpoint.Address is a synthesized `<identifier>.<12-char-label>.<region>.rds.amazonaws.com` host the emulator does not serve, so no SQL session can be opened and the whole RDS<->S3 import/export surface that is driven through SQL (aws_s3 extension, LOAD DATA FROM S3, SELECT INTO OUTFILE S3, and the row verification after an export) cannot be exercised. Failing checks: rds__s3.cfn-rds-load-from-s3-role-missing-read-policy-negative, rds__s3.cli-rds-add-role-to-db-instance-then-verify-s3-access, rds__s3.cli-rds-export-task-status-poll-until-complete, rds__s3.cli-rds-remove-role-from-db-instance-then-import-fails-negative, rds__s3.rds-export-task-parquet-format-schema-preserved, rds__s3.rds-export-task-partial-table-list-positive, rds__s3.rds-export-task-respects-s3-prefix-positive, rds__s3.rds-export-task-writes-to-s3-positive, rds__s3.rds-postgres-aws-s3-extension-import-positive, rds__s3.rds-s3-export-query-export-to-s3-positive, rds__s3.rds-s3-import-feature-name-mismatch-negative, rds__s3.rds-s3-import-load-data-from-s3-positive, rds__s3.rds-s3-import-missing-role-association-negative, rds__s3.rds-s3-import-role-missing-s3-getobject-negative, rds__s3.rds-s3-import-role-removed-during-operation-negative, rds__s3.rds-s3-import-role-trust-missing-rds-principal-negative, rds__s3.rds-start-export-task-writes-objects-to-s3-positive.
  AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json), com.amazonaws.rds#Endpoint — `Address` is "Specifies the DNS address of the DB instance", `Port` is "Specifies the port that the database engine is listening on", and the shape "represents the information you need to connect to an Amazon RDS DB instance". On AWS that address resolves to the live engine listener; recorded behavior: each check reads Endpoint.Address/Port and opens a MySQL or PostgreSQL session to run the S3 import/export SQL.
  Emulator: publishes an AWS-shaped public hostname it is not reached on, so the published target is refused before any connection: `simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address`. That sentence is the fixed requirement text; the identifier, label, region and port in it are per-run values from the request and the emulator's state.
  Why: a client that follows the documented RDS-to-S3 flow (associate an IAM role, then run the engine's S3 import/export SQL) can never reach the engine, so neither the positive data movement nor the permission-boundary refusals it is supposed to raise can be observed.
  Fix: the DB-instance endpoint projection in the rds service (the component that mints Endpoint.Address at CreateDBInstance and answers DescribeDBInstances) must publish an own host of the emulator with an engine listener bound to Endpoint.Port.
  Traces: the 17 check ids listed above, all failing in context.py endpoint_host with PublishedUrlRejected.

Cause 2 of 2: two CloudFormation-deployed RDS+S3 scenarios never reach a terminal state inside the check's budget, so the export-permission refusals they assert are never reached. Failing checks: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative ("the check timed out: its process outlived its 60s budget and was killed"), rds__s3.deploy-rds-instance-missing-associated-role-negative ("Check timed out after 60.0s").
  AWS: recorded behavior only — the recording deploys a stack carrying an S3 bucket, an IAM role, a KMS key and an AWS::RDS::DBInstance, takes a manual snapshot, and then asserts StartExportTask is refused synchronously with InvalidS3BucketFault and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text; <bucket> is the bucket name from the request), with the control stack and the positive control completing promptly. Nothing in the model bounds the wait; what the recording shows is that each stage settles.
  Emulator: neither check's body ever returns — both processes are killed at their 60 s budget with no assertion reached, i.e. a stage of the deploy/snapshot/export sequence never advances to a terminal state.
  Why: a client that deploys an RDS resource through CloudFormation and then drives an export never gets a stack or an export task it can act on; the scenario hangs instead of failing or succeeding.
  Fix: the CloudFormation resource handling for AWS::RDS::DBInstance stacks and the StartExportTask/DescribeExportTasks state machine in the rds service — a deployed stack and a started export must each reach a terminal state.
  Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative, rds__s3.deploy-rds-instance-missing-associated-role-negative.

Related open issues, named rather than assumed to cover these: 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md (same non-settling symptom, but it carries only rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative), 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md (the snapshot-export family) and 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md (endpoint published as 127.0.0.1). The suite marks none of the 19 checks above as owned.

## Evidence
Cause 1 — expected (AWS): DescribeDBInstances publishes an Endpoint.Address that resolves to the engine; a psql/mysql client connects and runs the aws_s3 / LOAD DATA FROM S3 / SELECT INTO OUTFILE S3 statements.
Actual (emulator), identical for all 17 checks:
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.us-west-2.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

Cause 2 — expected (AWS): the stack deploy, the manual snapshot and the StartExportTask refusal/acceptance each settle, and the check asserts InvalidS3BucketFault with the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
Actual (emulator):
  rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — "the check timed out: its process outlived its 60s budget and was killed"
  rds__s3.deploy-rds-instance-missing-associated-role-negative — "Check timed out after 60.0s"
No assertion was reached in either; the per-run budget value is not a requirement, the non-termination is.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: create a DB instance (mysql or postgres) with a DB subnet group, wait for "available", read DBInstance.Endpoint.Address/Port from DescribeDBInstances and try to open a SQL session there — the host is a *.rds.amazonaws.com name the emulator does not serve. Replay e.g. rds__s3.rds-s3-import-load-data-from-s3-positive or rds__s3.rds-export-task-writes-to-s3-positive to confirm.
3. Cause 2: replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative and rds__s3.deploy-rds-instance-missing-associated-role-negative; both processes run past their budget without reaching an assertion. Deploy the same template (S3 bucket + IAM role + KMS key + AWS::RDS::DBInstance) with CreateStack and poll DescribeStacks/DescribeStackEvents, then StartExportTask against a nonexistent bucket, to see which stage never settles.
