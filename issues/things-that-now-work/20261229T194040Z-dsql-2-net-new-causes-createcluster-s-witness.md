Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dsql.create-cluster-witness-region-equal-to-cluster-region-rejected dsql.update-cluster-duplicate-metric-groups-rejected
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql.create-cluster-witness-region-equal-to-cluster-region-rejected|run#17|AssertionError|assert got == (400, "ValidationException", expected), (
Issue-Key: dsql.update-cluster-duplicate-metric-groups-rejected|run#10|AssertionError|assert got == ("ValidationException", _DUPLICATE_MESSAGE), (
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dsql: 2 net-new causes — CreateCluster's witness-Region refusal and UpdateCluster's duplicate-metricGroups refusal both carry emulator-authored messages instead of Aurora DSQL's fixed sentences

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Two distinct validation refusals of the DSQL control plane return the right HTTP status (400) and the right error code (ValidationException) but a message this emulator authored, not the sentence Aurora DSQL answers for that error class. Both are the only assertion the check fails on: the cluster state afterwards is correct.

Cause 1 of 2: CreateCluster — a multiRegionProperties.witnessRegion equal to the cluster's own Region.
AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="CreateCluster"): POST /cluster, error ValidationException httpError 400; the operation's own documentation states the rule — "The witness Region specified in multiRegionProperties.witnessRegion cannot be the same as the cluster's Region." The recorded behavior is 400 / ValidationException with the message "Invalid input 'multi-region-properties.witness-region: <region>'. Aurora DSQL can't create the multi-region cluster because the witness Region '<region>' must be different from the cluster Region. Choose a different AWS Region and try again." Fixed text: everything outside the two <region> slots, including the hyphenated wire-ish member path `multi-region-properties.witness-region`, the sentence "Aurora DSQL can't create the multi-region cluster because the witness Region '…' must be different from the cluster Region." and the closing "Choose a different AWS Region and try again." Variable parts: the Region name, which appears twice and is taken from the request's witnessRegion (equal, in this class, to the cluster's own Region — us-west-2 in the replay, a per-environment value and not part of the template).
Emulator: 400 / ValidationException with "multiRegionProperties.witnessRegion must name a Region other than the cluster's own Region, got us-west-2" — an emulator-authored sentence that spells the member in camelCase, omits the "Invalid input '…'" prefix, omits the Aurora DSQL explanation and omits the remediation sentence.
Why: a client (or a support runbook, or a test asserting on the documented refusal text) that matches Aurora DSQL's sentence — or merely surfaces it to an operator — sees neither the documented remediation nor the member path AWS names, so a user cannot be told what to change; error-message matching against the real service fails against the emulator.
Fix: the shared witness-Region validation in the DSQL state module that both CreateCluster and UpdateCluster call must render AWS's sentence with the request's Region interpolated, rather than the generic invalid-member-value wording.
Traces: dsql.create-cluster-witness-region-equal-to-cluster-region-rejected. File citations: services/service-com-amazonaws-dsql-dsql/src/state.rs lines 3458-3474 (`validate_witness_region`, which builds the refusal via `invalid_member_value(WITNESS_REGION_MEMBER, WITNESS_REGION_REQUIREMENT, witness)`); services/service-com-amazonaws-dsql-dsql/src/ops/create_cluster.rs lines 303-313 (the call site); services/service-com-amazonaws-dsql-dsql/src/ops/update_cluster.rs (same check on the same member).

Cause 2 of 2: UpdateCluster — a metricGroups list naming one metric group twice.
AWS: Smithy (same model; smithy_query query="operation" operation="UpdateCluster"): POST /cluster/{identifier}, input member metricGroups target MetricGroupRequestList, @length max 20, uniqueItems true; error ValidationException httpError 400. The recorded behavior is 400 / ValidationException with the message "The metric group list contains duplicate metric groups. Specify each metric group only once and try again." — two fixed sentences with no variable part at all for this class (no member name, no echoed value).
Emulator: 400 / ValidationException with "1 validation error detected: Value at 'metricGroups' failed to satisfy constraint: Member must have unique values" — the framework's generic boundary-constraint wording, deliberately produced by routing the check through the constraint-violation renderer.
Why: the duplicate-metric-group refusal is a service-worded condition, not a generic constraint report; a client that distinguishes DSQL's advanced-monitoring refusals by message, or shows the message to a user, gets a constraint-walk string AWS never emits for this input and no instruction to name each group once.
Fix: the metric-groups validation helper must emit Aurora DSQL's fixed two-sentence message for a list naming a group twice instead of delegating to the generic constraint-violation renderer; the error code (ValidationException), status (400) and the modeled required `reason`/`fieldList` members stay as they are.
Traces: dsql.update-cluster-duplicate-metric-groups-rejected. File citations: services/service-com-amazonaws-dsql-dsql/src/state/metric_groups.rs lines 51-70 (`duplicated_metric_group`, which calls `crate::service::validation::fields_that_did_not_validate` with a `ViolationKind::UniqueItems` violation "worded exactly as the boundary constraint walk words that class"); services/service-com-amazonaws-dsql-dsql/src/ops/update_cluster.rs and services/service-com-amazonaws-dsql-dsql/src/ops/create_cluster.rs lines 362-371 (the two call sites).

