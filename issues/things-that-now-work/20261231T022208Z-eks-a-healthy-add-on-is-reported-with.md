Issue-Source: trace-sweep-divergence
Issue-Trace: eks-efsfips-traj-reference-install-retry-and-update-while-creating
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-efsfips-traj-reference-install-retry-and-update-while-creating eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|DescribeAddon|2xx->2xx|$.addon.health.issues[*]
Issue-Key: eks|DeleteAddon|2xx->2xx|$.addon.health.issues[*]
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# eks: a healthy add-on is reported with a fabricated InsufficientNumberOfReplicas health issue (2 causes)

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAddon

## Description
Two net-new wire root causes that share one fault: the emulator synthesises an add-on health issue that the recorded add-on does not have, and serves it from both of the operations that return an Addon. Neither cluster is marked stub_path or owned_by in the replay report, and no open issue carries these replay keys; the open issue 20261209T003343Z-eks-catalog-reads-omit-and-mis-render-published.md owns the catalog read divergences (DescribeAddonVersions / DescribeClusterVersions / DescribeAddonConfiguration) in the same corpus, not Addon.health.

Cause 1 of 2: DescribeAddon reports a health issue on an add-on with no health issues.
AWS: Smithy models DescribeAddon GET /clusters/{clusterName}/addons/{addonName} returning an Addon whose health member is an AddonHealth with an `issues` list of AddonIssue{code: AddonIssueCode, message, resourceIds}. InsufficientNumberOfReplicas is a real member of the AddonIssueCode enum, but it is reported only when the add-on's deployments actually have unschedulable pods; for a normally installed add-on the recorded response carries health.issues as an empty list. Recorded behaviour only for the emulator's extra entry: the recording asserts no issues[0] exists at all.
Emulator: health.issues[0] is present with code 'InsufficientNumberOfReplicas' and message 'The add-on is unhealthy because all deployments have all pods unscheduled no nodes available to schedule pods' — a constant the emulator emits regardless of the add-on's actual state (and whose text is not even grammatical AWS wording).
Why: a client or operator that gates on health.issues being empty — the documented way to tell a healthy add-on from a DEGRADED one — concludes every add-on is unhealthy, and remediation/alerting logic fires permanently against the emulator while passing on AWS.
Fix: the DescribeAddon handler's state — derive health.issues from the add-on's modelled condition and emit an empty list for a healthy add-on, instead of injecting a fixed issue.
Traces: eks-efsfips-traj-reference-install-retry-and-update-while-creating#task#9.

Cause 2 of 2: DeleteAddon returns the same fabricated health issue in its Addon.
AWS: Smithy models DeleteAddon DELETE /clusters/{clusterName}/addons/{addonName} returning the Addon (http code 200). The add-on it echoes carries the add-on's real health, which for a normally installed add-on is health.issues == [].
Emulator: the Addon returned by DeleteAddon carries the identical fabricated issues[0] {code 'InsufficientNumberOfReplicas', message 'The add-on is unhealthy because all deployments have all pods unscheduled no nodes available to schedule pods'}.
Why: the delete response is the last view a client gets of the add-on; it reports a failure condition that never existed, so teardown logs and rollback decisions are made on a false health signal.
Fix: the same add-on health source behind the DeleteAddon handler's response serialisation — one health projection shared with DescribeAddon rather than a constant issue list.
Traces: eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#7.

## Evidence
Cause 1 — eks-efsfips-traj-reference-install-retry-and-update-while-creating#task#9, DescribeAddon, status 200 on both sides: "$.addon.health.issues[0]: extra (expected None, got {'code': 'InsufficientNumberOfReplicas', 'message': 'The add-on is unhealthy because all deployments have all pods unscheduled no nodes available to schedule pods'})".

Cause 2 — eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#7, DeleteAddon, status 200 on both sides: "$.addon.health.issues[0]: extra (expected None, got {'code': 'InsufficientNumberOfReplicas', 'message': 'The add-on is unhealthy because all deployments have all pods unscheduled no nodes available to schedule pods'})".

In both recordings the expected Addon carries health == {'issues': []}. The code and message above are emitted verbatim and identically in both operations, which is what identifies them as a fixed emulator-authored value rather than observed add-on health.

## Steps to Reproduce
1. CreateCluster and wait for it; CreateAddon(clusterName, addonName='aws-efs-csi-driver', configurationValues='{"useFIPS": true}').
2. Call DescribeAddon(clusterName, addonName) → the Addon comes back with health.issues containing an InsufficientNumberOfReplicas entry instead of health.issues == [] (Cause 1).
3. Call DeleteAddon(clusterName, addonName) → the Addon in the 200 response carries the same InsufficientNumberOfReplicas entry instead of an empty issues list (Cause 2).
