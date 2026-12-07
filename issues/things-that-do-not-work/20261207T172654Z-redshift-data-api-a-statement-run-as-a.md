Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.get-cluster-credentials-autocreate-creates-db-user
Issue-Key: redshift.get-cluster-credentials-autocreate-creates-db-user|run#23|AssertionError|assert as_user_final["Status"] == "FAILED", (
Issue-Commit: 4e876b3a08b806e792bb3feaeddf3ce3575c49c0

# redshift Data API: a statement run as a DbUser that does not exist on the cluster FINISHES instead of FAILING with 'user "IAM:<name>" does not exist' (1 cause)

> _Note: this issue was identified against the code base at commit `4e876b3a08b806e792bb3feaeddf3ce3575c49c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Replay of simparity-behavioral-aws-v1 against the emulated Redshift provisioned cluster plus its redshift-data Data API produced one net-new root cause. This bundle carries ONE cause; it must be closed before submitting.

Related but NOT covering it: the open issue 20261029T193810Z-redshift-cluster-sql-engine-multi-statement-sql-refused.md lists this same check id under Cause 3 (pg_user absent from the catalog). That face is no longer what fails: the check's `SELECT usename FROM pg_user WHERE usename LIKE '%<user>'` now FINISHES and returns no rows, and the check proceeds to a later, different assertion, which is why the suite did NOT mark this check OWNED. The replay key is a different one (`run#...` on `assert as_user_final["Status"] == "FAILED"`, not `_select#8`), so this cause needs its own work item.

=== Cause 1 of 1: ExecuteStatement does not authenticate its DbUser against the cluster's database users, so a statement run as a user that was never created reaches FINISHED ===
AWS: Smithy (com.amazonaws.redshiftdata): ExecuteStatementInput.DbUser is documented as "The database user name. This parameter is required when connecting to a cluster as a database user and authenticating using temporary credentials." — i.e. the Data API opens a cluster connection AS that database user, so the statement can only run if that user exists in the cluster. DescribeStatementResponse.Error is "The error message from the cluster if the SQL statement encountered an error while running" and StatementStatusString includes FAILED. The model fixes no message text, so the wording is recorded behavior: GetClusterCredentials with AutoCreate=True mints the `IAMA:<DbUser>` identity and a fresh password honouring DurationSeconds, but it does NOT materialise a database user — no pg_user row exists for the requested name until those credentials are actually used to open a connection. Consequently a Data API ExecuteStatement submitted with DbUser=<that same name> is accepted (a statement Id is returned) and then goes terminal Status='FAILED', with DescribeStatement.Error naming the plain IAM identity as nonexistent: the error contains the substring `user "IAM:<DbUser>" does not exist` (Redshift reports it as the connection's FATAL). Fixed text of that substring: `user "` + the `IAM:` identity prefix + `" does not exist`; the only variable part is the database user name taken verbatim from the request's DbUser (the check's value `sim2real_behav_tempuser` is a per-run example, not part of the requirement).
Emulator: the statement is accepted and reaches terminal Status='FINISHED' (DescribeStatement reports FINISHED with no Error), i.e. `SELECT current_user` runs successfully as a database user the cluster never had. The emulator treats DbUser as an opaque label on the statement record rather than as the identity it must connect as, so any arbitrary string is accepted as a valid cluster user. The preceding and following `pg_user` probes correctly return no rows for the name, which confirms the user genuinely does not exist in the emulator's own cluster state — the Data API simply never consults it.
Why: a client relying on AWS's behavior gets two things wrong. First, authentication is silently bypassed: on real Redshift a Data API caller must either hold a secret or have a database user (auto-created on first real connection, or granted explicitly), and code that depends on an un-provisioned DbUser being refused will pass against the emulator and fail in production with a FATAL. Second, the documented deferred-auto-create contract becomes unobservable — there is no way to show that GetClusterCredentials(AutoCreate=True) mints an identity without provisioning a user, so error-handling paths that catch the 'does not exist' FAILED statement and then provision the user are never exercised and cannot be tested.
Fix: the redshift-data ExecuteStatement/BatchExecuteStatement handler's connection/authentication step for the provisioned-cluster path, and the cluster-state lookup it must perform — resolve DbUser to a database user of the target cluster's database before running the statement, and when no such user exists put the statement terminal at FAILED with the cluster's own message naming the `IAM:<DbUser>` identity as nonexistent, instead of executing the SQL. The identity-prefix logic already present on redshift GetClusterCredentials (IAMA:/IAM:) is the correct source of the name the message must quote.
Traces: redshift.get-cluster-credentials-autocreate-creates-db-user (the earlier assertions in that check — IAMA:/IAM: prefixes, fresh passwords, DurationSeconds-honouring Expiration, the InvalidParameterValue 'Token duration must be between 900 and 3600 seconds' refusal — all pass; only the cross-plane DbUser authentication assertion fails).

## Evidence
Suite: simparity-behavioral-aws-v1 — redshift 194/197 (98%), 3 failed (2 of them OWNED by existing issues and skipped). This issue is grounded in the one surviving redshift failure.

Cause 1 — check_redshift_get_cluster_credentials_autocreate_creates_db_user.py:289 (run)
  setup:    CreateCluster <single-node cluster>, wait 'available'; SELECT usename FROM pg_user WHERE usename LIKE '%<db_user>' -> FINISHED, [] (no such user)
            GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser=<db_user>, DbName=<db>, AutoCreate=True, DurationSeconds=900) -> DbUser='IAMA:<db_user>' (passes)
  call:     redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database=<db>, DbUser=<db_user>, Sql='SELECT current_user'), then DescribeStatement(Id=...) until terminal
  expected: Status == 'FAILED' and Error contains 'user "IAM:<db_user>" does not exist'
  actual:   Status == 'FINISHED' (no Error)
  assertion: AssertionError: GetClusterCredentials(AutoCreate=True) does not create the database user, so a Data API statement run as '<db_user>' must FAIL; got 'FINISHED'

