Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.modify-db-parameter-group-binlog-row-image-casing-preserved rds.modify-cluster-parameter-invalid-value-rejected rds.modify-db-parameter-group-twenty-one-parameters-rejected rds.reset-db-parameter-group-twenty-one-named-parameters-restores-engine-values rds.copy-cluster-parameter-group-onto-existing-name-rejected rds.cluster-parameters-marker-pages-cover-group-once rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected rds.automated-snapshot-engine-version-upgrade-rejected rds.manual-snapshot-upgrade-reaches-target-engine-version rds.cluster-rename-onto-live-cluster-identifier-rejected
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.modify-db-parameter-group-binlog-row-image-casing-preserved|run#10|AssertionError|assert lower == "full", f"stored value after sending 'full' was {lower!r}, expected 'full'"
Issue-Key: rds.modify-cluster-parameter-invalid-value-rejected|run#20|AssertionError|assert after_accept is not None and after_accept["Source"] == "user", (
Issue-Key: rds.modify-db-parameter-group-twenty-one-parameters-rejected|run#12|AssertionError|assert (code, message) == (
Issue-Key: rds|ResetDBParameterGroup|InvalidParameterValue
Issue-Key: rds.copy-cluster-parameter-group-onto-existing-name-rejected|run#25|AssertionError|assert template == "Cluster Parameter group <name> already exists", (
Issue-Key: rds.cluster-parameters-marker-pages-cover-group-once|run#6|AssertionError|assert len(pages) >= 2, f"a fresh group answered {len(pages)} page(s) of {_PAGE}; expected more"
Issue-Key: rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected|run#8|AssertionError|assert len(tunable) >= 21, (
Issue-Key: rds.automated-snapshot-engine-version-upgrade-rejected|_pick_versions#3|AssertionError|raise AssertionError(
Issue-Key: rds.manual-snapshot-upgrade-reaches-target-engine-version|_pick_versions#3|AssertionError|raise AssertionError(
Issue-Key: rds.cluster-rename-onto-live-cluster-identifier-rejected|run#11|AssertionError|assert message == expected, f"the refusal message was {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 8f8710677a076293b75df2e173e9325b9c8a9715

# rds: 7 net-new causes in the parameter-group and engine-version surface — a user value equal to the default is dropped, the >20-parameter refusal is re-coded, ResetDBParameterGroup caps at 20, and three catalogs/messages diverge

> _Note: this issue was identified against the code base at commit `8f8710677a076293b75df2e173e9325b9c8a9715`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBParameterGroup

## Description
Seven net-new root causes on ONE service (rds), all in the parameter-group / engine-version control plane, found by replaying simparity-behavioral-aws-v1 against the emulator built from this checkout. None of the ten failing checks below was marked ALREADY FILED (stub-blocked) or OWNED by an open issue. A fixer must close all SEVEN causes before submitting.

