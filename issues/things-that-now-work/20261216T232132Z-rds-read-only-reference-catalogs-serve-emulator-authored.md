Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-engine-default-cluster-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-engine-default-cluster-parameters rds-catalog-describe-event-categories rds-catalog-describe-source-regions
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: rds|DescribeEventCategories|2xx->2xx|$.DescribeEventCategoriesResponse.DescribeEventCategoriesResult.EventCategoriesMapList.EventCategoriesMap[*]
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="sa-west-1"]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# rds: read-only reference catalogs serve emulator-authored rows instead of the published tables

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters

## Description
3 causes, all the same defect in a different catalog: the emulator's read-only RDS reference surfaces return a hand-authored subset instead of the published table, so every row AWS publishes beyond that subset is missing. This is adjacent to, but not covered by, the open issues 20261212T191206Z-rds-read-only-catalog-surfaces-serve-emulator-authored.md and 20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs.md, neither of which carries the replay keys below; the replay reports these three clusters as unowned.

Cause 1 of 3: DescribeEngineDefaultClusterParameters returns a three-row stub instead of the engine-default cluster parameter set.
AWS: Smithy: DescribeEngineDefaultClusterParameters -> DescribeEngineDefaultClusterParametersResult{EngineDefaults{DBParameterGroupFamily, Marker, Parameters}}, no modeled errors; the contents are recorded behavior only. The recording shows a parameter list ordered by ParameterName, beginning with engine parameters such as 'ansi_constraint_trigger_ordering', 'ansi_force_foreign_key_checks' and the other 'ansi_*' entries, each row carrying ParameterName, Description, Source 'engine-default', ApplyType, DataType, AllowedValues, IsModifiable and SupportedEngineModes. The requirement is the full published family parameter set in ParameterName order with those members populated.
Emulator: answers 200 with a short emulator-authored list whose first rows are 'rds.force_ssl', 'rds.logical_replication' and siblings — i.e. the published rows at indices 0..128 are absent and replaced by three RDS-specific knobs.
Why: a client that reads engine defaults to render or diff a parameter group sees almost no parameters, so defaulting, drift detection and 'reset to default' logic all operate on an empty baseline.
Fix: the DescribeEngineDefaultClusterParameters handler's backing parameter catalog for the cluster parameter-group families.
Traces: rds-catalog-describe-engine-default-cluster-parameters#task#1.

Cause 2 of 3: DescribeEventCategories omits three source types.
AWS: Smithy: DescribeEventCategories -> EventCategoriesMessage{EventCategoriesMapList}, no modeled errors; contents are recorded behavior only. The recording lists an EventCategoriesMap per source type, including SourceType 'db-cluster-group' with EventCategories notification/failure/backup, SourceType 'integration-s3tables' with creation/deletion/failure/notification, and SourceType 'db-cluster-group-snapshot' with backup/failure.
Emulator: answers 200 but the list stops short — EventCategoriesMap[11], [12] and [13] are absent (got None).
Why: a client that enumerates subscribable source types before calling CreateEventSubscription never offers or validates those three source types, and treats a legitimate SourceType as unsupported.
Fix: the DescribeEventCategories handler's static source-type/category table.
Traces: rds-catalog-describe-event-categories#task#1.

Cause 3 of 3: DescribeSourceRegions omits a published region.
AWS: Smithy: DescribeSourceRegions -> SourceRegionMessage{Marker, SourceRegions}, paginated, no modeled errors; contents are recorded behavior only. Each SourceRegion carries RegionName, Endpoint of the form https://rds.<RegionName>.amazonaws.com, Status 'available' and SupportsDBInstanceAutomatedBackupsReplication. The recording includes a row for RegionName 'sa-west-1'.
Emulator: answers 200 with that row absent (SourceRegion[RegionName="sa-west-1"] got None).
Why: a client choosing a cross-region replication or snapshot-copy source filters out a region AWS does report as available, so a valid source region is unselectable.
Fix: the DescribeSourceRegions handler's region table (it should derive one row per region the emulator's region catalog knows, not a hard-coded list).
Traces: rds-catalog-describe-source-regions#task#1.

## Evidence
rds-catalog-describe-engine-default-cluster-parameters#task#1 — DescribeEngineDefaultClusterParameters 200/200. Expected Parameter[0] {'ParameterName': 'ansi_constraint_trigger_ordering', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'true', ...}; got {'ParameterName': 'rds.force_ssl', ...}. Expected Parameter[1] 'ansi_force_foreign_key_checks'; got 'rds.logical_replication'. Divergence spans Parameter[0]..Parameter[128].

rds-catalog-describe-event-categories#task#1 — DescribeEventCategories 200/200. EventCategoriesMap[11] expected {'SourceType': 'db-cluster-group', 'EventCategories': {'EventCategory': ['notification', 'failure', 'backup']}}, got None; [12] expected {'SourceType': 'integration-s3tables', 'EventCategories': {'EventCategory': ['creation', 'deletion', 'failure', 'notification']}}, got None; [13] expected {'SourceType': 'db-cluster-group-snapshot', 'EventCategories': {'EventCategory': ['backup', 'failure']}}, got None.

rds-catalog-describe-source-regions#task#1 — DescribeSourceRegions 200/200. SourceRegion[RegionName="sa-west-1"] expected {'RegionName': 'sa-west-1', 'Endpoint': 'https://rds.sa-west-1.amazonaws.com', 'Status': 'available', 'SupportsDBInstanceAutomatedBackupsReplication': 'false'}, got None.

## Steps to Reproduce
1. Replay fixture rds-catalog-describe-engine-default-cluster-parameters, step task#1: call DescribeEngineDefaultClusterParameters for the aurora-postgresql cluster parameter-group family and compare the Parameter list against the recorded one — the emulator serves three rds.* rows where the published set has 129.
2. Replay fixture rds-catalog-describe-event-categories, step task#1: call DescribeEventCategories with no SourceType filter and look for db-cluster-group, integration-s3tables and db-cluster-group-snapshot.
3. Replay fixture rds-catalog-describe-source-regions, step task#1: call DescribeSourceRegions and look for RegionName sa-west-1.

## Resolution

Not every cause of this bundle is served. What this report was filed for and what remains:

* Cause 3 (DescribeSourceRegions) — FIXED. The report's roster is now the published Region
  table: the Regions the wire's own closed Region vocabulary carries TOGETHER WITH the
  published Regions it does not, so every Region of the partition the call was signed for is
  named. The truststore bundles and the published address-range document are drawn from the
  same roster. The fixture `rds-catalog-describe-source-regions` passes.
* Cause 2 (DescribeEventCategories) — already FIXED when this was picked up: the source-type
  table carries `db-cluster-group`, `integration-s3tables` and `db-cluster-group-snapshot`
  with their published categories, and the crate's own tests pin all three. The fixture
  `rds-catalog-describe-event-categories` passes.
* Cause 1 (DescribeEngineDefaultClusterParameters) — STILL OPEN. The divergence is the
  MEMBERSHIP of a published parameter table: the modelled contract (`EngineDefaults`'s family,
  marker and parameter list, each row carrying its name, description, source, apply type, data
  type, allowed values, modifiability and supported engine modes, in parameter-name order,
  paginated) is already served, and the catalog behind it is documented in its own module
  header as a SAMPLE of a list that runs to over a hundred rows per family and moves with every
  engine release. This report reveals two of the recording's 129 parameter names and no
  published record for any of them, so the rows beyond the sample cannot be served from
  published data in this change — and filling them in from the one recording is the
  emulator-authored catalog the report is about.
