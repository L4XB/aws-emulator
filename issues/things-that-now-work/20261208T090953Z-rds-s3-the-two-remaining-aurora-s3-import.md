Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive rds__s3.deploy-rds-aurora-s3-import-extension-positive
Issue-Key: rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive|run#19|PublishedUrlRejected|endpoint, port = ctx.endpoint_host(outputs["ClusterEndpoint"], int(outputs["ClusterPort"]))
Issue-Key: rds__s3.deploy-rds-aurora-s3-import-extension-positive|run#25|PublishedUrlRejected|endpoint, port = ctx.endpoint_host(endpoint, port)
Issue-Commit: 8bc6fcf398f8d850f4cda4da7cfc8d6ce8ac5e87

# rds__s3: the two remaining Aurora S3-import positive checks are ungradeable — DescribeDBClusters publishes the cluster Endpoint on an unserved '<id>.cluster-<token>.<region>.rds.localhost' host

> _Note: this issue was identified against the code base at commit `8bc6fcf398f8d850f4cda4da7cfc8d6ce8ac5e87`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
1 cause, grounded in 2 failing checks.

Cause 1 of 1: the DB cluster endpoint address the RDS control plane publishes for an Aurora cluster is a host the emulator does not serve, so the replay client refuses it before any SQL session can be opened. The two S3-import positive scenarios (CFN-deployed Aurora MySQL with an aws_default_s3_role parameter running LOAD DATA FROM S3, and Aurora PostgreSQL running aws_s3.table_import_from_s3) therefore reach no verdict at all.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) documents DBCluster$Endpoint as "The connection endpoint for the primary instance of the DB cluster", paired with DBCluster$Port. For an Aurora cluster AWS's form is <cluster-identifier>.cluster-<token>.<region>.rds.amazonaws.com and a TCP/engine connect to Endpoint:Port is accepted as soon as DBCluster$Status is 'available'. The requirement restated for an emulator: the address announced in Endpoint must be an address the emulator itself answers on — its own host[:port], a documented own host, or a loopback address for a loopback endpoint — and the engine listener must accept connections there while the cluster reports available.

Emulator: CreateDBCluster/DescribeDBClusters publish Endpoint as an AWS-shaped name whose domain is '.rds.localhost'. The general form is <cluster-identifier>.cluster-<random-token>.<region>.rds.localhost paired with an ephemeral port; the identifier, token and port are per-run values and are not part of the requirement. That host is not one of the emulator's own hosts, so the client refuses it without dialing: 'simparity.published.PublishedUrlRejected: endpoint_host was given <host>:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address'. No HTTP status or error code is involved — the control plane answers 200 with an unreachable address.

Why: a client that does the only documented thing — read Endpoint/Port off an available cluster and connect — can never reach the engine. Both halves of the RDS-to-S3 import integration are unobservable: the IAM role association, the aws_default_s3_role cluster parameter, LOAD DATA FROM S3 on MySQL and aws_s3.table_import_from_s3 on PostgreSQL all require a live wire-protocol session that the published address cannot provide.

Fix: the rds crate's endpoint publication — the component that fills DBCluster.Endpoint/ReaderEndpoint/Port at create and at describe — must announce an address the emulator actually serves the engine on, and the engine listener must accept connections on it for as long as the cluster reports available. The open issue 20261126T074828Z-rds-s3-an-available-aurora-cluster-publishes-its.md describes the same publication seam for five OTHER rds__s3 checks, and 20261201T035612Z-cloudformation-rds-an-aurora-db-cluster-s-endpoint.md for the CloudFormation pair; the replay suite reports neither as owning the two checks filed here, so they are filed as their own work item.

Traces: rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive; rds__s3.deploy-rds-aurora-s3-import-extension-positive.

## Evidence
Expected (AWS): DBCluster.Endpoint is a connectable address for the cluster's primary instance; an engine connect to Endpoint:Port on an 'available' cluster is accepted.

Actual (emulator) — both checks die on the published host, in context.py endpoint_host -> _published_target:

  [mismatch] rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive
    simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-xsvc-auc-9e39acd22cd8.cluster-pd0b6k4daf0q.us-west-2.rds.localhost:41145 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

  [mismatch] rds__s3.deploy-rds-aurora-s3-import-extension-positive
    simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-xsvc-aur-5857967acd6c.cluster-7wetbi0hijkp.us-west-2.rds.localhost:44529 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The cluster identifiers, cluster- tokens and ports above are per-run values filling the template <cluster-identifier>.cluster-<token>.<region>.rds.localhost:<ephemeral-port>. The fixed, diverging part is the '.rds.localhost' host the emulator does not serve.

## Steps to Reproduce
1. Deploy (CloudFormation or CLI) an Aurora MySQL cluster plus a writer instance, associate an IAM role and set the aws_default_s3_role cluster parameter; wait until DescribeDBClusters reports Status=available.
2. Read DBCluster.Endpoint and DBCluster.Port from the response.
3. Observe the host is <cluster-id>.cluster-<token>.<region>.rds.localhost — not an address the emulator serves — so no MySQL/PostgreSQL session can be opened and LOAD DATA FROM S3 / aws_s3.table_import_from_s3 are never executed.
4. Repeat for an Aurora PostgreSQL cluster deployed with an s3Import-associated role.
5. Replay checks: rds__s3.deploy-cfn-rds-instance-with-s3-import-role-positive, rds__s3.deploy-rds-aurora-s3-import-extension-positive