Cause 1 of 7: a parameter value whose submitted string matches the stored or engine-default value makes the parameter lose its Source='user' row entirely.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models ModifyDBParameterGroup(DBParameterGroupName required, Parameters: ParametersList required) -> DBParameterGroupNameMessage, and ModifyDBClusterParameterGroup likewise; DescribeDBParameters / DescribeDBClusterParameters take a Source filter and return Parameter{ParameterName, ParameterValue, Source, ApplyType, ...}. The model states no normalisation and no equality short-circuit. Recorded behavior only: every parameter a modify request names is stored byte-for-byte and afterwards reported by the matching Describe with Source='user' and that exact ParameterValue — whether or not the value equals the previous value, differs from it only in case, or happens to equal the engine default. Applying with ApplyMethod='pending-reboot' records the user row immediately too.
Emulator: after a second ModifyDBParameterGroup that re-sends the same parameter with a value differing only in case ('full' after 'FULL' for mysql8.0 binlog_row_image, whose engine default is also 'full'), the parameter is ABSENT from every DescribeDBParameters(Source='user') page for a 30 s poll — the reader finds no row at all, so neither the new nor the old value is reported as user-set. The cluster path shows the same shape: after an accepted ModifyDBClusterParameterGroup(ApplyMethod='pending-reboot') of a boolean parameter to a value taken from its own AllowedValues, DescribeDBClusterParameters still reports that parameter with Source='engine-default' instead of 'user'. Hypothesis: the submitted value is compared (case-insensitively) against the stored or default value, judged a no-op, and the user row is dropped or never written instead of being overwritten.
This cause RECURS after the resolved issue 20261205T033929Z-rds-2-net-new-causes-a-case-only.md, whose Cause 1 is exactly the mysql8.0 binlog_row_image case and which is now listed as fixed; the cluster-parameter-group half is additionally the same fault the open issue 20261201T145506Z-cloudformation-rds-an-aws-rds-dbparametergroup-s-declared.md reports through CloudFormation (different service token, different entry path — it does not cover these two direct-API checks).
Why: a client that writes a parameter and reads it back is told it has no user-set value for the setting it just wrote. Configuration-drift tooling, read-after-write and any diff of user parameters against engine defaults sees the setting silently vanish, and a deliberate case change is lost.
Fix: the ModifyDBParameterGroup and ModifyDBClusterParameterGroup handlers and the user-parameter state they write, as projected by the DescribeDBParameters / DescribeDBClusterParameters handlers in the rds crate — key the user row by ParameterName alone, store the submitted ParameterValue verbatim, and keep Source='user' for every parameter the request names regardless of how the value compares with the previous or default value.
Traces: rds.modify-db-parameter-group-binlog-row-image-casing-preserved, rds.modify-cluster-parameter-invalid-value-rejected.

Cause 2 of 7: ModifyDBParameterGroup's over-20-parameter refusal uses an unmodelled error code and the emulator's own prose.
AWS: ModifyDBParameterGroup takes at most 20 parameters per request. The modelled errors are DBParameterGroupNotFoundFault (404) and InvalidDBParameterGroupStateFault (400); the quantity bound is enforced with the query-protocol common error InvalidParameterCombination at HTTP 400 and the fixed message 'Cannot modify more than 20 parameters in a single request' (the message has no variable parts — the count is not echoed).
Emulator: answers error code 'ValidationException' with the message 'Parameters carries 21 entries: a maximum of 20 parameters can be modified in a single request' — a code RDS never emits (RDS is an awsQuery service whose errors are codes such as InvalidParameterCombination / InvalidParameterValue) and emulator-authored wording whose variable part is the submitted entry count.
Why: a client branching on the error code never matches InvalidParameterCombination, so a request it should retry in two batches surfaces as an unrecognised failure; any client or test asserting the AWS message fails.
Fix: the ModifyDBParameterGroup handler's request validation in the rds crate — refuse >20 entries as InvalidParameterCombination (400) with AWS's fixed sentence, before any parameter is applied (the check also asserts the refused request leaves no user values behind).
Traces: rds.modify-db-parameter-group-twenty-one-parameters-rejected.

Cause 3 of 7: ResetDBParameterGroup refuses a 21-parameter reset that AWS performs.
AWS: Smithy models ResetDBParameterGroup(DBParameterGroupName required, ResetAllParameters, Parameters) -> DBParameterGroupNameMessage with only DBParameterGroupNotFoundFault (404) and InvalidDBParameterGroupStateFault (400). Recorded behavior only: a reset naming 21 parameters by name is SERVED (HTTP 200, the response echoing DBParameterGroupName) and each named parameter returns to its engine-default value; the 20-entry-per-request bound AWS documents for ModifyDBParameterGroup is not applied to a reset by name.
Emulator: refuses the call with 400 InvalidParameterValue 'Parameters carries 21 entries: a maximum of 20 parameters can be reset in a single request' — a cap AWS does not impose here, in emulator-authored wording whose variable part is the submitted entry count. The check dies on that ClientError before it can assert the engine-default restoration.
Why: a client resetting a group's user settings in one call is refused; the only workaround is batching that AWS does not require, and a client that trusts the refusal concludes the reset is impossible.
Fix: the ResetDBParameterGroup handler's request validation in the rds crate — drop the borrowed 20-entry cap and perform the reset for every named parameter.
Traces: rds.reset-db-parameter-group-twenty-one-named-parameters-restores-engine-values.

