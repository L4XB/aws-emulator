Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-engine-default-cluster-parameters
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-engine-default-cluster-parameters
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: b10dc50ce1a13ec85a270a533743f6fec6dd1cd7

# rds DescribeEngineDefaultClusterParameters serves an emulator-authored default parameter set for the cluster family

> _Note: this issue was identified against the code base at commit `b10dc50ce1a13ec85a270a533743f6fec6dd1cd7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters

## Description
Cause 1 of 1: DescribeEngineDefaultClusterParameters answers 200 with a hand-authored parameter list instead of the requested DB cluster parameter group family's published engine-default set, so essentially every row of the returned catalog is a different parameter from the one AWS publishes at that position.

AWS: Smithy: DescribeEngineDefaultClusterParameters(DBParameterGroupFamily, required) -> DescribeEngineDefaultClusterParametersResult{EngineDefaults}; EngineDefaults{DBParameterGroupFamily, Marker, Parameters: ParametersList of Parameter}; @paginated(inputToken=Marker, outputToken=EngineDefaults.Marker, items=EngineDefaults.Parameters, pageSize=MaxRecords); no modeled errors. The row contents themselves are recorded behavior only: the recording returns the family's complete cluster-level engine-default parameter set, ordered by ParameterName, so for the recorded Aurora PostgreSQL family the list opens with the ANSI-compatibility booleans — ansi_constraint_trigger_ordering, ansi_force_foreign_key_checks and the remaining ansi_* parameters — before any autovacuum_* parameter. Each recorded row carries ParameterName, Description, Source 'engine-default', ApplyType, DataType, AllowedValues, IsModifiable and SupportedEngineModes (member 'provisioned'), and carries ParameterValue only where the engine publishes a default; the ansi_* boolean rows are published with DataType 'boolean', AllowedValues '0,1', ApplyType 'dynamic', IsModifiable 'true' and NO ParameterValue member.

Emulator: answers 200, but its Parameters list omits the whole ansi_* family and starts at autovacuum_analyze_scale_factor / autovacuum_analyze_threshold, which shifts every subsequent row. The replay reports value/identity mismatches across roughly 125 of the ~130 row indices (Parameter[0] through Parameter[128]), i.e. the served catalog shares almost no position with the published one. The rows it does serve also differ in shape: where AWS publishes a boolean default with no ParameterValue, the emulator serves a numeric parameter carrying a ParameterValue.

Why: a client that reads cluster engine defaults to render a DB cluster parameter group, to diff a customer group against the engine baseline, to decide whether a parameter is dynamic/static or modifiable, or to drive a 'reset to engine default' action, is handed a baseline that does not contain the parameters it is reconciling. Parameters AWS publishes (the ansi_* compatibility switches) look nonexistent and therefore unsettable, while parameters appear at indices AWS never puts them at, so drift detection reports phantom additions and deletions and any index- or order-sensitive consumer reads the wrong parameter entirely.

Fix: the DescribeEngineDefaultClusterParameters handler's backing per-family cluster default-parameter catalog (the cluster-level sibling of the instance-level catalog) — it must serve the published cluster parameter set for the requested DBParameterGroupFamily, ParameterName-ordered, with each row's Description/ApplyType/DataType/AllowedValues/IsModifiable/SupportedEngineModes as published and ParameterValue present only where the engine publishes a default.

This is adjacent to, but NOT covered by, the open issue 20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md (and the related 20261221T005845Z-rds-reference-catalogs-are-synthesized-or-stale-reserved.md): those carry replay keys for the INSTANCE-level DescribeEngineDefaultParameters, DescribeDBParameters, DescribeOrderableDBInstanceOptions, DescribeServerlessV2PlatformVersions, DescribeDBMajorEngineVersions and DescribeOptionGroupOptions catalogs. DescribeEngineDefaultClusterParameters is a separate operation with its own cluster-family catalog and the replay reports this cluster as unowned.

## Evidence
Replayed against trace set simparity-wire-aws-v1. Verdict: mismatch, expected status 200 vs actual status 200 (no status divergence — the body content diverges). Divergence key: service=rds|DescribeEngineDefaultClusterParameters|status=200->200|keys=$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[0..128]. Cluster size: 1 affected step (rds-catalog-describe-engine-default-cluster-parameters#task#1). Not stub-blocked; owned_by is empty.

$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[0]: expected {'ParameterName': 'ansi_constraint_trigger_ordering', 'Description': 'Change the firing order of constraint triggers to be compatible with the ANSI SQL standard.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}} (no ParameterValue member); got {'ParameterName': 'autovacuum_analyze_scale_factor', 'ParameterValue': '0.1', 'Description': 'Number of tuple inserts, updates, or deletes prior to analyze as a fraction of reltuples.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'float', 'AllowedValues': '0-100', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}.

Parameter[1]: expected {'ParameterName': 'ansi_force_foreign_key_checks', 'Description': 'Ensure referential actions such as cascaded delete or cascaded update will always occur regardless of the various trigger contexts that exist for the action.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}; got {'ParameterName': 'autovacuum_analyze_threshold', 'ParameterValue': '50', 'Description': 'Minimum number of tuple inserts, updates, or deletes prior to analyze.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'integer', 'AllowedValues': '0-2147483647', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}.

Parameter[2]: expected a further ansi_* boolean row (AllowedValues '0,1', ApplyType 'dynamic', DataType 'boolean'); got the next autovacuum_* row.

The same positional mismatch is reported for Parameter[3] .. Parameter[128] (all indices in that span except a handful that coincide), i.e. the whole served list is a different parameter set from the published one rather than a reordering of it.

Note on what is NOT asserted here: no host, port, generated identifier, timestamp or request id takes part in this divergence — the mismatch is purely the membership and per-row content of a published reference catalog.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `rds-catalog-describe-engine-default-cluster-parameters`, step `task#1`.
2. That step issues DescribeEngineDefaultClusterParameters with the recorded `DBParameterGroupFamily` (an Aurora PostgreSQL cluster family) and no Marker/MaxRecords narrowing.
3. Read `DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter` and compare it, index by index, against the recording.
4. Observe that index 0 is `autovacuum_analyze_scale_factor` where the recording has `ansi_constraint_trigger_ordering`, index 1 is `autovacuum_analyze_threshold` where the recording has `ansi_force_foreign_key_checks`, and that no `ansi_*` parameter appears anywhere in the served list.
5. Confirm the shape divergence on those rows as well: the recorded ansi_* rows are DataType 'boolean' / AllowedValues '0,1' and carry no ParameterValue, while the served rows at those positions are numeric and carry a ParameterValue.
6. The step returns HTTP 200 in both the recording and the emulator, so the divergence is visible only by diffing the Parameters list, not by status.
