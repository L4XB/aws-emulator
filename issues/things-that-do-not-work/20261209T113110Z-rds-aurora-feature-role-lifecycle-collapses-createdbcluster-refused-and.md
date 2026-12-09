Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-feature-role-add-remove
Issue-Step: setup#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-feature-role-add-remove
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBCluster|2xx->4xx|status
Issue-Key: rds|AddRoleToDBCluster|2xx->4xx|$.AddRoleToDBClusterResponse
Issue-Key: rds|AddRoleToDBCluster|2xx->4xx|status
Issue-Key: rds|AddRoleToDBCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|AddRoleToDBCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|AddRoleToDBCluster|4xx->4xx|status
Issue-Key: rds|RemoveRoleFromDBCluster|2xx->4xx|$.RemoveRoleFromDBClusterResponse
Issue-Key: rds|RemoveRoleFromDBCluster|2xx->4xx|status
Issue-Key: rds|RemoveRoleFromDBCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|RemoveRoleFromDBCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DeleteDBCluster|2xx->4xx|status
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# Aurora feature-role lifecycle collapses: CreateDBCluster refused and role operations answer DBClusterNotFoundFault

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddRoleToDBCluster

## Description
Six net-new causes on one service (rds). The whole Aurora feature-role (AddRoleToDBCluster / RemoveRoleFromDBCluster) flow is unusable: the cluster the flow operates on is never created, and every subsequent role operation answers a not-found fault instead of the modeled success or the modeled role fault.

