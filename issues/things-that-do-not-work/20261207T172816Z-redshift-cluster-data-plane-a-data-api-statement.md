Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.get-cluster-credentials-autocreate-creates-db-user
Issue-Key: redshift.get-cluster-credentials-autocreate-creates-db-user|run#23|AssertionError|assert as_user_final["Status"] == "FAILED", (
Issue-Commit: 4e876b3a08b806e792bb3feaeddf3ce3575c49c0

# redshift cluster data plane: a Data API statement run as a DbUser that is not a database user FINISHES instead of FAILING with `user "IAM:<name>" does not exist`, so GetClusterCredentials(AutoCreate=true) is indistinguishable from an eager CREATE USER (1 cause)

> _Note: this issue was identified against the code base at commit `4e876b3a08b806e792bb3feaeddf3ce3575c49c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Replay of simparity-behavioral-aws-v1 against the emulated Redshift cluster data plane produced one failure that no open issue's replay key covers (the suite marked this check neither OWNED nor ALREADY FILED). This bundle carries ONE cause.

=== Cause 1 of 1: a Data API statement authenticated as a DbUser that does not exist as a database user on the cluster reaches Status=FINISHED instead of FAILED ===
Failing check id: redshift.get-cluster-credentials-autocreate-creates-db-user.

AWS: Smithy (com.amazonaws.redshift#GetClusterCredentials) documents DbUser exactly: "If DbUser doesn't exist in the database and Autocreate is True, a new user is created using the value for DbUser with PUBLIC permissions. If a database user matching the value for DbUser doesn't exist and Autocreate is False, then the command succeeds but the connection attempt will fail because the user doesn't exist in the database." The mint itself is therefore a credential-issuing call only — it creates no database user at mint time; the auto-create is deferred to the first real connection made WITH that credential. Model facts used: GetClusterCredentials input {DbUser @required, DbName, ClusterIdentifier, DurationSeconds, AutoCreate, DbGroups}, output {DbUser, DbPassword (sensitive), Expiration}, errors ClusterNotFoundFault (404, awsQueryError ClusterNotFound) / UnsupportedOperationFault (400); com.amazonaws.redshiftdata#ExecuteStatement member DbUser is "The database user name. This parameter is required when connecting to a cluster as a database user and authenticating using temporary credentials." The SQL-layer outcome itself is recorded behavior (no Smithy model covers Redshift SQL or the Data API's authentication result): the Data API connects as the PLAIN temporary identity `IAM:<DbUser>` — never the auto-create identity — so submitting a statement as a DbUser for which no database user exists is ACCEPTED synchronously (ExecuteStatement returns an Id) and then fails ASYNCHRONOUSLY: DescribeStatement reaches terminal Status='FAILED' and its Error contains the FATAL `user "IAM:<name>" does not exist` — fixed text `user "` … `" does not exist`, variable part = the `IAM:` prefix joined to the DbUser name taken from the ExecuteStatement request. Correspondingly, no `pg_user` row exists for that name under either prefix until the credential is used to open a connection. The identity shapes the same recording confirms and the emulator already gets right: AutoCreate=true mints `IAMA:<DbUser>`, omitting AutoCreate mints `IAM:<DbUser>`.

Emulator: the mint side is now correct (the `IAMA:`/`IAM:` prefixes, a fresh non-admin DbPassword per call, a DurationSeconds-honouring Expiration and the `pg_user` probe before the mint all pass), but the cross-plane consequence is inverted. After GetClusterCredentials(DbUser=<name>, DbName=<db>, AutoCreate=true, DurationSeconds=900), redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database=<db>, DbUser=<name>, Sql='SELECT current_user') is submitted and DescribeStatement reaches terminal Status='FINISHED'. The statement is executed as an identity that has no database user behind it, so the modelled refusal never happens and no Error is produced at all. Hypothesis: either the emulator's GetClusterCredentials handler eagerly materialises the database user as a side effect of the mint, or — more likely, since the pre-mint `pg_user` probe is the only catalog evidence the check could still reach — the Data API execution path does not resolve ExecuteStatement's DbUser against the cluster's user catalog at all and runs every statement with cluster-admin authority regardless of the DbUser submitted. Either way the observable divergence is the same: a statement that AWS fails is reported FINISHED. Because the assertion aborts there, the checks that follow it stay unobserved — that no `pg_user` row appears for the minted name after the mint, and that a REJECTED mint (DurationSeconds below the 900 s minimum) likewise creates no user.

Why: a client cannot tell an authorized identity from an unauthorized one. Any caller that uses the Data API's DbUser as its tenancy or least-privilege boundary — a multi-tenant reporting job that passes a per-tenant DbUser, an IAM-federated tool that mints a credential per principal — gets its statements executed on the emulator no matter which DbUser it names, which silently grants cluster-admin reach to an identity AWS would refuse. The inverse is just as damaging: provisioning code that probes "does this database user exist yet?" by running a throwaway statement as it, and only runs CREATE USER / GRANT when that statement FAILS, concludes on the emulator that every user already exists and skips the grants, so the same code then breaks against real Redshift. Error handling for the FATAL, which is the only signal AWS gives that the auto-create has not happened yet, is never exercised.

Fix: the cluster data plane's Data API execution path — its DbUser authentication/principal resolution and the cluster user-catalog state it reads. ExecuteStatement must resolve the submitted DbUser to the plain `IAM:<DbUser>` cluster-local principal and, when no such database user exists, let the statement terminate FAILED with an Error naming that identity as nonexistent, rather than executing it as the cluster admin; and GetClusterCredentials' handler must remain a pure mint that writes no user into the cluster catalog (neither on a successful mint nor on one it rejects), leaving the auto-create to the first connection that presents the credential.

Traces: redshift.get-cluster-credentials-autocreate-creates-db-user (AssertionError at check_redshift_get_cluster_credentials_autocreate_creates_db_user.py:289 — "GetClusterCredentials(AutoCreate=True) does not create the database user, so a Data API statement run as 'sim2real_behav_tempuser' must FAIL; got 'FINISHED'").

Related and NOT covering this: 20261205T030628Z-redshift-cluster-data-plane-2-net-new-causes.md and 20261129T095826Z-redshift-a-cluster-s-published-endpoint-address-port.md both concern the PostgreSQL-wire session opened to the published Endpoint (its split catalog and its DbGroups authorization), not the Data API's own DbUser resolution; 20261029T193810Z-redshift-cluster-sql-engine-multi-statement-sql-refused.md concerns SQL parsing and the pg_user/stv_blocklist catalogs (the pg_user probes in this check now succeed). None of them names the FINISHED-instead-of-FAILED outcome for an unknown Data API DbUser, and the suite did not mark this check OWNED.

## Evidence
Suite: simparity-behavioral-aws-v1 — 92/101 passed (91.1%); service heading `### redshift` 29/32 (91%), 3 failed, of which 2 were marked OWNED and skipped and this 1 is net-new.

