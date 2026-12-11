Issue-Source: trace-sweep-divergence
Issue-Trace: docdb-cluster-create-refuses-invalid-user-name-identifier-and-password
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: docdb-cluster-create-refuses-invalid-user-name-identifier-and-password docdb-instance-not-found-envelope-variants
Issue-Shape-Id: com.amazonaws.docdb#AmazonRDSv19
Issue-Key: docdb|CreateDBCluster|4xx->2xx|$.ErrorResponse
Issue-Key: docdb|CreateDBCluster|4xx->2xx|status
Issue-Key: docdb|DescribeDBClusters|4xx->2xx|$.ErrorResponse
Issue-Key: docdb|DescribeDBClusters|4xx->2xx|status
Issue-Key: docdb|DeleteDBSubnetGroup|2xx->4xx|status
Issue-Key: docdb|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: docdb|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: docdb|ApplyPendingMaintenanceAction|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19
Issue-Commit: 3521b8d1e32f31d855df90aaff6760991dc84f80

# DocDB control plane returns the wrong error outcome for refused and missing-resource requests

> _Note: this issue was identified against the code base at commit `3521b8d1e32f31d855df90aaff6760991dc84f80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster, DescribeDBClusters, DeleteDBSubnetGroup, ApplyPendingMaintenanceAction

## Description
FOUR net-new wire divergences in the docdb (com.amazonaws.docdb#AmazonRDSv19, awsQuery) control plane, one shared fault: when AWS refuses a request the emulator does not produce the modeled refusal — it either succeeds (200) or answers with a different fault code, status and message than the one AWS raises. Three of the four live in one fixture and cascade from the first (an invalid cluster is admitted, so every later step sees a cluster that must not exist); the fourth is the not-found envelope of ApplyPendingMaintenanceAction. ALL FOUR causes must be closed before this issue is submitted.

=== Cause 1 of 4: CreateDBCluster admits a MasterUsername that is a reserved word instead of refusing it with 400 InvalidParameterValue (fixture docdb-cluster-create-refuses-invalid-user-name-identifier-and-password, step task#9) ===
AWS: Smithy models CreateDBClusterMessage$MasterUsername as a plain String with no pattern or length constraint and binds no InvalidParameterValue to the operation, so this is recorded behavior only: the awsQuery envelope AWS returns for a MasterUsername that the engine reserves is HTTP 400 with ErrorResponse.Error.Type 'Sender', Error.Code 'InvalidParameterValue' and Error.Message 'MasterUsername <username> cannot be used as it is a reserved word used by the engine'. In that message the fixed text is 'MasterUsername ' ... ' cannot be used as it is a reserved word used by the engine' and the only variable part is the MasterUsername value taken verbatim from the request (the recording's 'serviceadmin' is that request's value, not part of the template). RequestId is a per-run value and is asserted only as shaped.
Emulator: status 200 with a CreateDBClusterResponse — replay reports 'status: expected 400, got 200' and '$.ErrorResponse: missing'. No reserved-word check runs on MasterUsername, so the cluster is created.
Why: a client that relies on the control plane to reject reserved master usernames gets a cluster whose master credential the real engine would never have accepted. The failure surfaces later, at connect time or at the first real deployment, instead of at the API call, and provisioning code that branches on InvalidParameterValue to pick another username never takes that branch.
Fix: CreateDBCluster's input validation in the docdb service crate (the handler's pre-state validation step, ahead of the record mint), which must reject reserved master usernames with the Sender/InvalidParameterValue awsQuery envelope at 400.

=== Cause 2 of 4: DescribeDBClusters answers 200 for a cluster identifier that does not exist instead of 404 DBClusterNotFoundFault (fixture docdb-cluster-create-refuses-invalid-user-name-identifier-and-password, step task#15) ===
AWS: Smithy binds DBClusterNotFoundFault to DescribeDBClusters — errorKind client, httpError 404, awsQueryError code 'DBClusterNotFoundFault', doc 'DBClusterIdentifier doesn't refer to an existing cluster'. The recorded envelope is HTTP 404, Error.Type 'Sender', Error.Code 'DBClusterNotFoundFault', Error.Message 'DBCluster <identifier> not found.' — fixed text 'DBCluster ' + ' not found.' around the DBClusterIdentifier taken from the request (the recording's identifier is that run's name).
Emulator: status 200 with a DescribeDBClustersResponse — replay reports 'status: expected 404, got 200' and '$.ErrorResponse: missing'. A DBClusterIdentifier that matches no cluster is served as a successful describe.
Why: a client cannot distinguish 'this cluster does not exist' from 'this cluster exists', so the waiter/existence idiom (describe, catch DBClusterNotFoundFault) never terminates correctly and delete-then-verify loops report a deleted cluster as present.
Hypothesis: this step is downstream of cause 1 — the identifier it probes is the cluster whose create AWS refused, so the emulator finds the record it should never have minted. Closing cause 1 may remove this divergence, but the lookup path must still raise DBClusterNotFoundFault for an identifier with no record, which is what this cause requires.
Fix: the DescribeDBClusters handler's identifier lookup in the docdb service crate — a filter on DBClusterIdentifier that resolves to no record must raise DBClusterNotFoundFault (404) rather than serialize an empty/filled success.

=== Cause 3 of 4: DeleteDBSubnetGroup refuses a subnet group AWS deletes, answering 400 instead of 200 (fixture docdb-cluster-create-refuses-invalid-user-name-identifier-and-password, step teardown#17) ===
AWS: Smithy models DeleteDBSubnetGroup with an empty output and binds only DBSubnetGroupNotFoundFault (404), InvalidDBSubnetGroupStateFault (400, 'The subnet group can't be deleted because it's in use') and InvalidDBSubnetStateFault (400). Deleting a subnet group that exists and holds no cluster is a success: HTTP 200 with a DeleteDBSubnetGroupResponse envelope carrying only ResponseMetadata.
Emulator: status 400 — replay reports 'status: expected 200, got 400' for the teardown delete of the fixture's subnet group.
Why: teardown cannot complete. Every fixture or client that provisions a subnet group, exercises it and cleans up leaves the group behind and, on the next run, collides with the leftover name; a CloudFormation-style delete of the enclosing stack fails on a resource AWS removes without complaint.
Hypothesis: also downstream of cause 1 — the wrongly admitted cluster still references the subnet group, so the in-use guard raises InvalidDBSubnetGroupStateFault. The replay detail reports only the status, so the emitted code is not asserted here; the requirement is that a subnet group with no live member is deleted with 200.
Fix: the DeleteDBSubnetGroup handler's in-use guard and the cluster-record teardown it consults in the docdb service crate's state (a cluster that was never validly created, or that has been deleted, must not hold the group).

=== Cause 4 of 4: ApplyPendingMaintenanceAction raises 400 InvalidParameterValue for an unknown resource where AWS raises 404 ResourceNotFoundFault (fixture docdb-instance-not-found-envelope-variants, step task#5) ===
AWS: Smithy binds ResourceNotFoundFault to ApplyPendingMaintenanceAction — errorKind client, httpError 404, awsQueryError code 'ResourceNotFoundFault', doc 'The specified resource ID was not found'. The recorded envelope is HTTP 404, Error.Type 'Sender', Error.Code 'ResourceNotFoundFault', Error.Message 'Resource not found: <resource identifier>' — fixed text 'Resource not found: ' followed by the ResourceIdentifier exactly as the request supplied it.
Emulator: status 400 with Error.Code 'InvalidParameterValue' and Error.Message 'Unknown resource: arn:aws:rds:<region>:<account>:cluster:<identifier>'. Three things diverge at once: the status (400 vs 404), the error code (InvalidParameterValue vs ResourceNotFoundFault) and the message, whose fixed text is 'Unknown resource: ' instead of 'Resource not found: ' and whose variable part is a synthesized cluster ARN instead of the identifier the request named.
Why: a client that catches ResourceNotFoundFault to decide 'this resource is gone' sees an InvalidParameterValue instead and treats a missing resource as a malformed request — it retries or aborts rather than skipping. The 400 also puts the failure in the wrong retry class, and the ARN in the message makes the text undiagnosable against the identifier the caller passed.
Fix: the ApplyPendingMaintenanceAction handler's resource resolution and its error mapping in the docdb service crate — an unresolvable ResourceIdentifier must map to ResourceNotFoundFault (404) with the 'Resource not found: <ResourceIdentifier>' message, not to the generic invalid-parameter path.

No open issue names any of these four: the docdb issues currently open cover endpoint addresses (20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md), omitted response members (20261129T145819Z-docdb-cluster-and-instance-records-omit-response-elements.md) and cloudformation/docdb-elastic faults, none of which carries a replay key for these steps.

Traces: docdb-cluster-create-refuses-invalid-user-name-identifier-and-password#task#9 (cause 1); docdb-cluster-create-refuses-invalid-user-name-identifier-and-password#task#15 (cause 2); docdb-cluster-create-refuses-invalid-user-name-identifier-and-password#teardown#17 (cause 3); docdb-instance-not-found-envelope-variants#task#5 (cause 4).

## Evidence
Cause 1 — fixture docdb-cluster-create-refuses-invalid-user-name-identifier-and-password, step task#9, CreateDBCluster, expected status 400 / actual 200.
Expected (AWS, recorded): ErrorResponse = {Error: {Type: 'Sender', Code: 'InvalidParameterValue', Message: 'MasterUsername <username> cannot be used as it is a reserved word used by the engine'}, RequestId: <shaped-not-asserted>}.
Actual (emulator): 'status: expected 400, got 200' and '$.ErrorResponse: missing (... got None)' — a 200 CreateDBClusterResponse.

Cause 2 — same fixture, step task#15, DescribeDBClusters, expected status 404 / actual 200.
Expected (AWS, recorded): ErrorResponse = {Error: {Type: 'Sender', Code: 'DBClusterNotFoundFault', Message: 'DBCluster <identifier> not found.'}, RequestId: <shaped-not-asserted>}.
Actual (emulator): 'status: expected 404, got 200' and '$.ErrorResponse: missing' — a 200 DescribeDBClustersResponse.

Cause 3 — same fixture, step teardown#17, DeleteDBSubnetGroup, expected status 200 / actual 400.
Actual (emulator): 'status: expected 200, got 400'. Only the status is asserted by the cluster; the delete of an unreferenced subnet group must be a 200 DeleteDBSubnetGroupResponse.

Cause 4 — fixture docdb-instance-not-found-envelope-variants, step task#5, ApplyPendingMaintenanceAction, expected status 404 / actual 400.
Expected (AWS, recorded): Error.Code 'ResourceNotFoundFault', Error.Message 'Resource not found: <resource identifier from the request>'.
Actual (emulator): '$.ErrorResponse.Error.Code: value_mismatch (expected "ResourceNotFoundFault", got "InvalidParameterValue")'; '$.ErrorResponse.Error.Message: value_mismatch (expected "Resource not found: sim2real-probe-docdb-nocluster-1b7fe834", got "Unknown resource: arn:aws:rds:us-west-2:000000000000:cluster:sim2real-probe-docdb-nocluster-1b7fe834")' — the identifier, region and account in those strings are this run's values; the reportable divergence is the status, the code and the message's fixed text plus its substituted ARN.

Model grounding (services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json): DescribeDBClusters errors = [DBClusterNotFoundFault httpError 404, awsQueryError DBClusterNotFoundFault/404]; ApplyPendingMaintenanceAction errors include ResourceNotFoundFault httpError 404, awsQueryError ResourceNotFoundFault/404; DeleteDBSubnetGroup output = Unit with errors DBSubnetGroupNotFoundFault/404, InvalidDBSubnetGroupStateFault/400 ('The subnet group can't be deleted because it's in use'), InvalidDBSubnetStateFault/400; CreateDBClusterMessage$MasterUsername is an unconstrained String and InvalidParameterValue is not bound to the operation (hence 'recorded behavior only' for cause 1).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay fixture docdb-cluster-create-refuses-invalid-user-name-identifier-and-password end to end (ec2 VPC/subnets, docdb CreateDBSubnetGroup, then the refusal probes, then teardown).
3. Cause 1 — at step task#9, CreateDBCluster with a MasterUsername the engine reserves (the recording uses 'serviceadmin'). The emulator answers 200 and mints the cluster. Expected: HTTP 400, ErrorResponse.Error.Code 'InvalidParameterValue', Message 'MasterUsername <username> cannot be used as it is a reserved word used by the engine'.
4. Cause 2 — at step task#15, DescribeDBClusters for that refused cluster's identifier. The emulator answers 200. Expected: HTTP 404, Error.Code 'DBClusterNotFoundFault', Message 'DBCluster <identifier> not found.'
5. Cause 3 — at step teardown#17, DeleteDBSubnetGroup for the fixture's subnet group. The emulator answers 400. Expected: HTTP 200 DeleteDBSubnetGroupResponse.
6. Cause 4 — replay fixture docdb-instance-not-found-envelope-variants, step task#5: ApplyPendingMaintenanceAction naming a cluster/instance that does not exist. The emulator answers 400 InvalidParameterValue 'Unknown resource: <synthesized ARN>'. Expected: 404 ResourceNotFoundFault 'Resource not found: <ResourceIdentifier as supplied>'.
7. Equivalently, replay the whole simparity-wire-aws-v1 corpus and read the docdb divergence clusters for CreateDBCluster (status 400->200), DescribeDBClusters (status 404->200), DeleteDBSubnetGroup (status 200->400) and ApplyPendingMaintenanceAction (status 404->400).
