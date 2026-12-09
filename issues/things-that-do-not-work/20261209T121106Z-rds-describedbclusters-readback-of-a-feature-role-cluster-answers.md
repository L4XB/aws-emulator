Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-feature-role-add-remove
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-feature-role-add-remove
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$.DescribeDBClustersResponse
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.AssociatedRoles.DBClusterRole.Status
Issue-Key: rds|DescribeDBClusters|2xx->4xx|status
Issue-Commit: 658e5b5a8e2042c03ddbb7980e1179f8cf254737

# DescribeDBClusters readback of a feature-role cluster answers 404 DBClusterNotFoundFault instead of the cluster envelope

> _Note: this issue was identified against the code base at commit `658e5b5a8e2042c03ddbb7980e1179f8cf254737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
Two net-new causes on one service (rds). Both are DescribeDBClusters read-back steps of the Aurora feature-role flow: the describe call that a client polls to observe the result of AddRoleToDBCluster / RemoveRoleFromDBCluster answers the 404 not-found fault for the cluster identifier the same session is operating on, so the poll never settles and is cut off at the 180 s cap. These two steps are NOT covered by the open issue 20261209T113110Z-rds-aurora-feature-role-lifecycle-collapses-createdbcluster-refused-and.md, which carries the CreateDBCluster/AddRoleToDBCluster/RemoveRoleFromDBCluster/DeleteDBCluster steps of this fixture (setup#3, task#5, task#7, task#8, task#10, teardown#11) but neither describe step; the DescribeDBClusters read path and its AssociatedRoles projection are a separate component and need their own fix and their own re-replay.

Cause 1 of 2: DescribeDBClusters answers 404 DBClusterNotFoundFault instead of a 200 DBCluster envelope whose AssociatedRoles reports the just-attached feature role (fixture rds-aurora-cluster-feature-role-add-remove, step task#6).
AWS: Smithy: DescribeDBClusters input DBClusterIdentifier/Filters/MaxRecords/Marker/IncludeShared, output DBClusterMessage {Marker, DBClusters}; its ONLY modeled error is DBClusterNotFoundFault (errorKind client, httpError 404, awsQueryError code DBClusterNotFoundFault), documented as "DBClusterIdentifier doesn't refer to an existing DB cluster" — i.e. that fault is reserved for an identifier that names no cluster, never for a cluster the caller just created. For an existing cluster AWS answers 200 with DescribeDBClustersResponse/DescribeDBClustersResult/DBClusters/DBCluster. After a successful AddRoleToDBCluster, that DBCluster carries AssociatedRoles/DBClusterRole with the three modeled members RoleArn, FeatureName and Status; Smithy: DBClusterRole.Status is documented to take ACTIVE (role usable), PENDING (association in progress) or INVALID, and the recording settles on ACTIVE for the attached feature role.
Emulator: 404 with ErrorResponse/Error {Type Sender, Code DBClusterNotFoundFault, Message of the form "DBCluster <dbClusterIdentifier> not found."} — the fixed text is "DBCluster " and " not found." and the identifier is the value from the request — and no DescribeDBClustersResponse element at all. Because the step is a poll, the emulator keeps answering 404 until the 180 s cap.
Why: a client that enables an Aurora feature (S3 import/export, Comprehend, SageMaker) attaches the IAM role and then polls DescribeDBClusters until AssociatedRoles[].Status reaches ACTIVE. Against this emulator that poll can never succeed: it sees the one error that means "no such cluster", so the client concludes the cluster was destroyed, aborts or retries forever, and never observes the role association it just made.
Fix: the DescribeDBClusters handler's identifier resolution against the DB cluster state registry (the lookup must find a cluster the same session created rather than falling through to DBClusterNotFoundFault), plus the DBCluster serializer's AssociatedRoles projection, which must emit DBClusterRole{RoleArn, FeatureName, Status} and advance Status to ACTIVE.
Traces: rds-aurora-cluster-feature-role-add-remove#task#6.

Cause 2 of 2: the same DescribeDBClusters read-back after RemoveRoleFromDBCluster answers 404 DBClusterNotFoundFault instead of a 200 DBCluster envelope with an EMPTY AssociatedRoles (step task#9).
AWS: Smithy: as above — DescribeDBClusters answers 200/DBClusterMessage for an existing cluster, and DBClusterNotFoundFault (404) is modeled only for an identifier that refers to no cluster. Once the feature role is detached, the cluster is still present and its DBCluster envelope reports AssociatedRoles with no DBClusterRole entry; the rest of the envelope (Status available, DBClusterArn, Engine, EngineVersion, TagList, ...) is unchanged.
Emulator: 404 with Code DBClusterNotFoundFault and a message of the form "DBCluster <dbClusterIdentifier> not found.", no DescribeDBClustersResponse element, repeated until the poll cap.
Why: a client cannot confirm detachment. The removal-confirmation poll — the step that proves the role is gone and the cluster survived — cannot distinguish "role detached" from "cluster vanished", so teardown and re-attach logic is unverifiable.
Fix: the same DescribeDBClusters handler lookup and cluster state registry; additionally the AssociatedRoles projection must serialize the empty-collection form for a cluster with no roles rather than depending on a role being present.
Traces: rds-aurora-cluster-feature-role-add-remove#task#9.

## Evidence
Cause 1 — rds-aurora-cluster-feature-role-add-remove#task#6, DescribeDBClusters: expected status 200 with $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster present and AssociatedRoles.DBClusterRole = {RoleArn: <iam role arn from the request>, FeatureName: <feature name from the request>, Status: 'ACTIVE'}; got status 404 and the whole $.DescribeDBClustersResponse element missing, body {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'DBClusterNotFoundFault', 'Message': 'DBCluster <dbClusterIdentifier> not found.'}}}. Replay reports '$: poll capped at 180s', i.e. the 404 persisted for the whole poll window. Diverging keys: status, $.DescribeDBClustersResponse, $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.AssociatedRoles.DBClusterRole.Status.

Cause 2 — rds-aurora-cluster-feature-role-add-remove#task#9, DescribeDBClusters: expected status 200 with the DBCluster envelope present and AssociatedRoles serialized empty; got status 404, $.DescribeDBClustersResponse missing, body {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'DBClusterNotFoundFault', 'Message': 'DBCluster <dbClusterIdentifier> not found.'}}}, again 'poll capped at 180s'. Diverging keys: status, $, $.DescribeDBClustersResponse.

The diverging status (404 vs 200), the error code ('DBClusterNotFoundFault' where no error is modeled for an existing cluster) and the message are requirements. In the emulator's message 'DBCluster <id> not found.' the fixed text is 'DBCluster ' / ' not found.' and <id> is the DBClusterIdentifier from the request; the per-run RequestId and the generated cluster identifier/ARN hash in the recording are environment values, not requirements.

## Steps to Reproduce
1. Replay wire fixture rds-aurora-cluster-feature-role-add-remove against the emulator (trace set simparity-wire-aws-v1).
2. Observe step task#6: after the AddRoleToDBCluster call, the DescribeDBClusters poll on the cluster identifier returns 404 with Error.Code DBClusterNotFoundFault instead of 200 with DescribeDBClustersResult/DBClusters/DBCluster whose AssociatedRoles/DBClusterRole.Status reaches 'ACTIVE'; the poll is capped at 180 s.
3. Observe step task#9: after the RemoveRoleFromDBCluster call, the same DescribeDBClusters poll again returns 404 DBClusterNotFoundFault instead of 200 with the DBCluster envelope and an empty AssociatedRoles; the poll is again capped at 180 s.
4. Equivalently, against a freshly booted emulator: CreateDBCluster an Aurora cluster, then call DescribeDBClusters with DBClusterIdentifier set to that cluster — the describe path answers the 404 not-found fault for a cluster the same session created.
