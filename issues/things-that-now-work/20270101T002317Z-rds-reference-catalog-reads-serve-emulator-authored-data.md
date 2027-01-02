Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge rds-catalog-describe-db-major-engine-versions rds-catalog-describe-engine-default-parameters rds-catalog-describe-reserved-db-instances-offerings rds-catalog-describe-serverless-v2-platform-versions rds-option-group-mutation-envelopes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*]
Issue-Key: rds|DescribeDBMajorEngineVersions|2xx->2xx|$.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Key: rds|DescribeServerlessV2PlatformVersions|2xx->2xx|$.DescribeServerlessV2PlatformVersionsResponse.DescribeServerlessV2PlatformVersionsResult.ServerlessV2PlatformVersions.member[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].Description
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].MinimumRequiredMinorEngineVersion
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].AllowedValues
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].ApplyType
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].DefaultValue
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].IsModifiable
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingDescription
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingName
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].RebootType
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c481986595ca7c4e049964f1080f15287a077437

# rds reference-catalog reads serve emulator-authored data that diverges from AWS (9 causes)

> _Note: this issue was identified against the code base at commit `c481986595ca7c4e049964f1080f15287a077437`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOrderableDBInstanceOptions

## Description
NINE net-new causes, all in the rds service, all on read-only RDS reference-catalog operations. Each of these operations answers 200 from an emulator-authored table rather than from AWS's published catalog: rows are missing or substituted, modelled members are dropped from every row, and descriptive text is re-worded. A fixer MUST close all nine before submitting.

Related but NOT covering these: 20261228T154904Z-rds-describeenginedefaultclusterparameters-serves-an-emulator-authored-cluster-parameter.md covers DescribeEngineDefaultClusterParameters (the CLUSTER variant) only; 20261230T002424Z-rds-describedbparameters-omits-per-parameter-metadata-members-4.md covers DescribeDBParameters on a user group; 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md covers DescribeDBEngineVersions. None of them owns any replay key below.

