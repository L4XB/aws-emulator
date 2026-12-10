Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.export-only-three-part-path-on-mysql-snapshot-rejected rds.point-in-time-cluster-restore-reserved-tag-key-rejected rds.public-access-in-vpc-without-internet-gateway-rejected rds.log-file-portion-rejects-the-instance-arn-as-its-identifier rds.cluster-snapshot-reports-source-cluster-members-once-available rds.ip-ranges-json-publishes-valid-cidr-prefixes-with-their-region-and-service rds.truststore-bundles-parse-as-rds-cas-and-an-absent-bundle-path-is-refused rds.log-file-tail-read-returns-the-newest-entries-in-write-order
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.export-only-three-part-path-on-mysql-snapshot-rejected|_refusal#35|AssertionError|raise AssertionError(f"expected a refusal, the export started with status {answer.get('Status')!r}")
Issue-Key: rds.point-in-time-cluster-restore-reserved-tag-key-rejected|run#15|AssertionError|raise AssertionError(f"a restore tagged aws:owner was accepted: {made.get('Status')!r}")
Issue-Key: rds.public-access-in-vpc-without-internet-gateway-rejected|_error#8|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: rds.log-file-portion-rejects-the-instance-arn-as-its-identifier|run#26|AssertionError|assert got == ("InvalidParameterValue", _TOO_LONG, 400), (
Issue-Key: rds.cluster-snapshot-reports-source-cluster-members-once-available|run#23|AssertionError|assert observed == expected, f"the available snapshot reports {observed!r}, expected {expected!r}"
Issue-Key: rds.ip-ranges-json-publishes-valid-cidr-prefixes-with-their-region-and-service|run#2|AssertionError|assert resp.status_code == 200, f"ip-ranges.json answered {resp.status_code}"
Issue-Key: rds.truststore-bundles-parse-as-rds-cas-and-an-absent-bundle-path-is-refused|_fetch#2|EgressRefused|return requests.get(_HOST + path, verify=ctx.http_verify, timeout=30)
Issue-Key: rds.log-file-tail-read-returns-the-newest-entries-in-write-order|run#10|FeatureNotSupported|conn.execute(
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 8f8710677a076293b75df2e173e9325b9c8a9715

# rds: 8 net-new causes — three refusals AWS makes are not made (ExportOnly depth, reserved aws: tag key, public access without an internet gateway), a log-portion length refusal is a 404, a cluster snapshot invents its VpcId, ip-ranges.json and the RDS truststore are unserved, and the served PostgreSQL engine cannot run FOR in a code block

> _Note: this issue was identified against the code base at commit `8f8710677a076293b75df2e173e9325b9c8a9715`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Eight net-new root causes on ONE service (rds), found by replaying simparity-behavioral-aws-v1 against the emulator built from this checkout. None of the eight failing checks was marked ALREADY FILED (stub-blocked) or OWNED by an open issue. A fixer must close all EIGHT causes before submitting.

Cause 1 of 8: StartExportTask accepts a three-part ExportOnly path on a MySQL-family snapshot and starts an export AWS refuses.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask(ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId required; S3Prefix, ExportOnly: StringList) -> ExportTask, with InvalidExportOnlyFault among its errors. For a MySQL / Aurora MySQL snapshot an ExportOnly entry may name a database ('db') or a table ('db.table') only — the three-part 'database.schema.table' form belongs to the PostgreSQL families. Recorded behavior: the request is refused with HTTP 400, error code InvalidParameterValue and the message '<path> isn\'t a valid table path.' — fixed text " isn't a valid table path." after one variable part, the offending ExportOnly entry copied from the request — and NO export task is created (DescribeExportTasks for that identifier lists nothing).
Emulator: accepts the request and answers an ExportTask in Status 'STARTING', so the export proceeds and the task exists.
Why: a client exporting an Aurora MySQL snapshot with a PostgreSQL-shaped path gets a task that AWS would never have started; it then polls a task that cannot produce the requested objects, and the mistake surfaces (if at all) much later as a failed export instead of as a synchronous parameter error.
Fix: the StartExportTask handler's ExportOnly validation in the rds crate — resolve the snapshot's engine family and refuse an entry with more path components than that family allows, with AWS's code and sentence, before any task is recorded.
Traces: rds.export-only-three-part-path-on-mysql-snapshot-rejected.

