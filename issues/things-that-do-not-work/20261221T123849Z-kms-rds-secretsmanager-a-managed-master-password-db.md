Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__rds__secretsmanager.xsvc-rds-2-disabled-secret-cmk-blocks-credential-fetch-not-sql-login
Issue-Key: kms__rds__secretsmanager.xsvc-rds-2-disabled-secret-cmk-blocks-credential-fetch-not-sql-login|run#21|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c9be2c2ed2a404780f7226d0f2bd55a93f908df6

# kms__rds__secretsmanager: a managed-master-password DB instance publishes Endpoint.Address as an unserved *.rds.amazonaws.com host, so the CMK-disabled SQL-login behavior cannot be exercised

> _Note: this issue was identified against the code base at commit `c9be2c2ed2a404780f7226d0f2bd55a93f908df6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: a DB instance created with ManageMasterUserPassword=True publishes a real-AWS-shaped endpoint host the emulator does not serve, so the native Postgres plane of the check is unreachable and the KMS key-state behavior around the RDS-managed secret cannot be observed at all. Failing check: kms__rds__secretsmanager.xsvc-rds-2-disabled-secret-cmk-blocks-credential-fetch-not-sql-login.

AWS: Smithy (com.amazonaws.rds), shape com.amazonaws.rds#Endpoint — member Address is documented "Specifies the DNS address of the DB instance" and member Port "Specifies the port that the database engine is listening on"; the shape doc says it "represents the information you need to connect to an Amazon RDS DB instance" and names CreateDBInstance, DescribeDBInstances and DeleteDBInstance as the actions returning it. On AWS the published Address resolves to the instance's live engine listener and Port is the engine's configured port (5432 for postgres), so a client that reads Address:Port opens a session as the master user. Recorded behavior: with the instance's MasterUserSecret encrypted under a customer CMK, disabling the CMK makes secretsmanager:GetSecretValue fail with DecryptionFailure while the engine still accepts the already-known password and open sessions keep working; re-enabling the CMK returns the same password at the same VersionId.

Emulator: DBInstance.Endpoint.Address is synthesised as <db-instance-identifier>.<random-label>.<region>.rds.amazonaws.com with Endpoint.Port set to an ephemeral high port of the emulator's own listener rather than the engine port. That host is not one of the emulator's own hosts and nothing listens on it, so the published target is refused before any SQL traffic is attempted:
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]
The identifier, label, region and port in that diagnosis are per-run values from the request and the emulator's state; the requirement is only that Endpoint.Address name an address the emulator itself serves and that a Postgres listener answer there on the engine's port.

Why: a client doing exactly what AWS documents — read Endpoint.Address/Endpoint.Port and open a database connection — is handed an address that does not resolve to the emulator (and on a host with public DNS resolves toward real AWS). The whole cross-service contract under test is therefore invisible: that a disabled CMK blocks the credential fetch (DecryptionFailure from GetSecretValue) but never blocks an engine login or an open session.

Fix: the DB-instance endpoint projection/state — the component that mints DBInstance.Endpoint at CreateDBInstance and answers DescribeDBInstances — must publish the emulator's own host and the port its Postgres listener is bound to, and a Postgres-protocol listener must be served there.

Related open issues, named rather than assumed to cover this (the suite marks this check as owned by none of them): 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md (wire corpus, same projection, different replay keys), 20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md (Oracle variant), 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md and 20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md.

Traces: kms__rds__secretsmanager.xsvc-rds-2-disabled-secret-cmk-blocks-credential-fetch-not-sql-login, failing in context.py endpoint_host with PublishedUrlRejected.

## Evidence
Expected (AWS): CreateDBInstance(Engine="postgres", ManageMasterUserPassword=True, MasterUserSecretKmsKeyId=<cmk arn>) then DescribeDBInstances returns Endpoint.Address = a DNS name that resolves to the instance's live Postgres listener and Endpoint.Port = 5432; a psycopg client connects to Address:Port with the password from the managed secret, and after kms:DisableKey the GetSecretValue call fails with DecryptionFailure while the SQL session continues to work.

Actual (emulator): the harness refuses the published target before any connection is attempted:
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-xsvc-sql-0f0b9175947e.d86gngyocfyj.us-west-2.rds.amazonaws.com:41799 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The identifier, hash label and the 41799 port in that string are per-run values, not requirements; the defect is that the host is not one the emulator serves and the port is not the engine's.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. kms.CreateKey (ENCRYPT_DECRYPT), then rds.CreateDBInstance with Engine="postgres", ManageMasterUserPassword=True, MasterUserSecretKmsKeyId=<key arn>, a DB subnet group and security group, PubliclyAccessible=False; wait for DBInstanceStatus "available".
3. Read DBInstance.Endpoint.Address and DBInstance.Endpoint.Port from DescribeDBInstances.
4. Observe Address is <identifier>.<hash>.<region>.rds.amazonaws.com and Port is an ephemeral high port — not an address/port the emulator serves.
5. Attempt a psycopg connection to Address:Port as the master user: nothing on the emulator answers that host, so the CMK-disabled credential-fetch vs SQL-login behavior cannot be observed.
6. Replay kms__rds__secretsmanager.xsvc-rds-2-disabled-secret-cmk-blocks-credential-fetch-not-sql-login to confirm.
