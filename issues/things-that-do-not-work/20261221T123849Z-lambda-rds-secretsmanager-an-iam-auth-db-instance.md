Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__rds__secretsmanager.lambda-rds-generate-auth-token-positive
Issue-Key: lambda__rds__secretsmanager.lambda-rds-generate-auth-token-positive|run#27|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c9be2c2ed2a404780f7226d0f2bd55a93f908df6

# lambda__rds__secretsmanager: an IAM-auth DB instance publishes Endpoint.Address as an unserved *.rds.amazonaws.com host, so a Lambda-generated RDS auth token can never authenticate a native Postgres connection

> _Note: this issue was identified against the code base at commit `c9be2c2ed2a404780f7226d0f2bd55a93f908df6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: a DB instance created with IAM database authentication enabled publishes a real-AWS-shaped endpoint host the emulator does not serve, so the IAM-auth round trip (generate-db-auth-token from a Lambda, then connect) is unreachable. Failing check: lambda__rds__secretsmanager.lambda-rds-generate-auth-token-positive.

AWS: Smithy (com.amazonaws.rds), shape com.amazonaws.rds#Endpoint — Address is "Specifies the DNS address of the DB instance", Port is "Specifies the port that the database engine is listening on", and the shape doc states it "represents the information you need to connect to an Amazon RDS DB instance". The RDS auth token is itself signed over that host:port pair, so the published Address is both the connect target and part of the credential. Recorded behavior: a Lambda calls rds.generate_db_auth_token for the instance endpoint and a Postgres client authenticates to Address:Port with that token as the password.

Emulator: DBInstance.Endpoint.Address is synthesised as <db-instance-identifier>.<random-label>.<region>.rds.amazonaws.com, with Endpoint.Port an ephemeral port of the emulator's own listener instead of 5432. The host is not one of the emulator's own hosts, so the published target is refused before any connection:
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]
The identifier, label, region and port are per-run values; the requirement is that Endpoint.Address name an address the emulator serves with a Postgres listener on the engine's port.

Why: a client that reads the endpoint and signs an auth token for it cannot connect at all — name resolution fails (or, with public DNS, points at real AWS). Nothing about RDS IAM authentication (token validity, expiry, the rds_iam role grant) can be exercised from a Lambda or any other client.

Fix: the DB-instance endpoint projection/state that mints DBInstance.Endpoint at CreateDBInstance and answers DescribeDBInstances must publish the emulator's own host and the engine's port, and the emulator must serve a Postgres listener there that accepts IAM auth tokens signed for that host:port.

Related open issues, named rather than assumed to cover this (the suite marks this check as owned by none of them): 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md, 20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md, 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md.

Traces: lambda__rds__secretsmanager.lambda-rds-generate-auth-token-positive, failing in context.py endpoint_host with PublishedUrlRejected.

## Evidence
Expected (AWS): after CreateDBInstance(Engine="postgres", EnableIAMDatabaseAuthentication=True) reaches "available", DescribeDBInstances publishes Endpoint.Address = a resolvable DNS name for the instance and Endpoint.Port = 5432; a Lambda generates an auth token for that host:port and a psycopg/psql client authenticates with it.

Actual (emulator):
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-iamauth-e763feefef28.12wdkwolfcyz.us-west-2.rds.amazonaws.com:38391 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The instance identifier, hash label and the 38391 port are per-run values; the defect is the unserved host and the non-engine port.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a security group and DB subnet group in the shared VPC, then rds.CreateDBInstance with Engine="postgres" and EnableIAMDatabaseAuthentication=True; wait for "available".
3. Read Endpoint.Address and Endpoint.Port from DescribeDBInstances.
4. Observe Address is <identifier>.<hash>.<region>.rds.amazonaws.com and Port is an ephemeral high port.
5. Generate an RDS auth token for that host:port and attempt a Postgres connection: nothing on the emulator serves that host, so the IAM-auth round trip never runs.
6. Replay lambda__rds__secretsmanager.lambda-rds-generate-auth-token-positive to confirm.