Cause 2 of 8: RestoreDBClusterToPointInTime accepts a Tags entry whose key carries the reserved 'aws:' prefix.
AWS: Smithy models RestoreDBClusterToPointInTime with Tags: TagList; no modelled error covers tagging, so the reserved-prefix rule is enforced with the query-protocol common error InvalidParameterValue at HTTP 400 and the message 'Tag keys cannot start with the reserved prefix "aws:".' — fixed text with no variable parts. The restore does not happen: the target cluster identifier is afterwards unknown (DBClusterNotFoundFault 'DBCluster <id> not found.'), while the identical restore with an unreserved key succeeds and carries the tags.
Emulator: performs the restore — the call returns a DBCluster in Status 'creating' carrying the aws:-prefixed tag — so the refusal never happens and a cluster exists that AWS would not have created.
Why: a client (or an IaC layer) that leaks an AWS-reserved tag key is silently allowed to create resources carrying system-namespace tags, which AWS reserves for itself; the same template then fails against real AWS, and the emulator's state cannot be reproduced there.
Fix: the tag validation shared by the restore handlers in the rds crate (RestoreDBClusterToPointInTime and its siblings that accept Tags/TagSpecifications) — reject any key beginning 'aws:' with InvalidParameterValue and AWS's sentence, before the cluster is recorded.
Traces: rds.point-in-time-cluster-restore-reserved-tag-key-rejected.

