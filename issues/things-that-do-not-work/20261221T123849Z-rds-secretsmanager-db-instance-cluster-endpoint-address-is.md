Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__secretsmanager.managed-password-rotation-leaves-the-open-session-and-its-transaction-intact rds__secretsmanager.master-password-rotation-invalidates-the-stale-secret-credential rds__secretsmanager.switching-to-managed-master-password-rejects-the-previous-password
Issue-Key: rds__secretsmanager.managed-password-rotation-leaves-the-open-session-and-its-transaction-intact|run#18|PublishedUrlRejected|address_dial, port_dial = ctx.endpoint_host(address, int(port))
Issue-Key: rds__secretsmanager.master-password-rotation-invalidates-the-stale-secret-credential|run#14|PublishedUrlRejected|addr_dial, port_dial = ctx.endpoint_host(addr, int(port))
Issue-Key: rds__secretsmanager.switching-to-managed-master-password-rejects-the-previous-password|run#11|PublishedUrlRejected|host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c9be2c2ed2a404780f7226d0f2bd55a93f908df6

# rds__secretsmanager: DB instance/cluster Endpoint.Address is published as an unserved *.rds.amazonaws.com host, so no managed-password rotation check can open a SQL session

> _Note: this issue was identified against the code base at commit `c9be2c2ed2a404780f7226d0f2bd55a93f908df6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: every DB endpoint the emulator publishes for these managed-master-password scenarios is a real-AWS-shaped hostname the emulator does not serve, paired with an ephemeral listener port instead of the engine's port, so none of the rotation-versus-session behavior can be observed. Failing checks: rds__secretsmanager.managed-password-rotation-leaves-the-open-session-and-its-transaction-intact, rds__secretsmanager.master-password-rotation-invalidates-the-stale-secret-credential, rds__secretsmanager.switching-to-managed-master-password-rejects-the-previous-password. All three fail identically at the first use of the published endpoint, before any SQL is sent.

AWS: Smithy (com.amazonaws.rds), shape com.amazonaws.rds#Endpoint — member Address "Specifies the DNS address of the DB instance", member Port "Specifies the port that the database engine is listening on"; the shape doc says it "represents the information you need to connect to an Amazon RDS DB instance" and names CreateDBInstance, DescribeDBInstances and DeleteDBInstance. On AWS the Address resolves to the instance's live engine listener and the Port is the engine's configured port (5432 for postgres, 3306 for the MySQL family), so a client reads Address:Port and opens a session with the password held in the RDS-managed secret. Recorded behavior: rotating the managed master password mints a new AWSCURRENT secret version whose password logs in, leaves an already-open session and its in-flight transaction intact, and makes the previous/stale credential be refused by the engine.

Emulator: DBInstance.Endpoint.Address is synthesised as <identifier>.<random-label>.<region>.rds.amazonaws.com and Endpoint.Port is an ephemeral high port of the emulator's own listener. The host is not one of the emulator's own hosts, so the published target is refused up front:
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]
The identifier, hash label, region and port are per-run values from the request and the emulator's state; the requirement is that Endpoint.Address name an address the emulator serves and that the engine answer there on its own port.

Why: a client that does what AWS documents — read Endpoint.Address/Endpoint.Port and connect with the managed secret's password — reaches nothing (or, with public DNS, real AWS). Every managed-password guarantee is therefore unverifiable: that rotation does not drop live sessions or roll back their transactions, that a stale password is refused after rotation, and that switching an existing instance to ManageMasterUserPassword invalidates the previously set password.

Fix: the DB-instance/cluster endpoint projection and state — the component that mints DBInstance.Endpoint at CreateDBInstance/ModifyDBInstance and answers DescribeDBInstances — must publish the emulator's own host and the port its engine listener is bound to, and that engine listener must be served there.

Related open issues, named rather than assumed to cover these checks (the suite marks none of the three as owned): 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md (same projection, wire-corpus replay keys only), 20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md, 20261217T130249Z-rds-an-oracle-cdb-instance-and-its-tenant.md, 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md, 20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md.

Traces: the three checks named above, all failing in context.py endpoint_host with PublishedUrlRejected on the published <...>.rds.amazonaws.com:<ephemeral port> address.

## Evidence
Expected (AWS): with ManageMasterUserPassword=True, DescribeDBInstances publishes Endpoint.Address = a DNS name resolving to the live engine listener and Endpoint.Port = the engine port; a client connects, ModifyDBInstance(RotateMasterUserPassword=True) rotates the secret, the new AWSCURRENT password logs in, the open session and its transaction survive, and the stale password is refused.

Actual (emulator): all three checks stop at the published endpoint:
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-inst-9229598eecfd.pta9oj1pvht9.us-west-2.rds.amazonaws.com:39217 ... its host is not one of the emulator's own hosts (managed-password-rotation-leaves-the-open-session-and-its-transaction-intact)
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-xsvc-inst-a095e80be1d2.bmglpmmg1bgx.us-west-2.rds.amazonaws.com:33853 ... (master-password-rotation-invalidates-the-stale-secret-credential)
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-conn-e02e544b7d3d.p3y1y0w0m0c0.us-west-2.rds.amazonaws.com:38231 ... (switching-to-managed-master-password-rejects-the-previous-password)
in each case raised at context.py line 804 (endpoint_host) via line 756 (_published_target). The identifiers, hash labels and the 39217/33853/38231 ports are per-run values; the defect is that the published host is not served by the emulator and the port is not the engine's.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. rds.CreateDBInstance (postgres) with ManageMasterUserPassword=True in the shared VPC; wait for "available".
3. Read Endpoint.Address/Endpoint.Port from DescribeDBInstances and fetch the password from the MasterUserSecret via secretsmanager:GetSecretValue.
4. Observe Address is <identifier>.<hash>.<region>.rds.amazonaws.com and Port is an ephemeral high port of the emulator's listener.
5. Attempt a psycopg connection to Address:Port: nothing on the emulator serves that host, so rotation behavior (live session survival, stale-credential refusal, switch-to-managed invalidation) cannot be exercised.
6. Replay rds__secretsmanager.managed-password-rotation-leaves-the-open-session-and-its-transaction-intact, rds__secretsmanager.master-password-rotation-invalidates-the-stale-secret-credential and rds__secretsmanager.switching-to-managed-master-password-rejects-the-previous-password to confirm.