Cause 4 of 7: CopyDBClusterParameterGroup's name-collision message is the DB (instance) parameter-group sentence, so it never says 'Cluster'.
AWS: Smithy models CopyDBClusterParameterGroup with DBParameterGroupAlreadyExistsFault (awsQueryError code DBParameterGroupAlreadyExists, HTTP 400). Its message for a copy onto a taken cluster-parameter-group name is 'Cluster Parameter group <name> already exists' — fixed text 'Cluster Parameter group ' and ' already exists' around one variable part, the TargetDBClusterParameterGroupIdentifier from the request.
Emulator: answers the instance-group sentence 'Parameter group <name> already exists', dropping the leading 'Cluster '.
Why: the refusal does not identify which kind of parameter group is held, so a client (or an operator reading a log) cannot tell a cluster-group collision from a DB-group collision, and message assertions fail.
Fix: the CopyDBClusterParameterGroup handler's already-exists refusal in the rds crate — use the cluster-group sentence, naming the requested target identifier.
Traces: rds.copy-cluster-parameter-group-onto-existing-name-rejected.

Cause 5 of 7: the engine-default parameter catalogs behind DB cluster parameter groups carry far too few rows, so a fresh group fits in one page and has almost no tunable integer parameters.
AWS: Smithy models DescribeDBClusterParameters(DBClusterParameterGroupName required, Source, Filters, MaxRecords, Marker) -> DBClusterParameterGroupDetails{Parameters, Marker}, paginated on Marker with pageSize MaxRecords; each Parameter carries ApplyType, DataType, IsModifiable and AllowedValues. Recorded behavior only: a freshly created group in the default aurora-postgresql family holds the engine's full parameter set — hundreds of rows — so a walk at MaxRecords=20 returns MANY pages, each but the last carrying a Marker; and the aurora-mysql8.0 family exposes well over 21 parameters that are modifiable, ApplyType='dynamic', DataType='integer' and carry a numeric '<lo>-<hi>' AllowedValues range.
Emulator: a fresh aurora-postgresql cluster parameter group answers ONE page at MaxRecords=20 (i.e. it holds 20 or fewer parameters in total), and aurora-mysql8.0 offers only 8 dynamic integer parameters with a range. The catalog is a small emulator-authored table rather than the engine's parameter set. Two open issues report the same backing table being emulator-authored from the wire corpus — 20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md and 20261208T011211Z-rds-7-catalog-reads-serve-emulator-authored-parameter.md — and a third, 20261208T063140Z-rds-describeenginedefaultclusterparameters-serves-an-emulator-authored-aurora-cluster.md, for DescribeEngineDefaultClusterParameters; none of them covers these behavioral checks, which fail on the catalog's SIZE and on the per-family availability of tunable integer parameters rather than on an individual row's text.
Why: a client that pages a cluster parameter group believes it has seen every parameter after one page; a client that enumerates tunable parameters to build a configuration UI or to apply a bulk change finds almost nothing to tune, and any parameter the engine really has is simply unreachable.
Fix: the engine-default cluster-parameter catalog the rds crate serves to DescribeDBClusterParameters / DescribeEngineDefaultClusterParameters, per DBParameterGroupFamily — it must carry the engine's full parameter set with each row's ApplyType, DataType, IsModifiable and AllowedValues, and the handler must emit a Marker while rows remain.
Traces: rds.cluster-parameters-marker-pages-cover-group-once, rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected.

Cause 6 of 7: the mariadb engine-version catalog publishes no same-major upgrade target, so no minor-version upgrade can be selected at all.
AWS: DescribeDBEngineVersions returns DBEngineVersion records whose ValidUpgradeTarget lists the versions a given version can be upgraded to, each with EngineVersion and IsMajorVersionUpgrade; DescribeOrderableDBInstanceOptions says which of those are orderable on an instance class. Recorded behavior only: for the mariadb 11.4 family on db.t4g.micro there is always at least one orderable version whose ValidUpgradeTarget contains a target in the SAME major version (IsMajorVersionUpgrade=false) — that is how a minor-version upgrade is chosen.
Emulator: no mariadb11.4 version that is orderable on db.t4g.micro carries any same-major upgrade target, so both checks abort while merely CHOOSING a source/target pair, before they can exercise ModifyDBSnapshot / snapshot engine-version upgrade at all. The resolved issue 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for... concerned the same synthetic catalog; the ValidUpgradeTarget gap for mariadb is not covered by any open issue.
Why: every minor-version upgrade workflow — snapshot upgrade, instance engine-version modify, and the console/CLI listing of available targets — has nothing to offer a client, so an upgrade a client can perform on AWS is impossible against the emulator.
Fix: the engine-version catalog behind DescribeDBEngineVersions in the rds crate — populate ValidUpgradeTarget (with IsMajorVersionUpgrade) for the mariadb families, consistently with what DescribeOrderableDBInstanceOptions reports as orderable.
Traces: rds.automated-snapshot-engine-version-upgrade-rejected, rds.manual-snapshot-upgrade-reaches-target-engine-version.

