Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted
Issue-Key: redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted|run#15|AssertionError|assert done["Status"] == "FINISHED", (
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# redshift cluster data plane: SQL CURRENT_NAMESPACE is unresolvable, so a statement selecting the cluster's namespace FAILS with 'column "current_namespace" does not exist'

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
One net-new root cause in the Redshift provisioned-cluster data plane reached through the Data API.

=== Cause 1 of 1: the cluster SQL engine does not implement the leader-node context function CURRENT_NAMESPACE ===
AWS: Redshift SQL exposes CURRENT_NAMESPACE as a leader-node context function (AWS docs: Redshift Database Developer Guide, r_CURRENT_NAMESPACE.html) that returns the unique identifier of the cluster's namespace — the GUID that terminates the cluster's ClusterNamespaceArn as returned by Redshift DescribeClusters (arn:aws:redshift:<region>:<account>:namespace:<guid>). Submitted through the Data API against a provisioned cluster, `SELECT current_namespace` therefore reaches a terminal DescribeStatement Status of FINISHED with no Error, and GetStatementResult returns exactly one record of one column whose stringValue is that namespace GUID. The Smithy model for redshift-data states nothing about SQL dialect coverage (ExecuteStatement takes Sql as an opaque String; DescribeStatement reports Status/Error), so the SQL-surface requirement is AWS-documented behavior plus the recorded behavior of the check: statement FINISHED, one row, value equal to the GUID suffix of ClusterNamespaceArn.
Emulator: the statement reaches terminal status FAILED and DescribeStatement reports Error 'ERROR: column "current_namespace" does not exist' — the engine parses the bare identifier as a column reference and finds no such column, rather than resolving it as a context function. The fixed text of that message is the engine's generic unknown-column wording and the quoted name is taken from the request's SQL; no part of it is AWS behavior here, because AWS does not refuse this statement at all. No result set is produced, so GetStatementResult is never reachable for this query.
Why: CURRENT_NAMESPACE is the documented way a client inside the database discovers the namespace identifier it must use for Redshift data sharing (CREATE DATASHARE / GRANT USAGE to a namespace, and the ProducerArn/ConsumerArn passed to DescribeDataSharesForProducer / DescribeDataSharesForConsumer). A client that correlates its SQL session with the control-plane namespace ARN this way gets a failed statement instead of the GUID, so datashare setup and any namespace self-identification step cannot run against the emulator; here it also prevents the rest of the check (the scoped datashare producer/consumer reads, the invalid-namespace refusal and the endpoint-authorization reads) from ever being exercised.
Why additionally: the failure is reported as a database-level SQL error, so a client cannot distinguish 'this emulator lacks the function' from 'my SQL is wrong'.
Fix: the SQL engine's name resolution behind the Redshift cluster data plane that ExecuteStatement drives — its context/leader-node function table must resolve CURRENT_NAMESPACE (bare, unqualified, case-insensitive, with no argument list) to the namespace identifier the control-plane state already holds for that cluster, the same value it publishes as the suffix of ClusterNamespaceArn in DescribeClusters, and project it as a single-row single-column string result rather than falling through to unknown-column resolution.
Traces: behavioral check redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted.

Not covered by the open issues on this service: 20261207T172816Z-redshift-cluster-data-plane-a-data-api-statement.md and 20261207T172654Z-redshift-data-api-a-statement-run-as-a.md both concern a statement run as a DbUser that is not a database user FINISHING instead of FAILING — the opposite direction, and about user resolution, not SQL context functions. 20261209T094824Z-redshift-data-getstatementresult-columnmetadata-omits-schemaname-and-tablename.md concerns result column metadata of statements that do succeed. None of them makes CURRENT_NAMESPACE resolvable.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 (94/103 passed). Failing check redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted, [mismatch]:

  File "check_redshift_cluster_namespace_answers_datashare_and_endpoint_grant_reads_until_deleted.py", line 146, in run
    assert done["Status"] == "FINISHED", (
  AssertionError: SELECT current_namespace ended 'FAILED' with error 'ERROR: column "current_namespace" does not exist'

Sequence the check performs before the assertion: Redshift CreateCluster (single-node ra3.large, DBName nsdb, MasterUsername nsowner) -> poll DescribeClusters until ClusterStatus 'available' -> read ClusterNamespaceArn and assert it has the shape arn:aws:redshift:<region>:<account>:namespace:<guid> (this assertion PASSED, so the control plane does publish a namespace ARN) -> redshift-data ExecuteStatement(ClusterIdentifier=<cluster>, Database='nsdb', DbUser='nsowner', Sql='SELECT current_namespace') -> poll DescribeStatement until terminal.

Expected (AWS): DescribeStatement Status 'FINISHED', Error absent; GetStatementResult Records == [[{"stringValue": "<guid>"}]] where <guid> is the suffix of ClusterNamespaceArn.
Actual (emulator): DescribeStatement Status 'FAILED', Error 'ERROR: column "current_namespace" does not exist'; no result set.

The cluster identifier, namespace GUID, database and user names in any one run are per-run values that fill the template; the requirement is that `SELECT current_namespace` FINISHES and returns the cluster's own namespace identifier, whatever that identifier is in the run.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. redshift CreateCluster: ClusterIdentifier=<id>, NodeType=ra3.large, ClusterType=single-node, MasterUsername=nsowner, MasterUserPassword=<password>, DBName=nsdb, PubliclyAccessible=false.
3. Poll redshift DescribeClusters(ClusterIdentifier=<id>) until ClusterStatus == 'available' and note ClusterNamespaceArn; the GUID after 'namespace:' is the expected value.
4. redshift-data ExecuteStatement(ClusterIdentifier=<id>, Database='nsdb', DbUser='nosowner'->'nsowner', Sql='SELECT current_namespace') and keep the returned Id.
5. Poll redshift-data DescribeStatement(Id=<id>) until Status is FINISHED/FAILED/ABORTED: the emulator reports FAILED with Error 'ERROR: column "current_namespace" does not exist'. AWS reports FINISHED.
6. On AWS, GetStatementResult(Id=<id>) then returns Records == [[{"stringValue": "<guid from step 3>"}]]; on the emulator this read is unreachable because the statement failed.
7. Re-replay behavioral check redshift.cluster-namespace-answers-datashare-and-endpoint-grant-reads-until-deleted to confirm a fix.