=== Cause 1 of 9: DescribeOrderableDBInstanceOptions drops the capability members from every orderable option row (fixture rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge, step task#17; 104 steps in this cluster) ===
AWS: Smithy: DescribeOrderableDBInstanceOptions -> OrderableDBInstanceOptionsMessage.OrderableDBInstanceOptions -> OrderableDBInstanceOption, whose members include OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes, SupportsDedicatedLogVolume and SupportsAdditionalStorageVolumes. AWS populates every one of them on each option row: the recording shows each row carrying OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportsDedicatedLogVolume, an empty SupportedActivityStreamModes and SupportedNetworkTypes = {IPV4, DUAL}. Recorded behavior only (not named in the on-disk model) for the additional row members AWS also emits: SupportsOptimizedReads, SupportsOptimizedWrites and RequiresCustomProcessorFeatures.
Emulator: each OrderableDBInstanceOption carries only Engine, EngineVersion, DBInstanceClass, LicenseModel, AvailabilityZones, MultiAZCapable, ReadReplicaCapable, Vpc, SupportsStorageEncryption, StorageType, SupportsIops, SupportsStorageThroughput, SupportsEnhancedMonitoring, SupportsIAMDatabaseAuthentication, SupportsPerformanceInsights, MinStorageSize, MaxStorageSize and AvailableProcessorFeatures. Every capability flag listed above is absent from the serialized row; status is 200 both ways, so the omission is silent.
Why: a client that picks a DB instance class by capability — Outposts placement, Multi-AZ DB cluster eligibility, dual-stack networking, dedicated log volume, Kerberos, storage autoscaling — reads those members as unset on every candidate and concludes no class supports the feature, so it either refuses to provision or provisions with the feature silently off.
Fix: the DescribeOrderableDBInstanceOptions handler's option-row serializer and the orderable-option catalog table it reads in the rds service crate.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (representative of 104 affected steps).

=== Cause 2 of 9: the same omission on the gp2/Outpost-capable rows of the second option page (fixture rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge, step task#82; 18 steps) ===
AWS: as Cause 1. The recording for these rows shows OutpostCapable = true together with the full capability member set.
Emulator: same truncated member set; in particular OutpostCapable is never serialized, so an Outposts-capable class is indistinguishable from one that is not.
Why: Outposts placement selection cannot be made at all — every class looks non-Outpost-capable.
Fix: same component as Cause 1; this cluster is a distinct catalog page and must be re-replayed separately.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#82 (18 affected steps).

=== Cause 3 of 9: the same omission on the io1 rows, which additionally lose the provisioned-IOPS bounds (fixture rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge, step task#91; 27 steps) ===
AWS: Smithy: OrderableDBInstanceOption models MinIopsPerDbInstance, MaxIopsPerDbInstance, MinIopsPerGib and MaxIopsPerGib. For an io1 storage-type row AWS emits all four alongside the capability members.
Emulator: the io1 rows carry StorageType and SupportsIops but omit the four IOPS-bound members and the capability members of Cause 1.
Why: a client sizing provisioned IOPS has no bounds to validate against, so it sends an Iops value the real service would refuse and gets no local feedback.
Fix: same component as Cause 1, plus the io1/gp3 branch of the orderable-option catalog table.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#91 (27 affected steps).

=== Cause 4 of 9: DescribeDBMajorEngineVersions serves a different set of engine/major-version rows, in a different order, with the wrong lifecycle content (fixture rds-catalog-describe-db-major-engine-versions, step task#1) ===
AWS: Smithy: DescribeDBMajorEngineVersions -> DBMajorEngineVersionsList -> DBMajorEngineVersion {Engine, MajorEngineVersion, SupportedEngineLifecycles}. The recording shows the aurora-mysql 8.4 row with an EMPTY SupportedEngineLifecycles, and the aurora-postgresql 11 and 12 rows each carrying two SupportedEngineLifecycle entries (open-source-rds-standard-support and open-source-rds-extended-support with their start/end dates).
Emulator: the aurora-mysql 8.4 row is emitted WITH a two-entry SupportedEngineLifecycles, and the positions AWS fills with aurora-postgresql 11 and 12 are occupied by custom-sqlserver-se 16.00 rows; roughly forty row positions across the page do not match the recorded catalog at all.
Why: a client enumerating major engine versions to drive upgrade or extended-support planning reads lifecycle windows for an engine that has none and never sees the aurora-postgresql majors it is planning for. The rule, not the literal dates, is the requirement: an engine/major pair without published lifecycles must serialize SupportedEngineLifecycles empty, and every engine/major pair AWS publishes must appear.
Fix: the DescribeDBMajorEngineVersions handler's catalog table and its engine/major ordering in the rds service crate.
Traces: rds-catalog-describe-db-major-engine-versions#task#1.

=== Cause 5 of 9: DescribeEngineDefaultParameters serves a small substitute parameter set for the requested DBParameterGroupFamily (fixture rds-catalog-describe-engine-default-parameters, step task#1) ===
AWS: Smithy: DescribeEngineDefaultParameters (required DBParameterGroupFamily) -> EngineDefaults.Parameters, paginated on EngineDefaults.Marker. For a postgres family AWS returns the engine's full default-parameter list in parameter-name order, beginning allow_alter_system, application_name, archive_library, ... and running to several hundred entries, each with Source 'engine-default' (or 'system' where the setting is RDS-managed) and its own ApplyType/DataType/AllowedValues/IsModifiable/Description.
Emulator: the list starts at autovacuum, then cursor_tuple_fraction, deadlock_timeout, ... — an abbreviated, hand-authored subset; over three hundred expected parameter positions are absent or occupied by a different parameter, so the ordered list does not align at any index.
Why: a client that reads engine defaults to diff them against a customer parameter group, or to discover a parameter's AllowedValues before writing it, sees most parameters as nonexistent and mis-attributes defaults for the ones it does see. Note this is the INSTANCE-family operation; the open issue 20261228T154904Z covers only DescribeEngineDefaultClusterParameters.
Fix: the DescribeEngineDefaultParameters handler and the per-family engine-default parameter catalog it reads in the rds service crate.
Traces: rds-catalog-describe-engine-default-parameters#task#1.

=== Cause 6 of 9: DescribeReservedDBInstancesOfferings mints fresh random ReservedDBInstancesOfferingId values instead of serving the catalog's offering identifiers (fixture rds-catalog-describe-reserved-db-instances-offerings, step task#1) ===
AWS: Smithy: DescribeReservedDBInstancesOfferings -> ReservedDBInstancesOfferingMessage.ReservedDBInstancesOfferings -> ReservedDBInstancesOffering.ReservedDBInstancesOfferingId, documented as 'The offering identifier'. Recorded behavior: the identifier is a property of the offering row itself and is stable for a given {DBInstanceClass, Duration, OfferingType, ProductDescription, MultiAZ} offering; it is the value a caller feeds back to PurchaseReservedDBInstancesOffering and to the ReservedDBInstancesOfferingId input filter of this same operation, and the modelled ReservedDBInstancesOfferingNotFoundFault (HTTP 404, awsQueryError code ReservedDBInstancesOfferingNotFound) is what an unknown identifier earns.
Emulator: every offering row's price, duration and recurring charge match the catalog, but the ReservedDBInstancesOfferingId is a freshly generated UUID unrelated to the offering, so an identifier is not a stable property of the offering it names.
Why: an identifier recorded from one read is not a usable handle: filtering by ReservedDBInstancesOfferingId, or purchasing a previously discovered offering, resolves to nothing and earns ReservedDBInstancesOfferingNotFound for an offering the catalog plainly lists. The requirement is the stability rule, not any one recording's UUID.
Fix: the DescribeReservedDBInstancesOfferings handler's offering-identifier derivation / the reserved-offering catalog table in the rds service crate.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1 (4 affected steps).

=== Cause 7 of 9: the reserved-offering catalog has no three-year offerings, so multi-duration rows are substituted by one-year rows (fixture rds-catalog-describe-reserved-db-instances-offerings, step task#3) ===
AWS: as Cause 6. For the mariadb db.r5.large offerings the recording contains an All Upfront row with Duration 94608000 (three years) and its own FixedPrice, distinct from the one-year Duration 31536000 row.
Emulator: the row in that position is an All Upfront row with Duration 31536000 and the one-year FixedPrice — the three-year term is missing from the catalog entirely, and the row count/ordering therefore diverges from index 1 onward.
Why: a client comparing one-year against three-year reserved pricing, or purchasing a three-year term, finds no such offering and either fails or silently buys a one-year term. The requirement is that every {duration, offering type} combination AWS publishes for an engine/class appears as its own row with its own Duration and FixedPrice; the specific prices in the recording are catalog data, not part of the rule.
Fix: the reserved-offering catalog table behind DescribeReservedDBInstancesOfferings in the rds service crate.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3 (3 affected steps).

=== Cause 8 of 9: DescribeServerlessV2PlatformVersions re-words the platform-version descriptions (fixture rds-catalog-describe-serverless-v2-platform-versions, step task#1) ===
AWS: Smithy: DescribeServerlessV2PlatformVersions -> ServerlessV2PlatformVersionsMessage.ServerlessV2PlatformVersions -> ServerlessV2PlatformVersionInfo {ServerlessV2PlatformVersion, ServerlessV2PlatformVersionDescription, Engine, ServerlessV2FeaturesSupport, Status, IsDefault}. The description is a fixed per-{Engine, version} string from AWS's catalog: for docdb version 4 it reads 'Version 4 offering scaling up to 256 DCUs, and performance improvement up to 35% compared to version 3', and for docdb version 3 it reads 'Version 3 offering scaling up to 256 DCUs'.
Emulator: docdb version 4 is described as '... performance improvement up to 30% compared to version 3' (wrong percentage) and docdb version 3 as 'Version 3 offering scaling up to 256 DCUs, and performance improvement up to 30% compared to version 2' (a comparison clause AWS does not emit for that version). The same re-wording affects the neptune rows in the page; capacity bounds, Status and IsDefault are correct.
Why: the description is the only human-readable statement of what a platform version offers; a console or CLI surface relays text that misstates the performance characteristics and attributes a comparison to a version that has none.
Fix: the serverless-v2 platform-version catalog strings behind the DescribeServerlessV2PlatformVersions handler in the rds service crate.
Traces: rds-catalog-describe-serverless-v2-platform-versions#task#1.

=== Cause 9 of 9: DescribeOptionGroupOptions serves the wrong option-setting rows for the MariaDB audit plugin option (fixture rds-option-group-mutation-envelopes, step task#4) ===
AWS: Smithy: DescribeOptionGroupOptions -> OptionGroupOptionsMessage.OptionGroupOptions -> OptionGroupOption.OptionGroupOptionSettings -> OptionGroupOptionSetting {SettingName, SettingDescription, DefaultValue, ApplyType, AllowedValues, IsModifiable, IsRequired, MinimumEngineVersionPerAllowedValue}. The recording shows the audit-plugin option's settings in AWS's order, including SERVER_AUDIT_EXCL_USERS (ApplyType DYNAMIC, IsModifiable true, description 'Exclude specified users') and SERVER_AUDIT_FILE_ROTATE_SIZE (AllowedValues '1-1000000000', description 'Size limit of a log file before rotating'), together with the option's own RebootType and MinimumRequiredMinorEngineVersion.
Emulator: the setting at that position is SERVER_AUDIT (ApplyType STATIC, IsModifiable false, an invented description about the plugin not being uninstallable at runtime) and the next is SERVER_AUDIT_QUERY_LOG_LIMIT with AllowedValues '0-2147483647'; SERVER_AUDIT_EXCL_USERS and SERVER_AUDIT_FILE_ROTATE_SIZE are absent, and the option's RebootType and MinimumRequiredMinorEngineVersion also diverge. A second OptionGroupOption in the same page diverges the same way across fourteen of its settings.
Why: a client that reads option-group options to discover which settings it may set, and with what values, is told a modifiable DYNAMIC setting is a non-modifiable STATIC one, is offered setting names the engine does not have, and is given the wrong numeric range — so a subsequent ModifyOptionGroup is built from settings that cannot exist. The requirement is the modelled per-setting contract (name, description, ApplyType, AllowedValues, IsModifiable) for each setting AWS publishes for the option, not one recording's row order.
Fix: the option-group-option catalog table behind the DescribeOptionGroupOptions handler in the rds service crate.
Traces: rds-option-group-mutation-envelopes#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (158 fixtures, 1609 steps, 1390 passed, 219 mismatched, score 86.4%, emulator_up=true, bootstrap_signal=false). All nine clusters below are verdict=mismatch with stub_path empty and owned_by empty.

1. rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 — DescribeOrderableDBInstanceOptions, expected 200, got 200. $...OrderableDBInstanceOption[0] expected a row carrying OutpostCapable/SupportsGlobalDatabases/SupportsClusters/SupportsHttpEndpoint/SupportedActivityStreamModes/SupportsOptimizedReads/SupportsOptimizedWrites/SupportsKerberosAuthentication/SupportsStorageAutoscaling/SupportedNetworkTypes{IPV4,DUAL}/RequiresCustomProcessorFeatures/SupportsDedicatedLogVolume/SupportsAdditionalStorageVolumes; got the same row with every one of those members absent. affected_count 104.
2. ...#task#82 — same operation, same omission on the OutpostCapable=true rows. affected_count 18.
3. ...#task#91 — same operation, io1 rows; expected row also carries MinIopsPerDbInstance 1000 / MaxIopsPerDbInstance 80000 / MinIopsPerGib 0.5 / MaxIopsPerGib 50.0, got a row without them. affected_count 27.
4. rds-catalog-describe-db-major-engine-versions#task#1 — DescribeDBMajorEngineVersions, 200 vs 200. DBMajorEngineVersion[2] expected {aurora-mysql, 8.4, SupportedEngineLifecycles: ''} got the same pair WITH two SupportedEngineLifecycle entries; DBMajorEngineVersion[13]/[14] expected aurora-postgresql 11 and 12 with their two lifecycle entries, got custom-sqlserver-se 16.00; ~40 further row positions diverge.
5. rds-catalog-describe-engine-default-parameters#task#1 — DescribeEngineDefaultParameters, 200 vs 200. Parameter[0] expected allow_alter_system, got autovacuum; Parameter[1] expected application_name, got cursor_tuple_fraction; Parameter[2] expected archive_library (Source 'system'), got deadlock_timeout; over 300 Parameter[n] positions diverge.
6. rds-catalog-describe-reserved-db-instances-offerings#task#1 — DescribeReservedDBInstancesOfferings, 200 vs 200. Offering[0] and [1] match on DBInstanceClass/Duration/FixedPrice/UsagePrice/CurrencyCode/ProductDescription/OfferingType/MultiAZ/RecurringCharges but carry a freshly generated ReservedDBInstancesOfferingId instead of the catalog's. affected_count 4.
7. rds-catalog-describe-reserved-db-instances-offerings#task#3 — same operation; Offering[1] expected {mariadb, db.r5.large, All Upfront, Duration 94608000, FixedPrice 2287.0}, got {Duration 31536000, FixedPrice 1132.0} — no three-year offering exists in the emulator's catalog. affected_count 3.
8. rds-catalog-describe-serverless-v2-platform-versions#task#1 — DescribeServerlessV2PlatformVersions, 200 vs 200. member[8] (docdb v4) expected description '...performance improvement up to 35% compared to version 3', got '...up to 30% compared to version 3'; member[9] (docdb v3) expected 'Version 3 offering scaling up to 256 DCUs', got 'Version 3 offering scaling up to 256 DCUs, and performance improvement up to 30% compared to version 2'; members[10]-[15] (neptune) diverge likewise.
9. rds-option-group-mutation-envelopes#task#4 — DescribeOptionGroupOptions, 200 vs 200. OptionGroupOption[0].OptionGroupOptionSettings[2].SettingName expected SERVER_AUDIT_EXCL_USERS got SERVER_AUDIT; .ApplyType expected DYNAMIC got STATIC; .IsModifiable expected true got false; .SettingDescription expected 'Exclude specified users' got 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'; setting[3].SettingName expected SERVER_AUDIT_FILE_ROTATE_SIZE got SERVER_AUDIT_QUERY_LOG_LIMIT with AllowedValues '0-2147483647' instead of '1-1000000000'; OptionGroupOption[0].RebootType and .MinimumRequiredMinorEngineVersion and fourteen settings of OptionGroupOption[1] also diverge.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Inspect these clusters, each verdict=mismatch with empty stub_path/owned_by:
   - rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge, steps task#17, task#82, task#91
   - rds-catalog-describe-db-major-engine-versions, step task#1
   - rds-catalog-describe-engine-default-parameters, step task#1
   - rds-catalog-describe-reserved-db-instances-offerings, steps task#1 and task#3
   - rds-catalog-describe-serverless-v2-platform-versions, step task#1
   - rds-option-group-mutation-envelopes, step task#4
4. Equivalently, by hand against the emulator's RDS (Query protocol) endpoint:
   - DescribeOrderableDBInstanceOptions Engine=mysql EngineVersion=8.4.9 — each OrderableDBInstanceOption comes back without OutpostCapable, SupportsClusters, SupportsHttpEndpoint, SupportedNetworkTypes, SupportsDedicatedLogVolume, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedActivityStreamModes, and io1 rows come back without the four Min/Max Iops members.
   - DescribeDBMajorEngineVersions — aurora-mysql 8.4 carries lifecycles it should not, and the aurora-postgresql 11/12 rows are missing.
   - DescribeEngineDefaultParameters DBParameterGroupFamily=<a postgres family> — the list begins at autovacuum, not allow_alter_system, and is a few dozen entries rather than the engine's full default set.
   - DescribeReservedDBInstancesOfferings ProductDescription=mariadb DBInstanceClass=db.r5.large — the offering ids are fresh UUIDs and no Duration=94608000 row exists; feeding a returned id back as the ReservedDBInstancesOfferingId filter does not select the row it came from after a restart.
   - DescribeServerlessV2PlatformVersions — the docdb v3/v4 descriptions carry re-worded performance clauses.
   - DescribeOptionGroupOptions EngineName=mariadb — the audit-plugin option's settings omit SERVER_AUDIT_EXCL_USERS and SERVER_AUDIT_FILE_ROTATE_SIZE and mark a DYNAMIC modifiable setting as STATIC/non-modifiable.
