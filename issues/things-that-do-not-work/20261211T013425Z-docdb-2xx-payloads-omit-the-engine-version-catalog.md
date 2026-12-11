Issue-Source: trace-sweep-divergence
Issue-Trace: docdb-catalog-describe-db-engine-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: docdb-catalog-describe-db-engine-versions docdb-cluster-create-accepts-underscore-user-name
Issue-Shape-Id: com.amazonaws.docdb#AmazonRDSv19
Issue-Key: docdb|DescribeDBEngineVersions|2xx->2xx|$.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[*]
Issue-Key: docdb|DeleteDBCluster|2xx->2xx|$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint
Issue-Key: docdb|DeleteDBCluster|2xx->2xx|$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19
Issue-Commit: 3521b8d1e32f31d855df90aaff6760991dc84f80

# DocDB 2xx payloads omit the engine-version catalog and publish loopback cluster endpoints

> _Note: this issue was identified against the code base at commit `3521b8d1e32f31d855df90aaff6760991dc84f80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBEngineVersions, DeleteDBCluster

## Description
TWO net-new wire divergences in the docdb (com.amazonaws.docdb#AmazonRDSv19, awsQuery) control plane, one shared fault: the status is 200 and the envelope is well formed, but the payload does not carry the content AWS puts in it — a catalog read comes back with no catalog, and a cluster projection publishes a bare loopback IP where AWS publishes the cluster's two DNS endpoints. BOTH causes must be closed before this issue is submitted.

=== Cause 1 of 2: DescribeDBEngineVersions returns an empty DBEngineVersions list, so the DocumentDB engine-version catalog is unreadable (fixture docdb-catalog-describe-db-engine-versions, step task#1) ===
AWS: Smithy models DescribeDBEngineVersions with input DescribeDBEngineVersionsMessage (all members optional: Engine, EngineVersion, DBParameterGroupFamily, Filters, MaxRecords, Marker, DefaultOnly, ...), output DBEngineVersionMessage {Marker, DBEngineVersions: DBEngineVersionList}, no modeled errors, paginated over DBEngineVersions. DBEngineVersion is documented as 'Detailed information about an engine version' with Engine, EngineVersion, DBParameterGroupFamily, DBEngineVersionDescription, ValidUpgradeTarget ('A list of engine versions that this database engine version can be upgraded to'), SupportedCACertificateIdentifiers, SupportsCertificateRotationWithoutRestart and the other Supports* flags. The catalog's content is recorded behavior: an unfiltered call returns the service's full set of docdb engine versions — the recording carries eight DBEngineVersion entries for Engine 'docdb' spanning the docdb3.6/4.0/5.0/8.0 parameter-group families, each with its EngineVersion plus MajorEngineVersion/MinorEngineVersion split, DBEngineVersionDescription 'Amazon DocumentDB (with MongoDB compatibility)', SupportedCACertificateIdentifiers {rds-ca-rsa4096-g1, rds-ca-rsa2048-g1}, the Supports* booleans, and a ValidUpgradeTarget list whose entries carry EngineVersion, MajorEngineVersion/MinorEngineVersion, Engine, Description, AutoUpgrade, IsMajorVersionUpgrade and SupportsSnapshotUpgrade. The catalog is fixed service metadata, not a per-run value.
Emulator: status 200 with a DescribeDBEngineVersionsResponse whose DescribeDBEngineVersionsResult.DBEngineVersions holds NO DBEngineVersion members — replay reports every expected entry, DBEngineVersion[0] through DBEngineVersion[7], as 'missing'. The operation answers, but with an empty catalog.
Why: a client cannot discover which engine versions exist, which DBParameterGroupFamily goes with a version, or what a version may be upgraded to. Tooling that validates a requested EngineVersion against the catalog before CreateDBCluster refuses every version; a console/CLI version picker renders empty; an upgrade planner that reads ValidUpgradeTarget concludes no upgrade path exists.
Fix: the DescribeDBEngineVersions handler and the static engine-version catalog it reads in the docdb service crate's state — the catalog must be seeded with the docdb engine versions and their ValidUpgradeTarget/CA-certificate/Supports* metadata, and the handler must project them (honouring the Engine/EngineVersion/DBParameterGroupFamily/DefaultOnly filters and Marker/MaxRecords pagination).

=== Cause 2 of 2: DeleteDBCluster publishes Endpoint and ReaderEndpoint as the bare loopback address 127.0.0.1 instead of the cluster's two distinct endpoint names (fixture docdb-cluster-create-accepts-underscore-user-name, step task#8) ===
AWS: Smithy models DeleteDBCluster output DeleteDBClusterResult{DBCluster}, i.e. the same DBCluster record as create/describe, moved to 'deleting'. DBCluster$Endpoint is 'the connection endpoint for the primary instance of the cluster' and DBCluster$ReaderEndpoint is the load-balanced reader endpoint; the Endpoint structure's own doc states 'Client programs must specify a valid endpoint to access these Amazon DocumentDB resources'. The host's exact spelling is an environment value, which is why the recording asserts it as '<shaped-not-asserted>' rather than literally — but the SHAPE is a requirement: a reachable endpoint name for the cluster, and a writer endpoint distinct from the reader endpoint (AWS derives the reader from the cluster's 'cluster-ro-' label, never the same string as the writer).
Emulator: status 200, and replay reports '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1")' plus the identical verdict and identical value for ReaderEndpoint. So both members are a bare IPv4 literal — not a per-run value, the constant loopback address — and the writer and reader endpoints are indistinguishable.
Why: a client that reads the deleting cluster's record (or that diffs the create/describe/delete projections of one cluster) gets an address that carries no cluster identity: it cannot tell which cluster it belongs to, cannot route to a reader separately from the writer, and a MongoDB driver doing TLS hostname verification or SRV resolution against an IP literal fails outright. Code that caches the endpoint from whichever call it last made ends up with a different endpoint family than the one create/describe reported.
Fix: the DBCluster endpoint projection shared by the delete path in services/service-com-amazonaws-docdb-amazonrdsv19/src/state.rs (DbClusterRecord::endpoint()/reader_endpoint(), projected into the shape by cluster_to_shape and returned by the DeleteDBCluster handler) — it must publish a per-cluster endpoint name the emulator answers on, with the reader endpoint distinct from the writer, instead of falling back to a literal address.
Related: open issue 20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md describes the same projection fault on CreateDBCluster, DescribeDBClusters and DescribeDBInstances and carries replay keys only for those; the DeleteDBCluster step above is named by no open issue, so it is filed here.

Traces: docdb-catalog-describe-db-engine-versions#task#1 (cause 1); docdb-cluster-create-accepts-underscore-user-name#task#8 (cause 2).

## Evidence
Cause 1 — fixture docdb-catalog-describe-db-engine-versions, step task#1, DescribeDBEngineVersions, expected status 200 / actual 200.
Expected (AWS, recorded): DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[0..7] present; entry [0] for example = {Engine: 'docdb', EngineVersion: '3.6.0', MajorEngineVersion: '3.6', MinorEngineVersion: '0', DBParameterGroupFamily: 'docdb3.6', DBEngineVersionDescription: 'Amazon DocumentDB (with MongoDB compatibility)', SupportedCACertificateIdentifiers: {member: ['rds-ca-rsa4096-g1','rds-ca-rsa2048-g1']}, SupportsCertificateRotationWithoutRestart: 'true', SupportsBabelfish/SupportsRDSProxy/SupportsGlobalDatabases/SupportsParallelQuery/SupportsDataGroups/SupportsReadReplica/SupportsCluster/SupportsLimitlessDatabase: 'false', ValidUpgradeTarget: {UpgradeTarget: [{EngineVersion: '5.0.0', MajorEngineVersion: '5.0', MinorEngineVersion: '0', Engine: 'docdb', AutoUpgrade: 'false', IsMajorVersionUpgrade: 'true', Description: 'Amazon DocumentDB (with MongoDB compatibility)', SupportsSnapshotUpgrade: 'false', SupportsDataGroups: 'false'}, ... '5.0.1', '5.0.2', '8.0.0', '8.0.1', ...]}}.
Actual (emulator): the divergence key lists DBEngineVersion[0] .. DBEngineVersion[7] and the detail reports each as 'missing' — the DBEngineVersions list is served empty inside an otherwise well-formed 200 envelope.

Cause 2 — fixture docdb-cluster-create-accepts-underscore-user-name, step task#8, DeleteDBCluster, expected status 200 / actual 200.
Expected (AWS, recorded): DBCluster.Endpoint and DBCluster.ReaderEndpoint are the cluster's endpoint names (asserted as '<shaped-not-asserted>' — reachable, cluster-specific, and writer distinct from reader).
Actual (emulator): '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1")' and '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1")'. 127.0.0.1 is a constant in the emulator's output, not a per-run host, and the two members are byte-identical.

Model grounding (services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json): DescribeDBEngineVersions -> output DBEngineVersionMessage{Marker, DBEngineVersions: DBEngineVersionList}, errors [], paginated{inputToken Marker, outputToken Marker, items DBEngineVersions, pageSize MaxRecords}; DBEngineVersion members and docs as quoted above; DeleteDBCluster -> output DeleteDBClusterResult{DBCluster}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Cause 1 — replay fixture docdb-catalog-describe-db-engine-versions, step task#1: call DescribeDBEngineVersions with no filters (or with Engine='docdb'). The emulator answers 200 with DBEngineVersions empty. Expected: the full docdb engine-version catalog (the recording carries eight DBEngineVersion entries across the docdb3.6/4.0/5.0/8.0 families, each with DBParameterGroupFamily, the Supports* flags, SupportedCACertificateIdentifiers and ValidUpgradeTarget).
3. Cause 2 — replay fixture docdb-cluster-create-accepts-underscore-user-name, steps task#1..task#8: create the VPC/subnets and subnet group, CreateDBCluster, then DeleteDBCluster at task#8.
4. Read the DeleteDBCluster response: DBCluster.Endpoint and DBCluster.ReaderEndpoint are both the literal '127.0.0.1'. Expected: two distinct, cluster-specific endpoint names the emulator answers the cluster's document wire on (writer vs reader).
5. Equivalently, replay the whole simparity-wire-aws-v1 corpus and read the docdb divergence clusters for DescribeDBEngineVersions (DBEngineVersion[0..7] missing) and DeleteDBCluster (Endpoint/ReaderEndpoint value_mismatch).