check_redshift_get_cluster_credentials_autocreate_creates_db_user.py:289

Passing preamble (so the mint face is NOT what diverges):
  CreateCluster single-node, wait ClusterStatus='available'.
  redshift-data ExecuteStatement as the admin: SELECT usename FROM pg_user WHERE usename LIKE '%<name>' -> FINISHED, Records == []  (no user before the mint)
  GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser=<name>, DbName=<db>, AutoCreate=true, DurationSeconds=900)
    -> DbUser == 'IAMA:<name>', DbPassword present and != the cluster admin password, Expiration present
  GetClusterCredentials(same, AutoCreate omitted) -> DbUser == 'IAM:<name>' (and != the IAMA identity)

The diverging step:
  redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database=<db>, DbUser=<name>, Sql='SELECT current_user') -> accepted, Id returned
  DescribeStatement(Id=<that id>) polled to a terminal status
    expected: Status == 'FAILED', with Error containing `user "IAM:<name>" does not exist`
              (fixed text `user "` … `" does not exist`; the variable part is `IAM:` + the DbUser from the request)
    actual:   Status == 'FINISHED', no Error
  AssertionError: GetClusterCredentials(AutoCreate=True) does not create the database user, so a Data API statement run as 'sim2real_behav_tempuser' must FAIL; got 'FINISHED'
  ('sim2real_behav_tempuser' and the cluster id are this run's generated values; the requirement is the FAILED status and the identity-naming message, not those names.)

Consequently never observed, all after the aborting assertion:
  SELECT usename FROM pg_user WHERE usename LIKE '%<name>' after the mint -> must still be []
  GetClusterCredentials(DbUser=<second name>, AutoCreate=true, DurationSeconds=60) -> must be refused InvalidParameterValue with message exactly 'Token duration must be between 900 and 3600 seconds'
  SELECT usename FROM pg_user WHERE usename LIKE '%<second name>' after that refusal -> must still be [] (a rejected mint creates no user)
  a re-mint for the same DbUser -> same DbUser value, a DIFFERENT DbPassword, and an Expiration ~2700 s further out for DurationSeconds=3600 vs 900

Model corroboration: services/service-com-amazonaws-redshift-redshiftserviceversion20121201/smithy-model/com-amazonaws-redshift-redshiftserviceversion20121201.json — GetClusterCredentials input {DbUser @required, DbName, ClusterIdentifier, DurationSeconds, AutoCreate, DbGroups}, output {DbUser, DbPassword (sensitive), Expiration}, errors ClusterNotFoundFault (client, 404, awsQueryError ClusterNotFound) / UnsupportedOperationFault (client, 400); GetClusterCredentialsMessage$DbUser documents that without an existing database user "the command succeeds but the connection attempt will fail because the user doesn't exist in the database". services/service-com-amazonaws-redshiftdata-redshiftdata/smithy-model/com-amazonaws-redshiftdata-redshiftdata.json — ExecuteStatementInput$DbUser is "The database user name. This parameter is required when connecting to a cluster as a database user and authenticating using temporary credentials."

## Steps to Reproduce
1. Boot the emulator. redshift CreateCluster a single-node cluster (ClusterType='single-node', DBName='devdb', MasterUsername='adminuser') and poll DescribeClusters until ClusterStatus == 'available'.
2. Pick a database-user name that does not exist on the cluster, e.g. <name> = 'sim2real_behav_tempuser'. Over redshift-data ExecuteStatement as the admin DbUser, run `SELECT usename FROM pg_user WHERE usename LIKE '%<name>'` and confirm it FINISHES with no records.
3. redshift GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser=<name>, DbName='devdb', AutoCreate=true, DurationSeconds=900). Confirm DbUser == 'IAMA:<name>' and a DbPassword/Expiration are returned (these already pass).
4. redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database='devdb', DbUser=<name>, Sql='SELECT current_user'), then poll DescribeStatement(Id) to a terminal status.
   Expected: Status == 'FAILED' and Error containing `user "IAM:<name>" does not exist`.
   Observed: Status == 'FINISHED' with no Error — the statement ran as an identity that has no database user.
5. Re-run `SELECT usename FROM pg_user WHERE usename LIKE '%<name>'` as the admin: it must still return no records (the mint must not have created the user).
6. GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser=<second-name>, DbName='devdb', AutoCreate=true, DurationSeconds=60): it must be refused InvalidParameterValue with message exactly 'Token duration must be between 900 and 3600 seconds', and `SELECT usename FROM pg_user WHERE usename LIKE '%<second-name>'` must still return no records.
7. Re-replay redshift.get-cluster-credentials-autocreate-creates-db-user to confirm the fix.
