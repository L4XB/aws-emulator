Issue-Source: trace-sweep-divergence
Issue-Trace: rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found rds-db-cluster-lifecycle-with-snapshot rds-db-cluster-state-roles-and-capacity-operations rds-global-cluster-delete-with-member rds-multi-cluster-isolation rds-aurora-serverless-data-api-managed-secret-sql-round-trip rds-aurora-serverless-v2-config-read-back rds-refarch-aur-engine-version-and-serverless-class-lookups
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBCluster|2xx->2xx|$.CreateDBClusterResponse.CreateDBClusterResult.DBCluster.Endpoint
Issue-Key: rds|CreateDBCluster|2xx->2xx|$.CreateDBClusterResponse.CreateDBClusterResult.DBCluster.ReaderEndpoint
Issue-Key: rds|DescribeDBClusters|2xx->2xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Endpoint
Issue-Key: rds|DescribeDBClusters|2xx->2xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.ReaderEndpoint
Issue-Key: rds|DeleteDBCluster|2xx->2xx|$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint
Issue-Key: rds|DeleteDBCluster|2xx->2xx|$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*].AvailabilityZones
Issue-Related: 20261108T233943Z-rds-db-cluster-envelopes-report-the-emulator-s-random.md
Issue-Commit: 0b28acc5d670b39adb9a0a35191da67f5d287ad8

# rds DBCluster envelopes publish the emulator listener port and an unserved rds.localhost endpoint, and orderable-option rows omit AvailabilityZones

