Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__rds.cfn-rds-db-instance-in-place-tag-update-retained-replacement-keeps-rows-then-not-found
Issue-Key: cloudformation__ec2__rds.cfn-rds-db-instance-in-place-tag-update-retained-replacement-keeps-rows-then-not-found|_sql#21|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8

# cloudformation__ec2__rds: a CFN-deployed DB instance publishes Endpoint.Address as an unserved *.rds.amazonaws.com host, so the in-place-update/replacement row-retention check can never connect

> _Note: this issue was identified against the code base at commit `1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Cause 1 of 1: the DB instance created by an AWS::RDS::DBInstance stack resource publishes Endpoint.Address as a synthesized `<identifier>.<12-char-label>.<region>.rds.amazonaws.com` host the emulator does not serve, so the check cannot open a SQL session and cannot observe whether rows survive an in-place tag update and are carried/abandoned across a replacement. Failing check: cloudformation__ec2__rds.cfn-rds-db-instance-in-place-tag-update-retained-replacement-keeps-rows-then-not-found.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json), com.amazonaws.rds#Endpoint — `Address` is "Specifies the DNS address of the DB instance", `Port` "Specifies the port that the database engine is listening on"; the shape "represents the information you need to connect to an Amazon RDS DB instance". CloudFormation surfaces the same value through Fn::GetAtt <AWS::RDS::DBInstance>.Endpoint.Address, and on AWS it resolves to the instance's live engine listener. Recorded behavior: the check deploys the stack, reads the instance endpoint and writes/reads rows over a SQL session across the update.

Emulator: publishes an AWS-shaped public RDS hostname it is not reached on, so the published target is refused before any connection:
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
That sentence is the fixed requirement text; the identifier, label, region and port are per-run values from the request and the emulator's state.

Why: a stack whose whole purpose is to stand up a usable database hands the client an endpoint that resolves nowhere, so no application deployed by that stack can connect and the retained-vs-replaced data semantics of an update cannot be relied on.

Fix: the DB-instance endpoint projection in the rds service (the component that mints Endpoint.Address at CreateDBInstance and answers DescribeDBInstances, and that CloudFormation's AWS::RDS::DBInstance GetAtt reads) must publish an own host of the emulator with an engine listener bound to Endpoint.Port.

Related open issues, named rather than assumed to cover this: 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md and 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md. The suite does not mark this check as owned.

Traces: cloudformation__ec2__rds.cfn-rds-db-instance-in-place-tag-update-retained-replacement-keeps-rows-then-not-found, failing in context.py endpoint_host with PublishedUrlRejected.

## Evidence
Expected (AWS): after the stack reaches CREATE_COMPLETE, the DB instance's Endpoint.Address resolves to the engine and a SQL client writes rows, then re-reads them after an in-place (tag-only) update and finds the replacement instance holding the carried rows.

Actual (emulator):
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-cfndb-a-9131c60aa8f1.jujwoiiqrdlh.us-west-2.rds.amazonaws.com:38665 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The identifier, label and port are per-run values; the defect is that the published host is not one the emulator serves.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateStack with an AWS::RDS::DBInstance resource over the run's VPC/subnets; wait for CREATE_COMPLETE.
3. Read the instance's Endpoint.Address/Port (DescribeDBInstances or Fn::GetAtt Endpoint.Address) — it is <identifier>.<label>.<region>.rds.amazonaws.com on the emulator's listener port.
4. Attempt a SQL connection to Address:Port — the host does not resolve to the emulator.
5. Replay cloudformation__ec2__rds.cfn-rds-db-instance-in-place-tag-update-retained-replacement-keeps-rows-then-not-found to confirm.
