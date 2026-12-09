Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-feature-role-add-remove
Issue-Step: setup#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-feature-role-add-remove
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Status
Issue-Related: 20261209T121106Z-rds-describedbclusters-readback-of-a-feature-role-cluster-answers.md
Issue-Commit: 9ca85a91aa5fff866a0c089996464350026cd283

# Aurora cluster setup poll: DescribeDBClusters never settles to available, answering 404 DBClusterNotFoundFault

> _Note: this issue was identified against the code base at commit `9ca85a91aa5fff866a0c089996464350026cd283`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
One net-new cause on service rds, on the SETUP wait step of the Aurora feature-role fixture. It is not covered by either open issue on this fixture: 20261209T113110Z-rds-aurora-feature-role-lifecycle-collapses-createdbcluster-refused-and.md carries the write steps (setup#3 CreateDBCluster, task#5/task#7 AddRoleToDBCluster, task#8/task#10 RemoveRoleFromDBCluster, teardown#11 DeleteDBCluster) and 20261209T121106Z-rds-describedbclusters-readback-of-a-feature-role-cluster-answers.md carries the two post-mutation read-backs (task#6, task#9); neither carries the setup-phase availability poll (setup#4), which is the step that makes the DB cluster usable before any role work begins and therefore needs its own fix and its own re-replay.

Cause 1 of 1: the DescribeDBClusters availability poll that follows cluster creation never returns a cluster envelope — it answers 404 DBClusterNotFoundFault for the identifier the same session just created, so the poll never observes Status 'available' and is cut off at the 180 s cap (fixture rds-aurora-cluster-feature-role-add-remove, step setup#4).
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19): DescribeDBClusters input {DBClusterIdentifier, Filters, MaxRecords, Marker, IncludeShared}, output DBClusterMessage {Marker, DBClusters}, paginated by Marker; its ONLY modeled error is DBClusterNotFoundFault (errorKind client, httpError 404, awsQueryError code DBClusterNotFoundFault), which is modeled for a DBClusterIdentifier that refers to no existing DB cluster. CreateDBCluster returns CreateDBClusterResult{DBCluster} and the created cluster is immediately describable, first with Status 'creating' and then settling on 'available'; the Query-protocol success shape is DescribeDBClustersResponse/DescribeDBClustersResult/DBClusters/DBCluster with Status among the DB cluster lifecycle values. So after a successful create, DescribeDBClusters on that identifier must answer 200 and must never answer the not-found fault.
Emulator: HTTP 404 with ErrorResponse/Error {Type 'Sender', Code 'DBClusterNotFoundFault', Message of the form "DBCluster <DBClusterIdentifier> not found."} — fixed text "DBCluster " and " not found.", with the identifier taken verbatim from the request — and no DescribeDBClustersResponse element at all. Because the step is a poll for Status in ['available'], the 404 repeats for 19 attempts until replay caps the poll at 180 s. Hypothesis: the create for this fixture does not register the cluster in the DB cluster state the describe path reads (setup#3 CreateDBCluster is itself refused 400 in the same replay), so the describe lookup falls through to the not-found fault; whichever side is at fault, the describe path must resolve a cluster the session created.
Why: every Aurora client flow begins by creating a cluster and polling DescribeDBClusters until the cluster reports 'available' before issuing any further call. Against this emulator that gate can never open, and the one error the client sees is the modeled signal for "this cluster does not exist" — so an SDK waiter (DBClusterAvailable) fails rather than waits, and provisioning code concludes the cluster was never created, aborting the whole session instead of proceeding to the role, instance and endpoint calls that depend on it.
Fix: the DescribeDBClusters handler's identifier resolution against the DB cluster state registry (it must find a cluster created in the same session instead of returning DBClusterNotFoundFault) together with the cluster-creation state write and the lifecycle Status advance ('creating' -> 'available') that the poll observes.
Traces: rds-aurora-cluster-feature-role-add-remove#setup#4.

## Evidence
Cause 1 — fixture rds-aurora-cluster-feature-role-add-remove, step setup#4, operation DescribeDBClusters (service rds): expected status 200 with $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster present and its Status reaching 'available'; got status 404 and the body {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'DBClusterNotFoundFault', 'Message': 'DBCluster <dbClusterIdentifier> not found.'}}}. Replay detail: "status: expected 200, got 404", "$: poll capped at 180s", "$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Status: poll: not in ['available'] after 19 attempt(s)". Divergence key: service=rds|DescribeDBClusters|status=200->404|keys=$,$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Status,status.

Requirements vs environment values: the diverging HTTP status (404 where AWS answers 200 for an existing cluster), the error code 'DBClusterNotFoundFault' (modeled only for an identifier naming no cluster) and the message wording are requirements. In the emulator's message the fixed text is 'DBCluster ' and ' not found.' and the single variable part is the DBClusterIdentifier taken from the request; the generated cluster identifier suffix, the ARN account/host and the per-run RequestId in the recording are environment values and are not requirements.

## Steps to Reproduce
1. Replay wire fixture rds-aurora-cluster-feature-role-add-remove against the emulator (trace set simparity-wire-aws-v1).
2. Observe step setup#4: the DescribeDBClusters poll on the DBClusterIdentifier created in the setup phase answers 404 with Error.Code DBClusterNotFoundFault on every attempt instead of 200 with DescribeDBClustersResponse/DescribeDBClustersResult/DBClusters/DBCluster, so Status never reaches 'available' and the poll is capped at 180 s after 19 attempts.
3. Equivalently, against a freshly booted emulator: CreateDBCluster an Aurora cluster, then immediately call DescribeDBClusters with DBClusterIdentifier set to that cluster and poll — the describe path answers the not-found fault rather than a cluster envelope that settles on 'available'.