> _Note: this issue was identified against the code base at commit `0b28acc5d670b39adb9a0a35191da67f5d287ad8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
Four net-new wire causes in the rds service, found by replaying simparity-wire-aws-v1. Causes 1-3 share one root cause in the DBCluster envelope projection: every operation that serialises a DBCluster publishes connection coordinates that are the emulator's own runtime values rather than the cluster's modelled ones — DBCluster.Port carries the emulator's ephemeral listener port instead of the cluster's database port, and DBCluster.Endpoint / DBCluster.ReaderEndpoint carry a generated '<cluster-id>.cluster[-ro]-<token>.<region>.rds.localhost' authority the emulator does not serve and is not reached on. Cause 4 is a separate omission in the DescribeOrderableDBInstanceOptions row projection. All four answer HTTP 200, so no SDK error surfaces and the wrong values flow straight into client configuration.

Cause 1 of 4 — CreateDBCluster (fixture rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found, step task#5).
AWS: Smithy com.amazonaws.rds#CreateDBCluster returns CreateDBClusterResult/DBCluster. CreateDBClusterMessage$Port is documented 'The port number on which the instances in the DB cluster accept connections. Valid Values: 1150-65535. Default: RDS for MySQL and Aurora MySQL - 3306; RDS for PostgreSQL and Aurora PostgreSQL - 5432'. DBCluster$Port is documented 'The port that the database engine is listening on.' So Port must echo the request's Port when given, else the engine-family default (3306 for aurora-mysql, 5432 for aurora-postgresql) — it is a function of the request and the engine, never of the server process. DBCluster$Endpoint and DBCluster$ReaderEndpoint are the cluster's writer and reader DNS addresses; DBCluster$ReaderEndpoint is documented as load-balancing connections across the Aurora Replicas, i.e. an address a client is expected to dial. The exact generated host label is per-environment and the corpus does not assert it ('<shaped-not-asserted>'); what AWS guarantees, and what the corpus asserts, is that the published authority is one the serving endpoint actually answers on.
Emulator: answers 200 with DBCluster.Port set to the emulator's ephemeral data listener port (the recorded run shows the OS-assigned port where the engine default was required), and with DBCluster.Endpoint / DBCluster.ReaderEndpoint set to a '*.rds.localhost' authority that resolves nowhere and that the emulator is not reached on (verdict host_not_own on both members).
Why: these three members are the entire connection string a client builds from a create response. A client that connects to DBCluster.Endpoint:DBCluster.Port gets a name-resolution failure on the host, and even once the host is corrected it dials a port that is neither the port it asked for nor the engine default — so provisioning code, connection-pool configuration, security-group rules keyed on the database port, and any read/write split built on ReaderEndpoint are all wrong. Nothing in the 200 response tells the client this.
Fix: the DBCluster-to-wire projection in the rds service crate (the shared envelope builder used by the create/describe/delete cluster handlers), plus the cluster record in rds state: Port must be persisted from the request (defaulting per engine family) and echoed, and Endpoint/ReaderEndpoint must be published on an authority the emulator actually serves, with the reader endpoint distinct from the writer.
Traces: rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#5 (representative); cluster also covers rds-db-cluster-lifecycle-with-snapshot#task#1, rds-db-cluster-state-roles-and-capacity-operations#setup#1, rds-global-cluster-delete-with-member#task#7, rds-multi-cluster-isolation#setup#1 and rds-multi-cluster-isolation#setup#2.

Cause 2 of 4 — DescribeDBClusters (fixture rds-aurora-serverless-data-api-managed-secret-sql-round-trip, step task#9).
AWS: Smithy com.amazonaws.rds#DescribeDBClusters returns DBClusterMessage/DBClusters with the same DBCluster shape; a read-back must report the port and endpoints the cluster was created with, so for an aurora-postgresql cluster created without an explicit Port the read-back reports 5432.
Emulator: answers 200 with DBClusters.DBCluster.Port carrying the emulator's ephemeral listener port instead of the cluster's database port, and Endpoint / ReaderEndpoint again on the unserved '<id>.cluster-<token>.<region>.rds.localhost' and '<id>.cluster-ro-<token>.<region>.rds.localhost' authorities (host_not_own on both).
Why: DescribeDBClusters is how a client rediscovers a cluster it did not create in-process (Terraform/CloudFormation refresh, a Data API caller resolving a cluster ARN, a connection factory). The read-back is therefore not merely cosmetic: it makes the recorded port non-idempotent across create and describe and keeps the published host undialable, so a refresh loop sees the port change under it and every client that connects from a describe fails.
Fix: same projection and same state field as cause 1 — the describe handler must read the persisted cluster port and the served endpoint authority, not the process listener.
Traces: rds-aurora-serverless-data-api-managed-secret-sql-round-trip#task#9 (representative); cluster also covers rds-aurora-serverless-v2-config-read-back#task#2, rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#6 and #task#9.

Cause 3 of 4 — DeleteDBCluster (fixture rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found, step task#19).
AWS: Smithy com.amazonaws.rds#DeleteDBCluster returns DeleteDBClusterResult/DBCluster — the final envelope of the cluster being deleted, carrying the same Port/Endpoint/ReaderEndpoint values the cluster held.
Emulator: answers 200 with the identical defect — Port is the emulator's ephemeral listener port rather than the cluster's database port, and Endpoint / ReaderEndpoint are the unserved '*.rds.localhost' authorities (host_not_own).
Why: the delete envelope is what a client records as the terminal state of the resource. A client that diffs the delete envelope against its stored create envelope sees the port disagree, so idempotent teardown logic and state-reconciliation checks report spurious drift on a resource that is going away.
Fix: same projection as causes 1-2; the delete handler must serialise the stored cluster record rather than re-deriving coordinates at response time.
Traces: rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#19 (representative); cluster also covers rds-db-cluster-state-roles-and-capacity-operations#teardown#13.

Cause 4 of 4 — DescribeOrderableDBInstanceOptions (fixture rds-refarch-aur-engine-version-and-serverless-class-lookups, step task#4).
AWS: Smithy com.amazonaws.rds#DescribeOrderableDBInstanceOptions is @paginated, models no errors and returns OrderableDBInstanceOptionsMessage/OrderableDBInstanceOptions. com.amazonaws.rds#OrderableDBInstanceOption models AvailabilityZones (target AvailabilityZoneList, member xmlName AvailabilityZone, element com.amazonaws.rds#AvailabilityZone with member Name), documented 'A list of Availability Zones for a DB instance'. Every orderable row therefore carries one AvailabilityZone entry per zone of the signed-for Region in which that engine/class combination may be ordered. The zone names in any one run are Region-derived and are not the requirement; the presence of the member, populated with the orderable zones, is.
Emulator: answers 200 with option rows that omit the AvailabilityZones member entirely — the replay reports OrderableDBInstanceOption[0].AvailabilityZones and OrderableDBInstanceOption[1].AvailabilityZones as missing (got None) where the recording carries the Region's zone list.
Why: this read is the only way a client learns where a DB instance class may be placed before it calls CreateDBSubnetGroup / CreateDBCluster / CreateDBInstance. An SDK deserialises the absent list as empty, so a capacity planner concludes the class is orderable in zero Availability Zones and cannot pick the two subnets a DB subnet group requires; client code that indexes the list raises instead of proceeding — a hard stop on a 200.
Fix: the DescribeOrderableDBInstanceOptions handler's row projection in the rds service crate — the function that builds each OrderableDBInstanceOption must populate AvailabilityZones with the Region's orderable zone list for every row it emits, including the serverless capacity class, instead of suppressing the member.
Traces: rds-refarch-aur-engine-version-and-serverless-class-lookups#task#4.

Related open issues (none of them carries any of the four replay keys above, so none covers these causes; the replay reports owned_by empty for all four clusters):
- 20261122T000359Z-rds-db-instance-envelopes-publish-the-emulator-s.md and 20261123T041052Z-rds-4-net-new-endpoint-publication-causes-a.md report the same class of defect on the DBInstance envelope (DBInstance.Endpoint.Port / Endpoint.Address), not on the DBCluster envelope serialised by CreateDBCluster / DescribeDBClusters / DeleteDBCluster.
- 20261201T035612Z-cloudformation-rds-an-aurora-db-cluster-s-endpoint.md, 20261208T084530Z-cloudformation-ec2-rds-an-aurora-db-cluster-s.md, 20261126T074828Z-rds-s3-an-available-aurora-cluster-publishes-its.md, 20261208T104044Z-rds-rds-data-secretsmanager-rds-rds-data-an-aurora-cluster-s-published.md and 20261208T134433Z-logs-rds-an-available-aurora-cluster-publishes-dbcluster.md report the unserved cluster host reached through CloudFormation-deployed or data-plane scenarios; they do not carry the wire keys for the create/describe/delete envelopes filed here and say nothing about DBCluster.Port.
- 20261118T210044Z-rds-2-net-new-causes-describedbclusters-publishes-an.md and 20261201T200921Z-rds-secretsmanager-rds-an-aurora-db-cluster-publishes-the-same.md report writer and reader endpoints being IDENTICAL; in these recordings they are distinct ('cluster-' vs 'cluster-ro-') and the defect is that neither authority is served.
- 20261208T112443Z-appsync-rds-rds-describeorderabledbinstanceoptions-omits-availabilityzones-on-db-serverless-rows.md reports the cause-4 omission from the BEHAVIORAL corpus only and carries no wire fixture key; 20261206T153902Z-rds-2-net-new-causes-orderable-option-rows.md reports absent capability members on those rows and explicitly records AvailabilityZones as present, so it does not cover cause 4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 112 fixtures replayed, 1155 steps (910 passed, 245 mismatched, 0 errored, 0 blocked), score 78.8%, 42 divergence clusters. 38 clusters are owned by open issues; the 4 below are net-new (owned_by empty, stub_path empty) and all carry service 'rds'.

Cause 1 — CreateDBCluster, expected 200 / actual 200, verdict mismatch, fixture rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found step task#5 (affected_count 6):
  $.CreateDBClusterResponse.CreateDBClusterResult.DBCluster.Port: value_mismatch (expected '3306', got '38643')
  $.CreateDBClusterResponse.CreateDBClusterResult.DBCluster.Endpoint: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-cl-d35a133f.cluster-bo7217y11m5o.us-west-2.rds.localhost')
  $.CreateDBClusterResponse.CreateDBClusterResult.DBCluster.ReaderEndpoint: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-cl-d35a133f.cluster-ro-bo7217y11m5o.us-west-2.rds.localhost')
  Expected 3306 is the documented aurora-mysql default port; 38643 is the emulator's ephemeral listener port. The host labels and the port number 38643 are per-run values, not requirements — the requirements are that Port equal the requested/engine-default database port and that the published authority be one the emulator serves.

Cause 2 — DescribeDBClusters, expected 200 / actual 200, verdict mismatch, fixture rds-aurora-serverless-data-api-managed-secret-sql-round-trip step task#9 (affected_count 4):
  $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Port: value_mismatch (expected '5432', got '46817')
  $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Endpoint: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-9090a552.cluster-qiymao3br1e0.us-west-2.rds.localhost')
  $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.ReaderEndpoint: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-9090a552.cluster-ro-qiymao3br1e0.us-west-2.rds.localhost')
  Expected 5432 is the documented aurora-postgresql default port.
  Other cluster members: rds-aurora-serverless-v2-config-read-back#task#2, rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#6, #task#9.

Cause 3 — DeleteDBCluster, expected 200 / actual 200, verdict mismatch, fixture rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found step task#19 (affected_count 2):
  $.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Port: value_mismatch (expected '3306', got '38643')
  $.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-cl-d35a133f.cluster-bo7217y11m5o.us-west-2.rds.localhost')
  $.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint: host_not_own (expected '<shaped-not-asserted>', got 'sim2real-probe-rds-cl-d35a133f.cluster-ro-bo7217y11m5o.us-west-2.rds.localhost')
  Other cluster member: rds-db-cluster-state-roles-and-capacity-operations#teardown#13.

Cause 4 — DescribeOrderableDBInstanceOptions, expected 200 / actual 200, verdict mismatch, fixture rds-refarch-aur-engine-version-and-serverless-class-lookups step task#4 (affected_count 1):
  $.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[0].AvailabilityZones: missing (expected {'AvailabilityZone': [{'Name': 'us-west-2a'}, {'Name': 'us-west-2b'}, {'Name': 'us-west-2c'}, {'Name': 'us-west-2d'}]}, got None)
  $.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[1].AvailabilityZones: missing (same expectation, got None)
  The four zone names are Region-derived per-run values; the requirement is that the modelled AvailabilityZones member be present and populated with the zones the engine/class may be ordered in.

Model grounding (smithy_query against services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  CreateDBClusterMessage$Port — 'The port number on which the instances in the DB cluster accept connections. Valid Values: 1150-65535. Default: RDS for MySQL and Aurora MySQL - 3306; RDS for PostgreSQL and Aurora PostgreSQL - 5432'
  DBCluster$Port — 'The port that the database engine is listening on.'
  DBCluster$ReaderEndpoint — 'The reader endpoint for the DB cluster. ... As clients request new connections to the reader endpoint, Aurora distributes the connection requests among the Aurora Replicas in the DB cluster.'
  OrderableDBInstanceOption$AvailabilityZones — 'A list of Availability Zones for a DB instance.'
All four operations model this on a 200; no error code or message is involved in any of the four causes.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout (admin /__admin/health answers 200 and the data listener accepts).
2. Cause 1: call rds CreateDBCluster for an aurora-mysql cluster WITHOUT an explicit Port (as fixture rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found step task#5 does). Read CreateDBClusterResult.DBCluster: Port must be 3306 (the documented aurora-mysql default), and Endpoint / ReaderEndpoint must be authorities the emulator actually answers on, with the reader address distinct from the writer. Observe instead that Port is the emulator's ephemeral listener port and both endpoints are '*.cluster[-ro]-<token>.<region>.rds.localhost' hosts that resolve nowhere.
3. Cause 2: call rds DescribeDBClusters for an aurora-postgresql cluster created without an explicit Port (fixture rds-aurora-serverless-data-api-managed-secret-sql-round-trip step task#9). DBClusters.DBCluster.Port must read back 5432 and the two endpoints must be served authorities; observe the ephemeral port and the unserved hosts again.
4. Cause 3: call rds DeleteDBCluster on the cluster from step 2 (fixture ...-one-writer-tags-and-not-found step task#19) and compare DeleteDBClusterResult.DBCluster with the create envelope: Port and both endpoints must agree with the created cluster; observe the same ephemeral port and unserved hosts.
5. Verify the endpoints are genuinely unserved: resolve/dial the published Endpoint and ReaderEndpoint hosts on the published Port from the replay client. AWS's published endpoint is dialable; the emulator's is not an address it is reached on.
6. Cause 4: call rds DescribeOrderableDBInstanceOptions as fixture rds-refarch-aur-engine-version-and-serverless-class-lookups step task#4 does (Aurora engine-version and serverless-class lookup, paginating on Marker). Every OrderableDBInstanceOptions entry must carry AvailabilityZones with one {Name: <zone>} element per orderable zone of the signed-for Region; observe that the member is absent from the rows.
7. Re-replay the wire corpus and confirm these four fixture steps pass: rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#5, rds-aurora-serverless-data-api-managed-secret-sql-round-trip#task#9, rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#19 and rds-refarch-aur-engine-version-and-serverless-class-lookups#task#4, together with the other members of their clusters (rds-db-cluster-lifecycle-with-snapshot#task#1, rds-db-cluster-state-roles-and-capacity-operations#setup#1 and #teardown#13, rds-global-cluster-delete-with-member#task#7, rds-multi-cluster-isolation#setup#1 and #setup#2, rds-aurora-serverless-v2-config-read-back#task#2, rds-db-cluster-aurora-mysql-provider-explicit-flags-one-writer-tags-and-not-found#task#6 and #task#9).
