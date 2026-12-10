Issue-Source: trace-sweep-divergence
Issue-Trace: pcs-node-group-and-queue-update
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pcs-node-group-and-queue-update pcs-cluster-and-node-group-lifecycle pcs-compute-node-group-and-queue-lifecycle pcs-create-compute-node-group-bootstrap-script-count pcs-update-cluster-accounting-purge-days-range
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->2xx|$.__type
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->2xx|$.fieldList
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->2xx|$.message
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->2xx|$.reason
Issue-Key: pcs|UpdateComputeNodeGroup|4xx->2xx|status
Issue-Key: pcs|GetComputeNodeGroup|2xx->2xx|$.computeNodeGroup.scalingConfiguration.maxInstanceCount
Issue-Key: pcs|GetComputeNodeGroup|4xx->4xx|$.resourceType
Issue-Key: pcs|UpdateCluster|4xx->4xx|$.Message
Issue-Key: pcs|UpdateCluster|4xx->4xx|$.__type
Issue-Related: 20261210T111604Z-pcs-createdat-and-modifiedat-are-serialized-as-epoch.md
Issue-Related: 20261210T111604Z-pcs-validationexception-omits-the-required-reason-and-fieldlist.md
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 00f5430af5b9bee0cde3828dc250b2b408a4c9f3

# pcs refusals diverge: missing Slurm-version gate, wrong error class and non-AWS messages

> _Note: this issue was identified against the code base at commit `00f5430af5b9bee0cde3828dc250b2b408a4c9f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateComputeNodeGroup

## Description
Five replayed refusal/precondition divergences on the pcs compute-node-group and cluster paths: one refusal AWS makes is not made at all (and corrupts the stored record as a result), one not-found refusal names the wrong resource type, one refusal states an emulator-authored sentence, and one refusal answers the wrong error class entirely. Causes are numbered; each has its own fixture and step and must be re-replayed.

Cause 1 of 5: UpdateComputeNodeGroup accepts a per-group `scaleDownIdleTimeInSeconds` on a cluster whose Slurm version does not support it.
AWS: `com.amazonaws.pcs#ComputeNodeGroupSlurmConfiguration$scaleDownIdleTimeInSeconds` documents "This overrides the cluster-level scaleDownIdleTimeInSeconds setting. ... Requires Slurm version 25.11 or later." A request that sets it on a group whose cluster runs an older scheduler version is refused 400 `ValidationException` (`__type` `com.amazon.aws.pcs.service.exceptions#ValidationException`) with `reason: "fieldValidationFailed"`, `message: "Invalid scaleDownIdleTimeInSeconds: scaleDownIdleTimeInSeconds is only supported for Slurm version 25.11 or later."` and `fieldList: [{"name": "scaleDownIdleTimeInSeconds", "message": "scaleDownIdleTimeInSeconds is only supported for Slurm version 25.11 or later."}]`. The whole sentence is fixed text — the only variable part is the member name, which is also the `fieldList` entry's `name`; the version in the sentence is the one the member's documentation states.
Emulator: answers 200 and applies the update.
Why: a client gets a compute node group that reports a per-group scale-down override the cluster's scheduler cannot honour, and never learns its configuration is unsupported — the exact misconfiguration AWS refuses at the API.
Fix: UpdateComputeNodeGroup's validation in the pcs crate — gate `slurmConfiguration.scaleDownIdleTimeInSeconds` on the owning cluster's scheduler version before the update is applied, and raise the modelled ValidationException (with `reason`/`fieldList`, see the separate ValidationException-envelope issue for pcs).
Traces: fixture `pcs-node-group-and-queue-update`, step `task#17`.

Cause 2 of 5: the state left behind by Cause 1 — GetComputeNodeGroup reports `scalingConfiguration.maxInstanceCount` from the update AWS refused.
AWS: because the UpdateComputeNodeGroup of Cause 1 is refused, nothing in it is applied, so the group still reports the scaling bounds it had before (recorded: `maxInstanceCount` unchanged at its previous value, 0 in this fixture). `ScalingConfiguration$maxInstanceCount` is `required` with `@range(min: 0)` and `@default(0)`.
Emulator: having accepted the refused update, reports the request's new `maxInstanceCount` instead of the pre-update value.
Why: a client reading the group after a request AWS rejected sees a fleet bound that was never accepted, so its view of the group's capacity is wrong.
Fix: same as Cause 1 — refusing the request before any member of it is persisted also fixes this read. Verify on this step, not only on Cause 1's.
Traces: fixture `pcs-node-group-and-queue-update`, step `task#18`. (This step also carries the epoch-number `createdAt`/`modifiedAt` fault filed separately for pcs.)