Cause 3 of 8: CreateDBInstance and ModifyDBInstance accept PubliclyAccessible=true for a DB subnet group whose VPC has no internet gateway.
AWS: Smithy models CreateDBInstance (PubliclyAccessible: BooleanOptional, DBSubnetGroupName) and ModifyDBInstance with InvalidVPCNetworkStateFault (awsQueryError code InvalidVPCNetworkStateFault, HTTP 400) among their errors. A publicly accessible instance in a VPC with no attached internet gateway is refused with that code and the message 'Cannot create a publicly accessible DBInstance. The specified VPC has no internet gateway attached.Update the VPC and then try again' — fixed text with no variable parts (the missing space before 'Update' is AWS's own). No instance is created (DescribeDBInstances answers DBInstanceNotFound), the same request with PubliclyAccessible=false succeeds, and a later ModifyDBInstance(PubliclyAccessible=true, ApplyImmediately=true) on that instance is refused the same way while the instance stays PubliclyAccessible=false and 'available'.
Emulator: the publicly accessible create SUCCEEDS — it answers a DBInstance in Status 'creating', placed in the gateway-less subnet group — so neither the create-time nor the modify-time network-state check exists.
Why: a client is told a database is reachable from the internet when the VPC cannot route to it; the defect masks a real misconfiguration that AWS reports synchronously, and public-exposure checks built on this refusal silently pass.
Fix: the CreateDBInstance and ModifyDBInstance handlers' network validation in the rds crate — when PubliclyAccessible is true, resolve the DB subnet group's VPC and verify an attached internet gateway, refusing with InvalidVPCNetworkStateFault and AWS's sentence.
Traces: rds.public-access-in-vpc-without-internet-gateway-rejected.

Cause 4 of 8: DownloadDBLogFilePortion treats an over-long DBInstanceIdentifier as an absent instance instead of an invalid parameter.
AWS: Smithy models DownloadDBLogFilePortion(DBInstanceIdentifier, LogFileName required; Marker, NumberOfLines) with DBInstanceNotFoundFault (404), DBInstanceNotReadyFault (400) and DBLogFileNotFoundFault (404). A DBInstanceIdentifier longer than 63 characters — e.g. the instance's own ARN passed where the identifier belongs — fails the identifier LENGTH rule before any lookup: HTTP 400, code InvalidParameterValue, message 'The parameter DBInstanceIdentifier is not a valid identifier because it is longer than 63 characters.' — fixed text naming the member and the 63-character limit, no per-request values.
Emulator: performs the lookup first and answers HTTP 404 DBInstanceNotFound 'DBInstance not found: <the ARN>' — the wrong status, the wrong code, and a message echoing the rejected value.
Why: a client that mistakenly passes an ARN is told the database does not exist rather than that the parameter is malformed, so retry/not-found handling (e.g. treating 404 as 'deleted') takes the wrong branch and the real mistake is hidden.
Fix: the DownloadDBLogFilePortion handler's input validation in the rds crate — apply the DBInstanceIdentifier length rule before resolving the instance, with AWS's code, status and sentence.
Traces: rds.log-file-portion-rejects-the-instance-arn-as-its-identifier.

Cause 5 of 8: an available DB cluster snapshot reports an invented VpcId instead of the VPC of the source cluster's DB subnet group.
AWS: DescribeDBClusterSnapshots returns DBClusterSnapshot records whose VpcId is the VPC the source cluster sits in — the VPC of the DB subnet group the cluster was created with, i.e. an EC2 VPC id that DescribeVpcs / the subnet group's own DBSubnetGroup.VpcId also report. Recorded behavior: every other member of the available snapshot (identifier, source cluster identifier, ARN, SnapshotType, Engine, EngineVersion, MasterUsername, DbClusterResourceId, StorageEncrypted, PercentProgress=100) matches the source cluster, and so does VpcId.
Emulator: reports a VpcId of its own invention (a 'vpc-' id matching no VPC the EC2 surface knows), while every other asserted member of the same snapshot is correct. This is the same self-invented-VPC fault the open issue 20261127T125651Z-ec2-rds-rds-invents-its-own-vpc-and.md reports under the ec2__rds heading, which owns two checks there; this rds-heading check was NOT reported owned by it and the snapshot projection is a separate read path.
Why: a client correlating a snapshot with its network — choosing a subnet group for a restore, or auditing which VPC a backup belongs to — reads an id that exists nowhere in the account, so the lookup fails or matches nothing.
Fix: the DBClusterSnapshot projection in the rds crate (the CreateDBClusterSnapshot / DescribeDBClusterSnapshots handlers and the snapshot state they read) — carry the VpcId of the source cluster's DB subnet group rather than generating one.
Traces: rds.cluster-snapshot-reports-source-cluster-members-once-available.

Cause 6 of 8: the published AWS IP-range document is not served — ip-ranges.json answers 404.
AWS: recorded behavior only (no Smithy model covers it; it is a static HTTPS document, not an API operation). GET of the public ip-ranges.json answers HTTP 200 with a JSON body carrying syncToken, a createDate of the form YYYY-MM-DD-HH-MM-SS, a prefixes array whose entries each carry ip_prefix plus region, service and network_border_group, and an ipv6_prefixes array whose entries carry ipv6_prefix plus the same three labels; the service values are upper-case codes and each CIDR parses in its own address family.
Emulator: answers HTTP 404 for the document, so nothing can be parsed and the check stops at its first assertion.
Why: a client that resolves which CIDRs belong to RDS in a Region — to build a security-group rule or an egress allow-list — gets nothing, and any code path that treats a non-200 as a transient error retries forever.
Fix: the static-document surface the emulator serves alongside the RDS API — serve ip-ranges.json at its published path with the recorded envelope (syncToken, createDate, prefixes, ipv6_prefixes) and per-entry region/service/network_border_group labels.
Traces: rds.ip-ranges-json-publishes-valid-cidr-prefixes-with-their-region-and-service.

Cause 7 of 8: the RDS CA truststore host is not served at all, so no CA bundle can be fetched and the absent-path refusal cannot be observed.
AWS: recorded behavior only (a static HTTPS document set published by the RDS guide, not an API operation). GET of the global bundle and of a Region bundle under truststore.pki.rds.amazonaws.com answers HTTP 200 with a PEM body whose blocks all parse as X.509 certificates, each subject carrying exactly one CN beginning 'Amazon RDS ' and BasicConstraints.ca=true; a bundle path that does not exist is refused rather than served.
Emulator: serves no address for that host at all — the run is cut off with 'CapabilityNotOffered: the target serves no address for truststore.pki.rds.amazonaws.com' and an egress refusal, i.e. the emulator announces/offers no endpoint for a host it is responsible for while the client may reach only the emulator.
Why: a client configuring TLS verification for an RDS connection — every driver that pins the Amazon RDS CA bundle — cannot obtain the bundle, so either verification is switched off or the connection cannot be made at all.
Fix: the static-document surface the emulator serves alongside the RDS API — serve the global and per-Region RDS CA bundles as PEM under the published truststore host and paths, and refuse an unknown bundle path instead of leaving the host unserved.
Traces: rds.truststore-bundles-parse-as-rds-cas-and-an-absent-bundle-path-is-refused.

Cause 8 of 8: the served PostgreSQL engine behind a DB instance cannot run a FOR loop in a code block.
AWS: recorded behavior only (the PostgreSQL dialect a postgres DB instance serves). A DO block containing a PL/pgSQL FOR ... LOOP ... END LOOP is executed: 'DO $$ BEGIN FOR i IN 1..<n> LOOP RAISE WARNING \'fill-<tag>-%\', lpad(i::text, 3, \'0\'); END LOOP; END $$' runs the loop and emits one WARNING per iteration to the server log, which then becomes readable through DescribeDBLogFiles / DownloadDBLogFilePortion.
Emulator: the statement is refused by the served engine with psycopg FeatureNotSupported and the message 'this endpoint runs the SQL statements and the RAISE statements of a code block; `FOR` is not served' — the engine admits it executes only the SQL and RAISE statements of a code block. The refusal kills the session, so the whole log-tail leg of the check (DownloadDBLogFilePortion with NumberOfLines and no Marker returning the newest lines, and the entries being in write order) is never exercised.
Why: any client running PL/pgSQL — migrations, seed scripts, stored procedures, anything looping in a DO block — gets a FeatureNotSupported error from an engine advertising itself as PostgreSQL, and the work aborts.
Fix: the SQL frontend of the served PostgreSQL engine the rds crate stands up for a postgres DB instance (or the shared engine it delegates to) — execute PL/pgSQL control flow in a code block, at least FOR <var> IN <lo>..<hi> LOOP ... END LOOP, with the statements inside it taking effect per iteration.
Traces: rds.log-file-tail-read-returns-the-newest-entries-in-write-order.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 665/796 passed; rds 414/476.

Cause 1 — [mismatch] rds.export-only-three-part-path-on-mysql-snapshot-rejected
  check_rds_export_only_three_part_path_on_mysql_snapshot_rejected.py, _refusal(), line 31:
    AssertionError: expected a refusal, the export started with status 'STARTING'
  Request: StartExportTask(SourceArn=<aurora-mysql cluster snapshot>, ExportOnly=['appdb.sales.orders'], S3BucketName/IamRoleArn/KmsKeyId set). Expected ('InvalidParameterValue', "appdb.sales.orders isn't a valid table path.") and DescribeExportTasks listing no task; the control request ExportOnly=['appdb.orders'] is the one that must start.

Cause 2 — [mismatch] rds.point-in-time-cluster-restore-reserved-tag-key-rejected
  check_rds_point_in_time_cluster_restore_reserved_tag_key_rejected.py, run(), line 164:
    AssertionError: a restore tagged aws:owner was accepted: 'creating'
  Request: RestoreDBClusterToPointInTime(UseLatestRestorableTime=True, Tags=[{sim2real:...},{'aws:owner':'ledger'}]). Expected ('InvalidParameterValue', 'Tag keys cannot start with the reserved prefix "aws:".') and the target identifier afterwards answering DBClusterNotFoundFault 'DBCluster <id> not found.'

Cause 3 — [mismatch] rds.public-access-in-vpc-without-internet-gateway-rejected
  check_rds_public_access_in_vpc_without_internet_gateway_rejected.py, _error(), line 42:
    AssertionError: expected the call to be refused, but it succeeded: {'DBInstance': {... 'Engine': 'postgres', 'DBInstanceStatus': 'creating', 'DBSubnetGroup': {... 'VpcId': '<the gateway-less VPC>' ...} ...}}
  The VPC was created in the run and DescribeInternetGateways(filter attachment.vpc-id) returned [] before the create. Expected code InvalidVPCNetworkStateFault with message 'Cannot create a publicly accessible DBInstance. The specified VPC has no internet gateway attached.Update the VPC and then try again'; the ModifyDBInstance(PubliclyAccessible=True) half of the check is never reached.

Cause 4 — [mismatch] rds.log-file-portion-rejects-the-instance-arn-as-its-identifier
  check_rds_log_file_portion_rejects_the_instance_arn_as_its_identifier.py, run(), line 178:
    AssertionError: downloading a log portion with the instance ARN as DBInstanceIdentifier gave ('DBInstanceNotFound', 'DBInstance not found: arn:aws:rds:<region>:<account>:db:<identifier>', 404)
  Expected ('InvalidParameterValue', 'The parameter DBInstanceIdentifier is not a valid identifier because it is longer than 63 characters.', 400).

Cause 5 — [mismatch] rds.cluster-snapshot-reports-source-cluster-members-once-available
  check_rds_cluster_snapshot_reports_source_cluster_members_once_available.py, run(), line 224: observed vs expected differ in exactly ONE key, VpcId — the snapshot reports a 'vpc-<17 hex-ish chars>' id of the emulator's own making where the expected value is the VPC id of the network the DB subnet group was built from (the id EC2 issued, e.g. 'vpc-0000000000000...'). All of DBClusterSnapshotIdentifier, DBClusterIdentifier, DBClusterSnapshotArn, SnapshotType='manual', Engine='aurora-postgresql', EngineVersion, MasterUsername, DbClusterResourceId, StorageEncrypted and PercentProgress=100 matched.

Cause 6 — [mismatch] rds.ip-ranges-json-publishes-valid-cidr-prefixes-with-their-region-and-service
  check_rds_ip_ranges_json_publishes_valid_cidr_prefixes_with_their_region_and_service.py, run(), line 56:
    AssertionError: ip-ranges.json answered 404
  Expected 200 with syncToken, createDate (YYYY-MM-DD-HH-MM-SS), prefixes[].{ip_prefix,region,service,network_border_group} and ipv6_prefixes[].{ipv6_prefix,...}.

Cause 7 — [mismatch] rds.truststore-bundles-parse-as-rds-cas-and-an-absent-bundle-path-is-refused
  CapabilityNotOffered: the target serves no address for truststore.pki.rds.amazonaws.com
  simparity.egress.EgressRefused: egress refused: 'truststore.pki.rds.amazonaws.com' is not the endpoint under test (the emulator endpoint); an emulator run may reach only the emulator.
  Expected 200 PEM bodies whose every block parses as an X.509 CA certificate with a single CN beginning 'Amazon RDS ' and BasicConstraints.ca=true, and a refusal for an absent bundle path.

Cause 8 — [error] rds.log-file-tail-read-returns-the-newest-entries-in-write-order
  check_rds_log_file_tail_read_returns_the_newest_entries_in_write_order.py, run(), line 223: conn.execute(...)
  psycopg.errors.FeatureNotSupported: this endpoint runs the SQL statements and the RAISE statements of a code block; `FOR` is not served
  Statement: DO $$ BEGIN FOR i IN 1..40 LOOP RAISE WARNING 'fill-<tag>-%', lpad(i::text, 3, '0'); END LOOP; END $$
  The instance was created, reached available and the psycopg connection to its published endpoint succeeded; the two later single-RAISE DO blocks and the whole DownloadDBLogFilePortion tail/order leg are never exercised.

## Steps to Reproduce
Re-replay the eight behavioral checks listed in trace_ids. Per cause:

Cause 1: create an Aurora MySQL cluster, snapshot it to available, then StartExportTask(SourceArn=<snapshot ARN>, ExportOnly=['appdb.sales.orders'], with an S3 bucket, export role and KMS key) — observe Status 'STARTING' where AWS answers 400 InvalidParameterValue "appdb.sales.orders isn't a valid table path." and creates no task; ExportOnly=['appdb.orders'] must still start.

Cause 2: create an aurora-postgresql cluster with BackupRetentionPeriod=1, wait for LatestRestorableTime, then RestoreDBClusterToPointInTime(UseLatestRestorableTime=True, Tags including {'aws:owner':'ledger'}) — observe the restore succeeding ('creating'); then confirm the same restore with only unreserved keys succeeds and carries its tags.

Cause 3: create a VPC with two subnets in two AZs and NO internet gateway, build a DB subnet group over them, then CreateDBInstance(Engine=postgres, DBSubnetGroupName=<group>, PubliclyAccessible=True) — observe success instead of 400 InvalidVPCNetworkStateFault. Then create the same instance with PubliclyAccessible=False and call ModifyDBInstance(PubliclyAccessible=True, ApplyImmediately=True) — the same refusal is missing.

Cause 4: create any DB instance, wait for available, then DownloadDBLogFilePortion(DBInstanceIdentifier=<the instance ARN>, LogFileName=<a listed log file>) — observe 404 DBInstanceNotFound instead of 400 InvalidParameterValue with the 63-character message.

Cause 5: create a DB subnet group over the run's subnets, create an aurora-postgresql cluster in it, take a manual cluster snapshot and wait for 'available', then compare DescribeDBClusterSnapshots(...).VpcId with the VPC id of the subnet group / of the subnets' VPC.

Cause 6: GET the emulator's ip-ranges.json document — observe 404.

Cause 7: GET the global and the Region RDS CA bundle under truststore.pki.rds.amazonaws.com — observe that the emulator serves no address for the host.

Cause 8: create a postgres DB instance, connect to its published endpoint and execute DO $$ BEGIN FOR i IN 1..40 LOOP RAISE WARNING 'fill-x-%', lpad(i::text, 3, '0'); END LOOP; END $$ — observe FeatureNotSupported, then read the log file with DownloadDBLogFilePortion to confirm the warnings are absent.
