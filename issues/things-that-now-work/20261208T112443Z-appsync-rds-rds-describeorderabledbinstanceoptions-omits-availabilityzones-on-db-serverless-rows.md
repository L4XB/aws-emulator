Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__rds.mysql-insert-then-select-duplicate-key-rejected appsync__rds.mysql-not-filter-negates-its-anded-conditions
Issue-Key: appsync__rds.mysql-insert-then-select-duplicate-key-rejected|_network#5|KeyError|offered.update(z["Name"] for z in opt["AvailabilityZones"])
Issue-Key: appsync__rds.mysql-not-filter-negates-its-anded-conditions|_network#5|KeyError|offered.update(z["Name"] for z in opt["AvailabilityZones"])
Issue-Commit: 0fce8a6590f8da85c5ac6c729c4a632edce754fa

# rds DescribeOrderableDBInstanceOptions omits AvailabilityZones on db.serverless rows, so no zone can be chosen for an Aurora Serverless v2 cluster

> _Note: this issue was identified against the code base at commit `0fce8a6590f8da85c5ac6c729c4a632edce754fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOrderableDBInstanceOptions

## Description
One root cause, reached through the appsync__rds behavioral checks. Cause 1 of 1: DescribeOrderableDBInstanceOptions answers HTTP 200 but drops the modelled AvailabilityZones member from every OrderableDBInstanceOption whose DBInstanceClass is the serverless capacity class, so a client discovering where an Aurora Serverless v2 instance may be placed is told about no Availability Zone at all.

AWS: Smithy com.amazonaws.rds#DescribeOrderableDBInstanceOptions takes the required Engine plus EngineVersion, DBInstanceClass, LicenseModel, AvailabilityZoneGroup, Vpc, Filters, MaxRecords and Marker, is @paginated (Marker/OrderableDBInstanceOptions/MaxRecords) and models NO errors — every matching combination is reported on a 200. Smithy com.amazonaws.rds#OrderableDBInstanceOption models AvailabilityZones (target AvailabilityZoneList, member xmlName AvailabilityZone, element com.amazonaws.rds#AvailabilityZone with member Name), documented as "A list of Availability Zones for a DB instance"; the element shape's own doc says "This data type is used as an element in the OrderableDBInstanceOption data type". That the serverless capacity class is reported WITH that zone list for Engine=aurora-mysql is recorded behavior: the recorded run of both checks below paginates DescribeOrderableDBInstanceOptions(Engine='aurora-mysql', DBInstanceClass='db.serverless') and reads opt['AvailabilityZones'] on every returned option, intersects the zone Names with ec2 DescribeAvailabilityZones (state=available, zone-type=availability-zone) and requires at least two zones to remain — i.e. AWS returns the member, populated with the Region's orderable zones, for that class. The zone NAMES in any one run are region-derived and are not the requirement; the presence of the member, with one AvailabilityZone entry per zone the class may be ordered in, is.
Emulator: answers 200 with option rows that carry Engine, EngineVersion, DBInstanceClass, LicenseModel, StorageType and the capability members, but NO AvailabilityZones member whenever the row's class is the serverless class — the row projection gates the member on the class name instead of emitting the Region's zones (see Traces for the file and line). Both checks therefore die in their network-setup helper with `KeyError: 'AvailabilityZones'` while walking the paginated options, before any AppSync/RDS resolver behavior is exercised: no VPC, subnet group, Aurora Serverless v2 cluster or GraphQL API is ever created, so the subjects of the two checks (the duplicate-primary-key refusal of an insert+select round trip, and NOT-negation of ANDed filter conditions) report nothing.
Why: this read is the only way a client learns where a DB instance class may be placed before it calls CreateDBSubnetGroup / CreateDBCluster / CreateDBInstance. An SDK deserialises the absent list as empty, so a client planning an Aurora Serverless v2 deployment concludes the class is orderable in zero Availability Zones: it cannot pick the two subnets a DB subnet group needs, a capacity planner that filters candidate zones by this list produces an empty candidate set, and client code that indexes the list (as both checks do) raises instead of proceeding — a hard stop rather than a degraded answer.
Fix: the DescribeOrderableDBInstanceOptions handler's row projection in the rds service crate — the function that builds each OrderableDBInstanceOption must populate AvailabilityZones with the Region's zone list for serverless-class options exactly as it does for every family-and-size class, rather than suppressing the member for that class.
Related: open issue 20261206T153902Z-rds-2-net-new-causes-orderable-option-rows.md reports a different gap in this same row projection (the absent capability members OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, …) and explicitly records AvailabilityZones as PRESENT on the rows it describes, so it does not cover the serverless-class zone-list omission filed here.
Traces: behavioral checks appsync__rds.mysql-insert-then-select-duplicate-key-rejected and appsync__rds.mysql-not-filter-negates-its-anded-conditions, both erroring at `offered.update(z["Name"] for z in opt["AvailabilityZones"])` in their `_network` helper. Emulator code: services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_orderable_db_instance_options.rs, `to_wire`, lines 1845-1846 (`availability_zones: (!class.name.eq_ignore_ascii_case(SERVERLESS_CLASS)).then(|| availability_zones(region))`), with the zone source at lines 1799-1804.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 781/823 checks passed; emulator serving (bootstrap_signal false).

Both appsync__rds checks errored identically:

[error] appsync__rds.mysql-insert-then-select-duplicate-key-rejected
  File "check_appsync__rds_mysql_insert_then_select_duplicate_key_rejected.py", line 217, in run
    group = _network(ctx, ec2, rds)
  File "check_appsync__rds_mysql_insert_then_select_duplicate_key_rejected.py", line 132, in _network
    offered.update(z["Name"] for z in opt["AvailabilityZones"])
  KeyError: 'AvailabilityZones'

[error] appsync__rds.mysql-not-filter-negates-its-anded-conditions
  File "check_appsync__rds_mysql_not_filter_negates_its_anded_conditions.py", line 230, in run
    group = _network(ctx, ec2, rds)
  File "check_appsync__rds_mysql_not_filter_negates_its_anded_conditions.py", line 145, in _network
    offered.update(z["Name"] for z in opt["AvailabilityZones"])
  KeyError: 'AvailabilityZones'

Expected (AWS, as the checks were recorded): every page of DescribeOrderableDBInstanceOptions(Engine='aurora-mysql', DBInstanceClass='db.serverless') carries OrderableDBInstanceOptions[*].AvailabilityZones = [{Name: <zone>}, …] for the Region's orderable zones, and at least two of those names also appear in ec2 DescribeAvailabilityZones, which is how the checks choose the two subnets of the DB subnet group.
Actual (emulator): the same call answers 200 with option rows that have no AvailabilityZones key at all for that class, so the botocore-deserialised dict raises KeyError on the first row.

Emulator source confirming the gate (read from this checkout):
  services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_orderable_db_instance_options.rs
  1845:        availability_zones: (!class.name.eq_ignore_ascii_case(SERVERLESS_CLASS))
  1846:            .then(|| availability_zones(region)),
The surrounding comment states the omission is deliberate for the serverless class; the behavioral recording shows AWS reporting the Region's zones for it.

Model grounding: smithy_query query=shape on OrderableDBInstanceOption, AvailabilityZone and AvailabilityZoneList against services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json — AvailabilityZones is a modelled member of the row shape and the operation models no errors.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Call rds DescribeOrderableDBInstanceOptions with Engine='aurora-mysql' and DBInstanceClass='db.serverless' (paginate on Marker).
3. Inspect each OrderableDBInstanceOptions entry: observe that the AvailabilityZones member is absent for every row, while rows for a family-and-size class (e.g. DBInstanceClass='db.r6g.large') do carry it.
4. Compare with AWS: the serverless-class rows must carry AvailabilityZones with one {Name: <zone>} entry per zone of the Region the request is signed for, so that intersecting those names with ec2 DescribeAvailabilityZones (state=available, zone-type=availability-zone) leaves at least two zones.
5. Re-replay behavioral checks appsync__rds.mysql-insert-then-select-duplicate-key-rejected and appsync__rds.mysql-not-filter-negates-its-anded-conditions: each must get past its `_network` helper (VPC + two subnets + DB subnet group) instead of raising KeyError: 'AvailabilityZones'.