Cause 7 of 7: ModifyDBCluster's rename-collision message is a bare sentence that names neither the identifier nor the remedy.
AWS: Smithy models ModifyDBCluster(DBClusterIdentifier required, NewDBClusterIdentifier, ...) with DBClusterAlreadyExistsFault (awsQueryError code DBClusterAlreadyExistsFault, HTTP 400). Renaming a cluster onto an identifier a live cluster already holds is refused with that code and the message 'DB Cluster with identifier <id> already exists, please pick another identifier.' — fixed text 'DB Cluster with identifier ' / ' already exists, please pick another identifier.' around one variable part, the NewDBClusterIdentifier from the request.
Emulator: answers the right code (DBClusterAlreadyExistsFault) but the message 'DB Cluster already exists' — the identifier and the remedy clause are gone.
Why: the refusal does not say WHICH identifier is taken, so a client renaming several clusters cannot attribute the failure, and the message assertion fails. (The check's later assertions — both identifiers still resolving to their own DbClusterResourceId, and the freed identifier answering DBClusterNotFoundFault 'DBCluster <id> not found.' after a successful rename — are never reached, so they are not graded here.)
Fix: the ModifyDBCluster handler's rename collision refusal in the rds crate — word the DBClusterAlreadyExistsFault message as AWS does, inserting the requested new identifier.
Traces: rds.cluster-rename-onto-live-cluster-identifier-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 665/796 passed; rds 414/476.

Cause 1 — [mismatch] rds.modify-db-parameter-group-binlog-row-image-casing-preserved
  check_rds_modify_db_parameter_group_binlog_row_image_casing_preserved.py, run(), line 57:
    AssertionError: stored value after sending 'full' was None, expected 'full'
  The reader pages DescribeDBParameters(DBParameterGroupName=<group>, Source='user') for 30 s and returns the row whose ParameterName == 'binlog_row_image'; None means NO such row on any page. The preceding assertion on 'FULL' passed.
Cause 1 — [mismatch] rds.modify-cluster-parameter-invalid-value-rejected
  check_rds_modify_cluster_parameter_invalid_value_rejected.py, run(), line 93:
    AssertionError: pending-reboot apply of a valid value should have been recorded, observed Source='engine-default'
  The invalid-value refusal before it (InvalidParameterValue 'Invalid boolean value: <value>') was correct; the accepted modify of the same parameter to a value from its own AllowedValues leaves Source='engine-default'.

Cause 2 — [mismatch] rds.modify-db-parameter-group-twenty-one-parameters-rejected
  check_rds_modify_db_parameter_group_twenty_one_parameters_rejected.py, run(), line 109:
    AssertionError: 21 parameters were refused with 'ValidationException': 'Parameters carries 21 entries: a maximum of 20 parameters can be modified in a single request'
  Expected ('InvalidParameterCombination', 'Cannot modify more than 20 parameters in a single request').

Cause 3 — [error] rds.reset-db-parameter-group-twenty-one-named-parameters-restores-engine-values
  botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the ResetDBParameterGroup operation: Parameters carries 21 entries: a maximum of 20 parameters can be reset in a single request
  Expected: HTTP 200 echoing DBParameterGroupName, with all 21 named parameters back at their engine defaults.

Cause 4 — [mismatch] rds.copy-cluster-parameter-group-onto-existing-name-rejected
  check_rds_copy_cluster_parameter_group_onto_existing_name_rejected.py, run(), line 128:
    AssertionError: copy onto a taken name: message template 'Parameter group <name> already exists' does not name the held group
  Expected template 'Cluster Parameter group <name> already exists' (the check normalises the identifier to <name>).

Cause 5 — [mismatch] rds.cluster-parameters-marker-pages-cover-group-once
  check_rds_cluster_parameters_marker_pages_cover_group_once.py, run(), line 67:
    AssertionError: a fresh group answered 1 page(s) of 20; expected more
  (family read from DescribeDBEngineVersions(Engine='aurora-postgresql', DefaultOnly=True).DBParameterGroupFamily)
Cause 5 — [mismatch] rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected
  check_rds_modify_db_cluster_parameter_group_twenty_one_parameters_rejected.py, run(), line 92:
    AssertionError: aurora-mysql8.0 offers only 8 dynamic integer parameters with a range
  Selector: IsModifiable and ApplyType=='dynamic' and DataType=='integer' and AllowedValues matching '^<lo>-<hi>$' with hi>lo; AWS offers >=21.

Cause 6 — [mismatch] rds.automated-snapshot-engine-version-upgrade-rejected and [mismatch] rds.manual-snapshot-upgrade-reaches-target-engine-version
  both in _pick_versions(): AssertionError: no mariadb11.4 version orderable on db.t4g.micro has a same-major upgrade target

Cause 7 — [mismatch] rds.cluster-rename-onto-live-cluster-identifier-rejected
  check_rds_cluster_rename_onto_live_cluster_identifier_rejected.py, run(), line 143:
    AssertionError: the refusal message was 'DB Cluster already exists', expected 'DB Cluster with identifier <new-identifier> already exists, please pick another identifier.'
  The error code DBClusterAlreadyExistsFault was correct.

## Steps to Reproduce
Re-replay the ten behavioral checks listed in trace_ids. Per cause:

Cause 1: CreateDBParameterGroup(family=mysql8.0); ModifyDBParameterGroup(binlog_row_image='FULL', ApplyMethod=immediate) and confirm DescribeDBParameters(Source='user') reports Source='user'/'FULL'; ModifyDBParameterGroup the same parameter with 'full'; page DescribeDBParameters(Source='user') again — the row is gone where AWS reports ParameterValue='full'. Cluster half: CreateDBClusterParameterGroup in the default aurora-postgresql family; ModifyDBClusterParameterGroup(<boolean parameter>, a value from its AllowedValues, ApplyMethod='pending-reboot'); DescribeDBClusterParameters still reports Source='engine-default'.

Cause 2: create a mysql8.0 DB parameter group, pick 21 modifiable dynamic integer parameters with a numeric AllowedValues range, and call ModifyDBParameterGroup with all 21 — observe ValidationException instead of InvalidParameterCombination 'Cannot modify more than 20 parameters in a single request'.

Cause 3: same group, call ResetDBParameterGroup with 21 parameters named — observe the 400 InvalidParameterValue cap where AWS answers 200 and restores the engine defaults.

Cause 4: CreateDBClusterParameterGroup(A, family=aurora-mysql8.0) and (B); CopyDBClusterParameterGroup(Source=A, Target=B) — compare the DBParameterGroupAlreadyExists message against 'Cluster Parameter group B already exists'.

Cause 5: CreateDBClusterParameterGroup in the default aurora-postgresql family and walk DescribeDBClusterParameters at MaxRecords=20 following Marker — only one page is returned. In aurora-mysql8.0, count the parameters that are IsModifiable, ApplyType='dynamic', DataType='integer' with a '<lo>-<hi>' AllowedValues — only 8.

Cause 6: DescribeDBEngineVersions(Engine='mariadb') cross-referenced with DescribeOrderableDBInstanceOptions(DBInstanceClass='db.t4g.micro') — no orderable 11.4 version carries a ValidUpgradeTarget entry with IsMajorVersionUpgrade=false.

Cause 7: create two available Aurora clusters A and B, then ModifyDBCluster(DBClusterIdentifier=A, NewDBClusterIdentifier=B, ApplyImmediately=True) and compare the DBClusterAlreadyExistsFault message against 'DB Cluster with identifier B already exists, please pick another identifier.'
