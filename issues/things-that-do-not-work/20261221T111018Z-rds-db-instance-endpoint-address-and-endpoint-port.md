Issue-Source: trace-sweep-divergence
Issue-Trace: rds-create-db-instance-catalog-triple
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-create-db-instance-catalog-triple rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found rds-db-subnet-group-tags-third-zone-holds-an-instance-delete-refused-in-use-and-not-found rds-delete-groups-in-use-by-instance rds-db-instance-read-replica-links-to-its-source
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBInstance|2xx->2xx|$.CreateDBInstanceResponse.CreateDBInstanceResult.DBInstance.Endpoint.Address
Issue-Key: rds|DeleteDBInstance|2xx->2xx|$.DeleteDBInstanceResponse.DeleteDBInstanceResult.DBInstance.Endpoint.Address
Issue-Key: rds|ModifyDBInstance|2xx->2xx|$.ModifyDBInstanceResponse.ModifyDBInstanceResult.DBInstance.Endpoint.Address
Issue-Key: rds|RebootDBInstance|2xx->2xx|$.RebootDBInstanceResponse.RebootDBInstanceResult.DBInstance.Endpoint.Address
Issue-Key: rds|CreateDBInstanceReadReplica|2xx->2xx|$.CreateDBInstanceReadReplicaResponse.CreateDBInstanceReadReplicaResult.DBInstance.Endpoint.Address
Issue-Related: 20261111T091517Z-rds-db-instance-read-delete-envelopes-and-the.md
Issue-Related: 20261122T000359Z-rds-db-instance-envelopes-publish-the-emulator-s.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: bd5a1a11d0c6b9057fbb98c645162119c0a621cc

# rds: DB instance Endpoint.Address and Endpoint.Port are published from the emulator's listener instead of the instance's DNS name and engine port (5 causes)