Cause 3 of 5: GetComputeNodeGroup's not-found refusal names the wrong `resourceType`.
AWS: `com.amazonaws.pcs#ResourceNotFoundException` declares `message`, `resourceId` and `resourceType`, all required: "The type or category of the resource that was not found." For a compute node group the recorded value of `resourceType` is `NodeGroup ID` (recorded behavior only — the model does not enumerate the token set). `resourceId` is the identifier taken from the request.
Emulator: answers the same status with `resourceType: "Compute Node Group ID"`.
Why: a client that switches on `resourceType` to decide which resource it must create or re-resolve never matches PCS's token, so its error handling falls through.
Fix: the not-found refusal for compute-node-group lookups in the pcs crate (the `ResourceNotFoundException` constructor shared by the compute-node-group handlers) must publish PCS's own type token. A resolved issue (20261106T154605Z-pcs-2-net-new-root-causes-resourcenotfoundexception-resourcetype) corrected the cluster token to `Cluster ID`; the compute-node-group token is still wrong and is not covered by it.
Traces: fixture `pcs-cluster-and-node-group-lifecycle`, step `task#19` (also `pcs-compute-node-group-and-queue-lifecycle#task#22`).

Cause 4 of 5: CreateComputeNodeGroup's instance-profile refusal states an emulator-authored sentence.
AWS: an `iamInstanceProfileArn` whose instance profile contains no role is refused with the fixed message "The provided instance-profile does not contain any role." (recorded behavior; `ComputeNodeGroup$iamInstanceProfileArn` documents only the profile/role requirements). The sentence has no variable part.
Emulator: answers the same status with "AWS PCS can't access a role associated with the instance profile because the role ARN is invalid. For more information, see CreateComputeNodeGroup or UpdateComputeNodeGroup in the API reference."
Why: the emulator's sentence names a different cause (an invalid role ARN rather than a profile with no role), so a client or operator diagnosing the failure — or matching on the message — is pointed at the wrong fix.
Fix: the instance-profile resolution refusal in the pcs crate (`state::instance_profile`, as used by CreateComputeNodeGroup's validation) must state AWS's sentence for the empty-profile case.
Traces: fixture `pcs-create-compute-node-group-bootstrap-script-count`, step `task#4` (also `#task#6`).

Cause 5 of 5: UpdateCluster on an unresolvable cluster identifier answers ResourceNotFoundException instead of the access-denied refusal.
AWS: a `clusterIdentifier` that does not resolve in the caller's account is refused with `__type: "com.amazon.coral.service#AccessDeniedException"` and the member `Message` (capitalised), whose text is the IAM-style sentence "User: <caller principal ARN> is not authorized to perform: pcs:UpdateCluster on resource: <clusterIdentifier> as either the resource does not exist, some policy explicitly denies access, or no policy grants access". Fixed text: `User: ` ... ` is not authorized to perform: ` ... ` on resource: ` ... ` as either the resource does not exist, some policy explicitly denies access, or no policy grants access`; variable parts: the caller's principal ARN from the signing identity, the action (`pcs:` + the operation name) and the identifier taken from the request. `AccessDeniedException` is a modelled error of UpdateCluster.
Emulator: answers `__type: "ResourceNotFoundException"` with `Message: "AWS PCS couldn't find the cluster you specified."`.
Why: the emulator discloses that the cluster does not exist where AWS deliberately conflates non-existence with denial, and a client branching on `AccessDeniedException` (retry with another role, surface a permissions error) instead sees a not-found and takes the wrong branch.
Fix: UpdateCluster's cluster-resolution refusal in the pcs crate (`state::cluster_authorization`, which the cluster-scoped handlers share) must answer the coral `AccessDeniedException` with the IAM-style sentence for an identifier it cannot resolve. Two resolved issues moved this boundary for the delete and child-operation paths (20261107T101541Z-pcs-cluster-scoped-delete-operations-refuse-an-unknown, 20261116T214431Z-pcs-cluster-scoped-child-operations-refuse-a-nonexistent); neither covers UpdateCluster with a non-`pcs_` identifier.
Traces: fixture `pcs-update-cluster-accounting-purge-days-range`, step `task#3` (also `#task#5`).

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict `mismatch` on all five clusters.

Cause 1 — pcs-node-group-and-queue-update#task#17, UpdateComputeNodeGroup, expected 400 / actual 200:
  status: expected 400, got 200
  $.__type: missing (expected 'com.amazon.aws.pcs.service.exceptions#ValidationException')
  $.message: missing (expected 'Invalid scaleDownIdleTimeInSeconds: scaleDownIdleTimeInSeconds is only supported for Slurm version 25.11 or later.')
  $.reason: missing (expected 'fieldValidationFailed')
  $.fieldList: missing (expected [{'name': 'scaleDownIdleTimeInSeconds', 'message': 'scaleDownIdleTimeInSeconds is only supported for Slurm version 25.11 or later.'}])

Cause 2 — pcs-node-group-and-queue-update#task#18, GetComputeNodeGroup, expected 200 / actual 200:
  $.computeNodeGroup.scalingConfiguration.maxInstanceCount: value_mismatch (expected 0, got 1)
  (plus $.computeNodeGroup.createdAt/modifiedAt epoch-number mismatches, filed separately)

Cause 3 — pcs-cluster-and-node-group-lifecycle#task#19, GetComputeNodeGroup, expected 400 / actual 400:
  $.resourceType: value_mismatch (expected 'NodeGroup ID', got 'Compute Node Group ID')

Cause 4 — pcs-create-compute-node-group-bootstrap-script-count#task#4, CreateComputeNodeGroup, expected 400 / actual 400:
  $.message: value_mismatch (expected 'The provided instance-profile does not contain any role.', got "AWS PCS can't access a role associated with the instance profile because the role ARN is invalid. For more information, see CreateComputeNodeGroup or UpdateComputeNodeGroup in the API reference.")

Cause 5 — pcs-update-cluster-accounting-purge-days-range#task#3, UpdateCluster, expected 400 / actual 400:
  $.__type: value_mismatch (expected 'com.amazon.coral.service#AccessDeniedException', got 'ResourceNotFoundException')
  $.Message: value_mismatch (expected 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: pcs:UpdateCluster on resource: <clusterIdentifier> as either the resource does not exist, some policy explicitly denies access, or no policy grants access', got "AWS PCS couldn't find the cluster you specified.")

Model evidence (smithy_query): `ComputeNodeGroupSlurmConfiguration$scaleDownIdleTimeInSeconds` — "Requires Slurm version 25.11 or later"; `ScalingConfiguration$maxInstanceCount` required, @range(min 0), @default(0); `ResourceNotFoundException` members message/resourceId/resourceType all required; `AccessDeniedException` is a modelled error of UpdateCluster; `ComputeNodeGroup$iamInstanceProfileArn` role/profile requirements.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1/2: inspect fixture `pcs-node-group-and-queue-update` step `task#17` — UpdateComputeNodeGroup sets slurmConfiguration.scaleDownIdleTimeInSeconds on a group whose cluster runs a Slurm version older than 25.11; the emulator answers 200 instead of the 400 ValidationException — then step `task#18`, where GetComputeNodeGroup reports the scalingConfiguration.maxInstanceCount of that refused update.
4. Cause 3: fixture `pcs-cluster-and-node-group-lifecycle` step `task#19` — GetComputeNodeGroup for an unknown group; read `resourceType`.
5. Cause 4: fixture `pcs-create-compute-node-group-bootstrap-script-count` step `task#4` — CreateComputeNodeGroup with an instance profile containing no role; read `message`.
6. Cause 5: fixture `pcs-update-cluster-accounting-purge-days-range` step `task#3` — UpdateCluster naming a cluster that does not resolve; read `__type` and `Message`.