(The cluster identifier, database name and the user name are per-run values; the requirement is that an ExecuteStatement whose DbUser names no database user of the cluster goes terminal FAILED with the cluster's 'user "IAM:<that name>" does not exist' message, with the name taken from the request.)

Model corroboration:
  services/service-com-amazonaws-redshiftdata-redshiftdata/smithy-model/com-amazonaws-redshiftdata-redshiftdata.json — ExecuteStatementInput.DbUser doc: 'The database user name. This parameter is required when connecting to a cluster as a database user and authenticating using temporary credentials.'; DescribeStatementResponse.Error doc: 'The error message from the cluster if the SQL statement encountered an error while running'; StatementStatusString includes FAILED.
  services/service-com-amazonaws-redshift-redshiftserviceversion20121201/smithy-model/com-amazonaws-redshift-redshiftserviceversion20121201.json — GetClusterCredentialsMessage.AutoCreate doc: 'Create a database user with the name specified for the user named in DbUser if one does not exist.' (recorded behavior shows that creation is deferred to the first real connection: no pg_user row and no Data-API-usable user results from the mint alone).

## Steps to Reproduce
1. Clone the repo and boot the emulator.
2. redshift CreateCluster: a single-node cluster with an orderable NodeType, MasterUsername/MasterUserPassword, DBName=<db>; poll DescribeClusters until ClusterStatus='available'.
3. Pick a database user name that was never created, e.g. <db_user>. Confirm it does not exist: redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database=<db>, DbUser=<admin>, Sql="SELECT usename FROM pg_user WHERE usename LIKE '%<db_user>'") -> FINISHED with zero records.
4. redshift GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser=<db_user>, DbName=<db>, AutoCreate=True, DurationSeconds=900) -> returns DbUser='IAMA:<db_user>' and a fresh DbPassword (this part already matches).
5. redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database=<db>, DbUser=<db_user>, Sql='SELECT current_user'); poll DescribeStatement(Id=...) to a terminal status.
   Expect: Status='FAILED' with Error containing 'user "IAM:<db_user>" does not exist'.
   Observe: Status='FINISHED' with no Error.
6. Re-replay redshift.get-cluster-credentials-autocreate-creates-db-user to confirm the fix.