> _Note: this issue was identified against the code base at commit `bd5a1a11d0c6b9057fbb98c645162119c0a621cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Every DB-instance envelope that carries the `Endpoint` structure fills it from the emulator's own serving configuration rather than from the instance being described. Two members are wrong, and they are wrong in the same way on every operation that returns a DBInstance: `Endpoint.Address` is a synthesized `*.rds.amazonaws.com` host that the emulator does not serve and no client can resolve or connect to, and `Endpoint.Port` is the emulator's ephemeral core listener port rather than the port the engine is configured on.

Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json), shape com.amazonaws.rds#Endpoint: member `Address` is documented "Specifies the DNS address of the DB instance"; member `Port` (Integer) is documented "Specifies the port that the database engine is listening on". The doc on the shape names CreateDBInstance, DescribeDBInstances and DeleteDBInstance as the actions that return it. So both members are contracts about the instance, not about the server that answers the control-plane call.

There are FIVE causes below, one per operation that serves a diverging `Endpoint`. They share one root cause (the endpoint projection used to build `DBInstance.Endpoint`), but each is a separately recorded divergence cluster and each must be re-replayed before this issue is closed.

Cause 1 of 5: CreateDBInstance.
  AWS: on a successful CreateDBInstance, `CreateDBInstanceResult.DBInstance.Endpoint.Address` is the instance's own DNS name — `<db-instance-identifier>.<account-and-region-specific-label>.<region>.rds.amazonaws.com` — and that name resolves to the instance, so a database client can connect to it. Smithy: Endpoint.Address "Specifies the DNS address of the DB instance". The recording does not assert the literal host (expected is unasserted), because the host is environment-specific; what it asserts is that the published address is one the serving endpoint actually answers on.
  Emulator: publishes `Endpoint.Address` = a fabricated public RDS hostname of the form `<identifier>.<random-label>.us-west-2.rds.amazonaws.com`, a host the emulator is not reached on. The replay verdict is `host_not_own` on `$.CreateDBInstanceResponse.CreateDBInstanceResult.DBInstance.Endpoint.Address` (expected None, got a `*.vbyt0uxxifrg.us-west-2.rds.amazonaws.com` name).
  Why: a client that reads the endpoint out of the create response and opens a database connection to it fails at name resolution. The instance appears to exist and to have an endpoint, but nothing is reachable there, so every "create a DB and connect to it" flow breaks after a seemingly successful create.
  Fix: the CreateDBInstance handler's endpoint projection — the address must be derived from the host/authority the emulator serves the data plane on, not from an AWS-shaped template.
  Traces: rds-create-db-instance-catalog-triple#task#12 (cluster also covers rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#7, rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found#task#7, rds-db-subnet-group-tags-third-zone-holds-an-instance-delete-refused-in-use-and-not-found#task#17, rds-delete-groups-in-use-by-instance#task#8).

Cause 2 of 5: DeleteDBInstance.
  AWS: the DeleteDBInstance envelope echoes the instance as it stood, including `DeleteDBInstanceResult.DBInstance.Endpoint.Port` = the port the engine listens on (3306 for mysql/mariadb/aurora-mysql, 5432 for postgres/aurora-postgresql, 1521 for oracle, 1433 for sqlserver, or whatever `Port` the create request supplied) and `Endpoint.Address` = the instance's DNS name. Smithy: Endpoint.Port "Specifies the port that the database engine is listening on".
  Emulator: returns `Endpoint.Port` = its own ephemeral listener port (expected '3306', got '44103' — a different random high port on each boot) and `Endpoint.Address` = an unserved `*.rds.amazonaws.com` host (`host_not_own`).
  Why: a client that records the endpoint on delete (for teardown bookkeeping, or to confirm which engine port it had been using) reads a port that has nothing to do with the engine and changes every run, so any assertion on the engine's port is non-deterministic and wrong.
  Fix: the DeleteDBInstance handler's endpoint projection, same component as Cause 1.
  Traces: rds-create-db-instance-catalog-triple#task#15 (cluster also covers rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#17, rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found#task#23, rds-db-subnet-group-tags-third-zone-holds-an-instance-delete-refused-in-use-and-not-found#task#20).

Cause 3 of 5: ModifyDBInstance.
  AWS: `ModifyDBInstanceResult.DBInstance.Endpoint.Port` stays the engine's configured port across a modify that does not change `Port` (3306 for a MySQL-family instance), and `Endpoint.Address` stays the instance's resolvable DNS name.
  Emulator: `Endpoint.Port` is the emulator's listener port (expected '3306', got '35107') and `Endpoint.Address` is an unserved `*.rds.amazonaws.com` host (`host_not_own`, expected shaped-not-asserted).
  Why: a parameter-group switch or any other modify makes the client re-read the endpoint; it gets a port and a host it cannot use, so reconnect-after-modify flows fail.
  Fix: the ModifyDBInstance handler's endpoint projection.
  Traces: rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found#task#17.

Cause 4 of 5: RebootDBInstance.
  AWS: `RebootDBInstanceResult.DBInstance.Endpoint` is unchanged by a reboot — the same engine port and the same instance DNS name the instance already had.
  Emulator: `Endpoint.Port` is the emulator's listener port (expected '3306', got '35107') and `Endpoint.Address` is the unserved `*.rds.amazonaws.com` host (`host_not_own`).
  Why: reboot is precisely when a client re-resolves its endpoint; it is handed an unreachable address and a port the engine is not on.
  Fix: the RebootDBInstance handler's endpoint projection.
  Traces: rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found#task#19.

Cause 5 of 5: CreateDBInstanceReadReplica.
  AWS: `CreateDBInstanceReadReplicaResult.DBInstance.Endpoint.Address` is the replica's own resolvable DNS name, distinct from the source instance's, so a reader client can direct read traffic at it.
  Emulator: publishes a fabricated `*.rds.amazonaws.com` host for the replica that the emulator does not serve (`host_not_own`, expected None).
  Why: read-replica routing is the whole point of the operation; a replica endpoint that resolves nowhere means no read traffic can ever reach it.
  Fix: the CreateDBInstanceReadReplica handler's endpoint projection.
  Traces: rds-db-instance-read-replica-links-to-its-source#setup#3.

Related open issues that do NOT own these steps (the replay reports no owner for any of the five clusters, so they are filed here): 20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md (names DBInstance.Endpoint.Port but its replay key does not cover these steps), 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md (DB instance endpoint published as 127.0.0.1), and 20261218T201932Z-rds-an-oracle-db-instance-created-with-a.md (Oracle instance Endpoint.Address on an unserved *.rds.amazonaws.com host). None of them closes the five clusters above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, all five clusters verdict=mismatch, owned_by=[], stub_path="":

1. CreateDBInstance, 200->200, rds-create-db-instance-catalog-triple#task#12 (5 steps affected):
   $.CreateDBInstanceResponse.CreateDBInstanceResult.DBInstance.Endpoint.Address: host_not_own (expected None, got 'rdsenv-db-59d2cdc9.vbyt0uxxifrg.us-west-2.rds.amazonaws.com')

2. DeleteDBInstance, 200->200, rds-create-db-instance-catalog-triple#task#15 (4 steps affected):
   $.DeleteDBInstanceResponse.DeleteDBInstanceResult.DBInstance.Endpoint.Port: value_mismatch (expected '3306', got '44103')
   $.DeleteDBInstanceResponse.DeleteDBInstanceResult.DBInstance.Endpoint.Address: host_not_own (expected None, got 'rdsenv-db-59d2cdc9.vbyt0uxxifrg.us-west-2.rds.amazonaws.com')

3. ModifyDBInstance, 200->200, rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found#task#17:
   $.ModifyDBInstanceResponse.ModifyDBInstanceResult.DBInstance.Endpoint.Port: value_mismatch (expected '3306', got '35107')
   $.ModifyDBInstanceResponse.ModifyDBInstanceResult.DBInstance.Endpoint.Address: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-db-d404b9e0.780o20rfpma5.us-west-2.rds.amazonaws.com')

4. RebootDBInstance, 200->200, rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found#task#19:
   $.RebootDBInstanceResponse.RebootDBInstanceResult.DBInstance.Endpoint.Port: value_mismatch (expected '3306', got '35107')
   $.RebootDBInstanceResponse.RebootDBInstanceResult.DBInstance.Endpoint.Address: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-db-d404b9e0.780o20rfpma5.us-west-2.rds.amazonaws.com')

5. CreateDBInstanceReadReplica, 200->200, rds-db-instance-read-replica-links-to-its-source#setup#3:
   $.CreateDBInstanceReadReplicaResponse.CreateDBInstanceReadReplicaResult.DBInstance.Endpoint.Address: host_not_own (expected None, got 'sim2real-probe-rds-rrdst-3f2f918b.105epmx2npcf.us-west-2.rds.amazonaws.com')

The specific hostnames and the 44103/35107 port numbers above are per-run values, not requirements. The requirements are: Endpoint.Address must be a host the serving endpoint answers on, and Endpoint.Port must be the engine's configured/default port (3306 for the MySQL-family instances in these fixtures), stable across boots.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay rds-create-db-instance-catalog-triple and inspect step task#12 — CreateDBInstance's DBInstance.Endpoint.Address is a *.rds.amazonaws.com name the emulator does not serve.
3. Cause 2: same fixture, step task#15 — DeleteDBInstance returns Endpoint.Port = the emulator listener port instead of 3306, plus the same unserved Address.
4. Cause 3: replay rds-db-instance-provider-explicit-defaults-parameter-group-switch-reboot-and-not-found, step task#17 — ModifyDBInstance returns the listener port and the unserved Address.
5. Cause 4: same fixture, step task#19 — RebootDBInstance does the same.
6. Cause 5: replay rds-db-instance-read-replica-links-to-its-source, step setup#3 — CreateDBInstanceReadReplica publishes an unserved replica Address.
7. For each, attempt to resolve/connect to the published Endpoint.Address:Endpoint.Port; nothing answers.
