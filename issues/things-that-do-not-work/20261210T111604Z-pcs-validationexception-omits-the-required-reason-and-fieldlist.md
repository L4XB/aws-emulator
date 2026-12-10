Issue-Source: trace-sweep-divergence
Issue-Trace: pcs-cluster-and-node-group-lifecycle
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pcs-cluster-and-node-group-lifecycle pcs-update-cluster-accounting-purge-days-range pcs-create-compute-node-group-bootstrap-script-count pcs-update-compute-node-group-scale-down-idle-range
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs|UpdateCluster|4xx->4xx|$.fieldList
Issue-Key: pcs|UpdateCluster|4xx->4xx|$.message
Issue-Key: pcs|UpdateCluster|4xx->4xx|$.reason
Issue-Key: pcs|CreateComputeNodeGroup|4xx->4xx|$.fieldList
Issue-Key: pcs|CreateComputeNodeGroup|4xx->4xx|$.message
Issue-Key: pcs|CreateComputeNodeGroup|4xx->4xx|$.reason
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->4xx|$.fieldList
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->4xx|$.message
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->4xx|$.reason
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 00f5430af5b9bee0cde3828dc250b2b408a4c9f3

# pcs ValidationException omits the required reason and fieldList and quotes the rejected value

> _Note: this issue was identified against the code base at commit `00f5430af5b9bee0cde3828dc250b2b408a4c9f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCluster

## Description
Every constraint refusal PCS makes is served with the right status (400) and error class (ValidationException) but the wrong BODY: the required `reason` member and the `fieldList` member are both absent, and the message interpolates the rejected value where AWS's PCS message does not. Three replayed refusals, one shared envelope fault.

Shared root cause, true of all three causes:

AWS: Smithy `com.amazonaws.pcs#ValidationException` declares `message` (required), `reason` (required, target `ValidationExceptionReason` with values `unknownOperation`, `cannotParse`, `fieldValidationFailed`, `other`) and `fieldList` (list of `ValidationExceptionField{name, message}`, both members required). For an input-constraint violation PCS answers 400 with `reason: "fieldValidationFailed"` and one `fieldList` entry per offending member, and the recorded message is
  "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: <constraint clause>"
where the FIXED text is `1 validation error detected: Value at '` ... `' failed to satisfy constraint: ` and the VARIABLE parts are the member path taken from the request and the constraint clause and limit taken from the member's model trait (e.g. `Member must have value greater than or equal to 1` for `@range(min: 1)`, `Member must have length less than or equal to 20` for `@length(max: 20)`). Note that PCS does NOT include the rejected value in the sentence. Each `fieldList[i].message` is the same clause without the leading `1 validation error detected: ` count prefix, and `fieldList[i].name` is the member path.

Emulator: answers 400 ValidationException whose body carries `message` only — `reason` is absent (a required member) and `fieldList` is absent — and whose message inserts the rejected value, rendering `Value '<value>' at '<memberPath>' failed to satisfy constraint: ...` instead of `Value at '<memberPath>' failed to satisfy constraint: ...`.

Why: a client deserializing `ValidationException` as modelled is missing a required member, so a strict SDK/consumer fails to decode the error at all; a client that branches on `reason == "fieldValidationFailed"` or walks `fieldList` to tell the user which field was wrong gets nothing to branch on. The reworded message also breaks any consumer matching PCS's sentence, and it leaks the submitted value into the error text where AWS suppresses it.

Fix: the pcs crate's shared validation-refusal constructor (the `ValidationException`/`ValidationExceptionField` builder in services/service-com-amazonaws-pcs-awsparallelcomputingservice/src/state.rs, used by the boundary/constraint checks of the cluster and compute-node-group handlers): set `reason = "fieldValidationFailed"`, populate `fieldList` with one `{name, message}` per offending member path, and render the message without interpolating the rejected value.

