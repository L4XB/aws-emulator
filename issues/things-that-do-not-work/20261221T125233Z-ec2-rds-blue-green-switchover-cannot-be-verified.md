Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__rds.blue-green-switchover-old-blue-read-only-and-automated-backups-retained
Issue-Key: ec2__rds.blue-green-switchover-old-blue-read-only-and-automated-backups-retained|run#15|PublishedUrlRejected|src_host_dial, src_port_dial = ctx.endpoint_host(src_host, int(src_port))
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8

# ec2__rds: blue/green switchover cannot be verified — the old blue instance's Endpoint.Address is published as an unserved *.rds.amazonaws.com host

> _Note: this issue was identified against the code base at commit `1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Cause 1 of 1: the DB instance publishes Endpoint.Address as a synthesized `<identifier>.<12-char-label>.<region>.rds.amazonaws.com` host the emulator does not serve, so after a blue/green switchover the check cannot connect to the renamed old-blue instance and cannot observe that it is read-only while its automated backups are retained. Failing check: ec2__rds.blue-green-switchover-old-blue-read-only-and-automated-backups-retained.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json), com.amazonaws.rds#Endpoint — `Address` is "Specifies the DNS address of the DB instance", `Port` "Specifies the port that the database engine is listening on"; the shape "represents the information you need to connect to an Amazon RDS DB instance". After SwitchoverBlueGreenDeployment AWS renames the instances and each keeps a resolvable endpoint, so a client can connect to the demoted old blue and observe that writes are refused. Recorded behavior: the check connects to the old blue endpoint after the switchover and asserts it serves reads but refuses writes, and that its automated backups still exist.

Emulator: publishes an AWS-shaped public RDS hostname it is not reached on, so the published target is refused before any connection:
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
That sentence is the fixed requirement text; the identifier, label, region and port are per-run values from the request and the emulator's state.

Why: the whole value of a blue/green switchover is that the application's endpoint keeps serving and the demoted instance stays available read-only for rollback; with an unreachable address neither side of the switchover can be used or verified.

Fix: the DB-instance endpoint projection in the rds service (the component that mints Endpoint.Address at CreateDBInstance/blue-green rename and answers DescribeDBInstances) must publish an own host of the emulator with an engine listener bound to Endpoint.Port.

Related open issues, named rather than assumed to cover this: 20261217T020504Z-ec2-rds-6-net-new-causes-clone-group.md (other ec2__rds causes, not this check), 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md and 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md. The suite does not mark this check as owned.

Traces: ec2__rds.blue-green-switchover-old-blue-read-only-and-automated-backups-retained, failing in context.py endpoint_host with PublishedUrlRejected.

## Evidence
Expected (AWS): after SwitchoverBlueGreenDeployment, a client connects to the renamed old-blue instance's Endpoint.Address:Endpoint.Port, reads succeed, writes are refused, and DescribeDBInstanceAutomatedBackups still lists its retained backups.

Actual (emulator):
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-bgsrc-55f84acbac16.wydv7ct1ahcm.us-west-2.rds.amazonaws.com:37339 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The identifier, label and port are per-run values; the defect is that the published host is not one the emulator serves.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a source DB instance, create a blue/green deployment over it and switch it over.
3. Read the old-blue instance's Endpoint.Address/Port from DescribeDBInstances — it is <identifier>.<label>.<region>.rds.amazonaws.com on the emulator's listener port.
4. Attempt a SQL session there to check read-only behavior: the host does not resolve to the emulator.
5. Replay ec2__rds.blue-green-switchover-old-blue-read-only-and-automated-backups-retained to confirm.