Related: the resolved issue 20261029T193445Z-dsql-refusal-messages-are-emulator-authored-instead-of.md addressed the same CLASS of defect for other DSQL refusals; neither of these two messages is covered by it, and neither check is marked ALREADY FILED or OWNED in the replay report. The open issue 20261029T185208Z-dsql-putclusterpolicy-s-lockout-safety-refusal-carries-the.md carries the same kind of wrong-message defect for PutClusterPolicy only.

## Evidence
Cause 1 — check dsql.create-cluster-witness-region-equal-to-cluster-region-rejected (verdict mismatch), under service heading `### dsql`:

  File "check_dsql_create_cluster_witness_region_equal_to_cluster_region_rejected.py", line 105, in run
    assert got == (400, "ValidationException", expected)
  AssertionError: a witness Region equal to the cluster Region drew (400, 'ValidationException', "multiRegionProperties.witnessRegion must name a Region other than the cluster's own Region, got us-west-2")

Expected (AWS): (400, "ValidationException", "Invalid input 'multi-region-properties.witness-region: <region>'. Aurora DSQL can't create the multi-region cluster because the witness Region '<region>' must be different from the cluster Region. Choose a different AWS Region and try again.") where <region> is the Region named in the request (us-west-2 in this run — an environment value, not part of the requirement).
Actual (emulator): (400, "ValidationException", "multiRegionProperties.witnessRegion must name a Region other than the cluster's own Region, got <region>").
The status and error code agree; only the message diverges. The check's later assertions pass: no cluster carrying the refused request's tags is created.

Cause 2 — check dsql.update-cluster-duplicate-metric-groups-rejected (verdict mismatch), under service heading `### dsql`:

  File "check_dsql_update_cluster_duplicate_metric_groups_rejected.py", line 86, in run
    assert got == ("ValidationException", _DUPLICATE_MESSAGE)
  AssertionError: duplicate metric groups answered ('ValidationException', "1 validation error detected: Value at 'metricGroups' failed to satisfy constraint: Member must have unique values")

Expected (AWS): ("ValidationException", "The metric group list contains duplicate metric groups. Specify each metric group only once and try again.") — fixed text, no variable part.
Actual (emulator): ("ValidationException", "1 validation error detected: Value at 'metricGroups' failed to satisfy constraint: Member must have unique values").

## Steps to Reproduce
Cause 1:
1. Point an AWS DSQL client at the emulator.
2. Call CreateCluster(deletionProtectionEnabled=false, multiRegionProperties={"witnessRegion": <the client's own Region>}).
3. Observe the ClientError: HTTP 400, Code ValidationException — correct — but Message "multiRegionProperties.witnessRegion must name a Region other than the cluster's own Region, got <region>" instead of "Invalid input 'multi-region-properties.witness-region: <region>'. Aurora DSQL can't create the multi-region cluster because the witness Region '<region>' must be different from the cluster Region. Choose a different AWS Region and try again."
4. Re-replay dsql.create-cluster-witness-region-equal-to-cluster-region-rejected.

Cause 2:
1. Call CreateCluster(deletionProtectionEnabled=false, metricGroups=[{"metricGroup": "STATEMENT_STATISTICS"}]) and poll GetCluster until ACTIVE.
2. Call UpdateCluster(identifier=<that cluster>, metricGroups=[{"metricGroup": "STATEMENT_STATISTICS"}, {"metricGroup": "STATEMENT_STATISTICS"}]).
3. Observe the ClientError: Code ValidationException — correct — but Message "1 validation error detected: Value at 'metricGroups' failed to satisfy constraint: Member must have unique values" instead of "The metric group list contains duplicate metric groups. Specify each metric group only once and try again."
4. Re-replay dsql.update-cluster-duplicate-metric-groups-rejected.
