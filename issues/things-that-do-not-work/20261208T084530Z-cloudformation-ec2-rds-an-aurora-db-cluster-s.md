Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__rds.cfn-rds-db-cluster-in-place-tag-update-retained-replacement-keeps-cluster-then-not-found
Issue-Key: cloudformation__ec2__rds.cfn-rds-db-cluster-in-place-tag-update-retained-replacement-keeps-cluster-then-not-found|_sql#24|PublishedUrlRejected|host, port = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Commit: 473cf914a0be243423acdf93bf38b57b15974d6c

# cloudformation__ec2__rds: an Aurora DB cluster's Endpoint is published on an unserved *.rds.localhost host with an ephemeral port, so no client can reach the cluster the stack created

> _Note: this issue was identified against the code base at commit `473cf914a0be243423acdf93bf38b57b15974d6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
Cause 1 of 1: the endpoint an Aurora DB cluster publishes is not an address the emulator serves, so the published connection endpoint is unusable and every scenario that has to open a client session on a CloudFormation-created DB cluster reaches no verdict.

AWS: Smithy (rds): DescribeDBClusters -> DBCluster$Endpoint is documented as "The connection endpoint for the primary instance of the DB cluster", beside DBCluster$ReaderEndpoint and DBCluster$Port. On AWS that address is a resolvable per-resource DNS name of the shape <cluster-identifier>.cluster-<hash>.<region>.rds.amazonaws.com and the cluster accepts a client session on the engine's port (3306 for aurora-mysql, 5432 for aurora-postgresql), which is also what Fn::GetAtt <DBCluster>.Endpoint.Address / .Endpoint.Port on AWS::RDS::DBCluster resolve to. Recorded behavior: after the stack settles the check reads the cluster's endpoint host and port and opens a psycopg session against it; the variable parts are the cluster identifier, the region and the engine port, the fixed part is that the host is one the service actually answers on.

Emulator: the cluster's endpoint is announced as a '<name>.cluster-<hash>.<region>.rds.localhost' host paired with an ephemeral, per-run port (the recorded run published '...cluster-<hash>.us-west-2.rds.localhost:37881' -- the identifier, hash and port are per-run values, the '.rds.localhost' host form and the ephemeral port are the defect). The replay client refuses it before dialling: simparity.published.PublishedUrlRejected -- "endpoint_host was given <host>:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address". The emulator therefore announces an address other than the one it is reached on, and the in-place tag update / retained-replacement legs of the scenario are never exercised.

Why: a client that reads Endpoint.Address and Port from DescribeDBClusters, or Fn::GetAtt Endpoint.Address from the stack, and connects to them -- which is the only supported way to reach an Aurora cluster -- cannot connect at all. Nothing that needs a live SQL session against a CloudFormation-created cluster (migrations, smoke tests, a retained cluster surviving a replacement) can work, and the failure surfaces as an unreachable host rather than as any modelled RDS error.

Fix: the endpoint publication in the RDS DB-cluster state/serializer -- the component that mints DBCluster.Endpoint, DBCluster.ReaderEndpoint and DBCluster.Port -- must publish a host the emulator actually serves together with the engine's port, and the CloudFormation AWS::RDS::DBCluster handler must expose that same value through Fn::GetAtt. Two open issues describe this same publication defect for other scenarios -- 20261201T035612Z-cloudformation-rds-an-aurora-db-cluster-s-endpoint.md and 20261126T074828Z-rds-s3-an-available-aurora-cluster-publishes-its.md -- but neither carries this check's replay key, so it is filed here with its own.

Traces: cloudformation__ec2__rds.cfn-rds-db-cluster-in-place-tag-update-retained-replacement-keeps-cluster-then-not-found.

## Evidence
Expected: the DB cluster's published endpoint is a host the emulator serves (an own host, or a loopback address for a loopback endpoint) on the engine's port, and a client session opens against it; the scenario then proceeds to the in-place tag update and the retained replacement.

Actual: the published endpoint host is '<cluster-name>.cluster-<hash>.us-west-2.rds.localhost' with an ephemeral port (recorded: ':37881'), and the replay client refuses it before connecting:
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-cfnaur-a-5c692748ed12.cluster-uqp1h1wk9hih.us-west-2.rds.localhost:37881 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
(the cluster name, hash and port are per-run values; the defect is the unserved '.rds.localhost' host form and the ephemeral port.)

## Steps to Reproduce
1. CreateStack with an AWS::RDS::DBCluster (aurora-postgresql) plus its DB subnet group in a VPC and wait for CREATE_COMPLETE.
2. Call rds:DescribeDBClusters on the created cluster (or Fn::GetAtt <DBCluster>.Endpoint.Address / .Endpoint.Port on the stack).
3. Observe Endpoint.Address is a '<id>.cluster-<hash>.<region>.rds.localhost' host and Endpoint.Port an ephemeral port.
4. Try to open a client (psycopg) session to that host:port -- the address is not one the emulator serves, so the connection cannot be made.
Replay: behavioral check cloudformation__ec2__rds.cfn-rds-db-cluster-in-place-tag-update-retained-replacement-keeps-cluster-then-not-found.