Cause 1 of 6: CreateDBCluster refuses a valid Aurora cluster creation used to set up the feature-role flow (fixture rds-aurora-cluster-feature-role-add-remove, step setup#3).
AWS: Smithy: CreateDBCluster returns 200 with a CreateDBClusterResult/DBCluster envelope for a well-formed Aurora request; its modeled client errors are DBClusterAlreadyExistsFault, InsufficientStorageClusterCapacityFault, InvalidParameterCombination etc., none of which the recorded request triggers. The recording shows status 200.
Emulator: answers 400 for the same request, so no cluster exists for the rest of the fixture.
Why: a client that provisions an Aurora cluster with the request shape this fixture uses cannot create it at all, and every dependent call fails.
Fix: the CreateDBCluster handler's request validation — it rejects a parameter combination AWS accepts.
Traces: rds-aurora-cluster-feature-role-add-remove#setup#3.

Cause 2 of 6: AddRoleToDBCluster answers 404 instead of the modeled empty 200 (step task#5).
AWS: Smithy: AddRoleToDBCluster output is Unit; the wire response is 200 with an AddRoleToDBClusterResponse envelope carrying only ResponseMetadata/RequestId. Modeled errors: DBClusterNotFoundFault (404, code DBClusterNotFoundFault), DBClusterRoleAlreadyExistsFault (400, code DBClusterRoleAlreadyExists), DBClusterRoleQuotaExceededFault, InvalidDBClusterStateFault.
Emulator: 404 with no AddRoleToDBClusterResponse element at all.
Why: associating an IAM role with a cluster (S3 import/export, Comprehend, SageMaker features) never succeeds, so feature enablement is untestable.
Fix: the AddRoleToDBCluster handler plus the cluster state it looks the identifier up in; the empty-output serializer must still emit the operation's response envelope.
Traces: rds-aurora-cluster-feature-role-add-remove#task#5.

Cause 3 of 6: a duplicate role association is reported as a missing cluster (step task#7).
AWS: Smithy: DBClusterRoleAlreadyExistsFault, httpError 400, awsQueryError code DBClusterRoleAlreadyExists. The recorded message is of the form "Role ARN <roleArn> is already associated with DB Cluster: <dbClusterIdentifier>. Verify your role ARN and try again." — fixed text "Role ARN ", " is already associated with DB Cluster: " and ". Verify your role ARN and try again."; the role ARN and the cluster identifier are values taken from the request.
Emulator: 404 with code DBClusterNotFoundFault and a message of the form "DBCluster not found: <id>".
Why: an idempotency check that distinguishes "already associated" from "no such cluster" takes the wrong branch, and the status class flips from 400 to 404.
Fix: the AddRoleToDBCluster handler's error selection (ordering of cluster lookup vs role-already-present check) and the DBClusterRoleAlreadyExistsFault message template.
Traces: rds-aurora-cluster-feature-role-add-remove#task#7.

Cause 4 of 6: RemoveRoleFromDBCluster answers 404 instead of the modeled empty 200 (step task#8).
AWS: Smithy: RemoveRoleFromDBCluster output is Unit; the wire response is 200 with a RemoveRoleFromDBClusterResponse envelope carrying ResponseMetadata/RequestId.
Emulator: 404 and no RemoveRoleFromDBClusterResponse element.
Why: a client can never detach a feature role.
Fix: the RemoveRoleFromDBCluster handler and its response serializer.
Traces: rds-aurora-cluster-feature-role-add-remove#task#8.

Cause 5 of 6: removing a role that is not associated is reported as a missing cluster (step task#10).
AWS: Smithy: DBClusterRoleNotFoundFault, httpError 404, awsQueryError code DBClusterRoleNotFound. The recorded message is of the form "Role ARN <roleArn> with Feature Name <featureName> cannot be found for DB Cluster: <dbClusterIdentifier>. Verify your role ARN and try again." — fixed text "Role ARN ", " with Feature Name ", " cannot be found for DB Cluster: ", ". Verify your role ARN and try again."; role ARN, feature name and cluster identifier come from the request.
Emulator: code DBClusterNotFoundFault with a message of the form "DBCluster not found: <id>".
Why: a client cannot distinguish "this role/feature pair is not attached" from "this cluster does not exist", so cleanup logic retries forever or aborts.
Fix: the RemoveRoleFromDBCluster handler's error selection and the DBClusterRoleNotFoundFault message template.
Traces: rds-aurora-cluster-feature-role-add-remove#task#10.

Cause 6 of 6: DeleteDBCluster answers 404 for the cluster the fixture created (step teardown#11).
AWS: Smithy: DeleteDBCluster returns 200 with a DeleteDBClusterResult/DBCluster envelope whose Status moves to deleting.
Emulator: 404.
Why: teardown of a cluster that the same session created fails, leaking state across a client's test runs.
Fix: the DeleteDBCluster handler and the cluster state registry it resolves identifiers against.
Traces: rds-aurora-cluster-feature-role-add-remove#teardown#11.

## Evidence
setup#3 CreateDBCluster: expected 200, got 400.
task#5 AddRoleToDBCluster: expected 200 + $.AddRoleToDBClusterResponse = {ResponseMetadata:{RequestId:...}}, got 404 with that element missing.
task#7 AddRoleToDBCluster: expected 400 / Error.Code 'DBClusterRoleAlreadyExists' / message 'Role ARN <arn> is already associated with DB Cluster: <id>. Verify your role ARN and try again.'; got 404 / 'DBClusterNotFoundFault' / 'DBCluster not found: <id>'.
task#8 RemoveRoleFromDBCluster: expected 200 + $.RemoveRoleFromDBClusterResponse, got 404 with the element missing.
task#10 RemoveRoleFromDBCluster: expected Error.Code 'DBClusterRoleNotFound' / message 'Role ARN <arn> with Feature Name <feature> cannot be found for DB Cluster: <id>. Verify your role ARN and try again.'; got 'DBClusterNotFoundFault' / 'DBCluster not found: <id>'.
teardown#11 DeleteDBCluster: expected 200, got 404.

## Steps to Reproduce
Replay fixture rds-aurora-cluster-feature-role-add-remove against the emulator (steps setup#3, task#5, task#7, task#8, task#10, teardown#11). CreateDBCluster is refused at setup#3, after which every AddRoleToDBCluster / RemoveRoleFromDBCluster / DeleteDBCluster call on that identifier answers 404.