Cause 1 of 3: UpdateCluster, `slurmConfiguration.scaleDownIdleTimeInSeconds` below its `@range(min: 1)`. AWS message: "1 validation error detected: Value at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 1" with `reason: fieldValidationFailed` and one `fieldList` entry for that member; emulator renders "Value '0' at 'slurmConfiguration.scaleDownIdleTimeInSeconds' ..." and omits both members. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#13` (same cluster at `pcs-update-cluster-accounting-purge-days-range#task#2` and `#task#4`).
Cause 2 of 3: CreateComputeNodeGroup, `nodeLifecycleActions.stages.nodeBootstrapped` above its `@length(max: 20)`. AWS message: "1 validation error detected: Value at 'nodeLifecycleActions.stages.nodeBootstrapped' failed to satisfy constraint: Member must have length less than or equal to 20", with `reason` and `fieldList`; emulator renders "Value '21 items' at 'nodeLifecycleActions.stages.nodeBootstrapped' ..." and omits both members. Fixture `pcs-create-compute-node-group-bootstrap-script-count`, step `task#3` (also `#task#5`).
Cause 3 of 3: UpdateComputeNodeGroup, `slurmConfiguration.scaleDownIdleTimeInSeconds` above its `@range(max: 10000000)`. AWS message: "1 validation error detected: Value at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to satisfy constraint: Member must have value less than or equal to 10000000", with `reason` and `fieldList`; emulator renders "Value '10000001' at ..." and omits both members. Fixture `pcs-update-compute-node-group-scale-down-idle-range`, step `task#2` (also `#task#4`).

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict `mismatch`, expected 400 / actual 400 on all three clusters — the status and error class match; the body does not.

UpdateCluster (pcs-cluster-and-node-group-lifecycle#task#13):
  $.message: value_mismatch (expected "1 validation error detected: Value at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value '0' at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 1")
  $.reason: missing (expected 'fieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'slurmConfiguration.scaleDownIdleTimeInSeconds', 'message': "Value at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to satisfy constraint: Member must have value greater than or equal to 1"}], got None)

CreateComputeNodeGroup (pcs-create-compute-node-group-bootstrap-script-count#task#3):
  $.message: expected "...Value at 'nodeLifecycleActions.stages.nodeBootstrapped' failed to satisfy constraint: Member must have length less than or equal to 20", got "...Value '21 items' at 'nodeLifecycleActions.stages.nodeBootstrapped' failed..."
  $.reason: missing (expected 'fieldValidationFailed'); $.fieldList: missing

UpdateComputeNodeGroup (pcs-update-compute-node-group-scale-down-idle-range#task#2):
  $.message: expected "...Value at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to satisfy constraint: Member must have value less than or equal to 10000000", got "...Value '10000001' at ..."
  $.reason: missing (expected 'fieldValidationFailed'); $.fieldList: missing

Model evidence (smithy_query shape ValidationException, ValidationExceptionReason, ValidationExceptionField, ClusterSlurmConfiguration, ComputeNodeGroupSlurmConfiguration, NodeLifecycleStages): `ValidationException.reason` is required; `ClusterSlurmConfiguration$scaleDownIdleTimeInSeconds` @range(min 1, max 10000000); `ComputeNodeGroupSlurmConfiguration$scaleDownIdleTimeInSeconds` @range(min -1, max 10000000); `NodeLifecycleStages$nodeBootstrapped` @length(min 1, max 20).

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Inspect fixture `pcs-cluster-and-node-group-lifecycle` step `task#13` (UpdateCluster with slurmConfiguration.scaleDownIdleTimeInSeconds = 0), `pcs-create-compute-node-group-bootstrap-script-count` step `task#3` (CreateComputeNodeGroup with 21 nodeBootstrapped scripts) and `pcs-update-compute-node-group-scale-down-idle-range` step `task#2` (UpdateComputeNodeGroup with scaleDownIdleTimeInSeconds = 10000001).
4. In each 400 body: `reason` and `fieldList` are absent, and `message` carries `Value '<rejected value>' at '<member>'` instead of AWS's `Value at '<member>'`.
