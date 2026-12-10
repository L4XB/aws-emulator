Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.eks-pinned-addon-version-is-the-image-running-in-the-cluster
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.eks-pinned-addon-version-is-the-image-running-in-the-cluster|_wait_for#29|Timeout|return val
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 62346da46d079d16bf592f8c56cc95b44d8cfb44

# eks: a pinned add-on version never becomes the image running in the served cluster — the kube-proxy DaemonSet/rollout never reflects CreateAddon's addonVersion

> _Note: this issue was identified against the code base at commit `62346da46d079d16bf592f8c56cc95b44d8cfb44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
ONE net-new root cause in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend), surfaced by the single failing check the suite report marks neither "ALREADY FILED" nor "OWNED by".

Cause 1 of 1 — installing an EKS add-on at a pinned version produces no corresponding, version-tagged workload in the served cluster, so the add-on install seam between the EKS control plane and the cluster's own Kubernetes API never completes for a polling client.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): DescribeAddonVersions (GET /addons/supported-versions, 200) returns addons[].addonVersions[].compatibilities[] with clusterVersion and defaultVersion, so for one Kubernetes version exactly one compatible add-on version is the default and at least one other compatible version exists to pin. CreateAddon (POST /clusters/{clusterName}/addons, 200) takes addonName, addonVersion and resolveConflicts and returns Addon; the add-on walks to status ACTIVE (AddonStatus = CREATING|ACTIVE|CREATE_FAILED|UPDATING|DELETING|DELETE_FAILED|DEGRADED|UPDATE_FAILED) and DescribeAddon (GET /clusters/{clusterName}/addons/{addonName}, 200) then reports addonVersion equal to the version that was pinned. Recorded behavior only for the in-cluster half: on a real cluster an ACTIVE add-on IS a workload — the kube-system kube-proxy DaemonSet's container named kube-proxy runs an image whose tag is exactly the installed addonVersion, the image moves from whatever it was before to that version when CreateAddon pins a different compatible one, and the DaemonSet rolls out to convergence (status.numberReady == status.updatedNumberScheduled == status.desiredNumberScheduled, desiredNumberScheduled equal to the number of nodes carrying eks.amazonaws.com/nodegroup=<nodegroupName>, numberMisscheduled 0).

Emulator: the check is cut off with the single detail line "Error: Check timed out after 60.0s" — no assertion is reached and no wrong status, version or refusal is recorded. The flow polls, in order, DescribeCluster for ACTIVE (its own budget 1500 s), DescribeNodegroup for ACTIVE (900 s), GET /apis/apps/v1/namespaces/kube-system/daemonsets/kube-proxy on the cluster's advertised endpoint, DescribeAddon for ACTIVE (600 s), then the DaemonSet image for the pinned tag and the rollout for convergence (420 s each). Every budget is far above the 60 s cut-off and each loop probes BEFORE sleeping, so a state that is already settled is seen on the first probe. Hypothesis (the suite reports the timeout, not which call hung): one of these never settles — either the cluster/node-group/add-on records do not reach ACTIVE promptly, or the served Kubernetes API has no kube-proxy DaemonSet object at all, so the image/rollout predicate can never be satisfied.

Why:      pinning an add-on version is only ever done to control what actually runs in the cluster. A client that pins a version and then waits for the DaemonSet image to move, or for the rollout to converge, hangs forever: the control-plane add-on record and the cluster disagree with no way for the client to tell, and no add-on upgrade/rollback procedure can be exercised against the emulator.

Fix:      the add-on install/update seam between the eks crate's control-plane add-on slice and its served cluster Kubernetes API — materialising the add-on's kube-system workload (the kube-proxy DaemonSet), deriving its container image tag from the installed addonVersion, and progressing its rollout status (desiredNumberScheduled from the node-group's registered nodes, updatedNumberScheduled/numberReady to convergence, numberMisscheduled 0) — together with the owed CREATING->ACTIVE transitions of the cluster, node group and add-on records that gate it.

Related but not covering it: the open issue 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md describes the same family in its cause 3 and lists this check among its trace ids, but the suite report does not mark this check OWNED by it (its recorded replay key no longer matches the failure), so it is filed here and must be closed against this check's replay.

Traces:   eks.eks-pinned-addon-version-is-the-image-running-in-the-cluster.

## Evidence
Suite simparity-behavioral-aws-v1: 339/393 passed (86.3%); service eks 303/343 with 40 failures, of which 39 are marked "OWNED by" an existing open issue and skipped. The one remaining failure is:

[mismatch] eks.eks-pinned-addon-version-is-the-image-running-in-the-cluster
  Error: Check timed out after 60.0s

That is the whole detail — the check produced no assertion failure, so it never got past a poll loop. Expected (what the check asserts once it gets there): DescribeAddonVersions(addonName='kube-proxy', kubernetesVersion=<cluster version>) lists exactly one default and >=2 compatible versions for that Kubernetes version; after CreateAddon(addonName='kube-proxy', addonVersion=<a compatible version other than the one running>, resolveConflicts='OVERWRITE') the add-on reaches status ACTIVE and DescribeAddon reports addonVersion == the pinned version; GET /apis/apps/v1/namespaces/kube-system/daemonsets/kube-proxy then shows the container named 'kube-proxy' with an image ending in ':<pinned version>' and different from the image observed before the pin; and the DaemonSet's status satisfies numberReady == updatedNumberScheduled == desiredNumberScheduled, desiredNumberScheduled == the number of nodes matching labelSelector eks.amazonaws.com/nodegroup=<nodegroup>, numberMisscheduled == 0. Actual: none of these is ever observed — the check is killed inside a wait at 60 s while the cluster/node-group/add-on state or the in-cluster DaemonSet object it polls for does not appear. The pinned version is a value from the catalogue the emulator itself serves and the image tag is derived from it; no literal version string from this run is part of the requirement.

## Steps to Reproduce
Boot the emulator and point a boto3 eks client, plus a Kubernetes client at the cluster endpoint/CA the emulator advertises, at it.
1. create_cluster(name=<n>, roleArn=..., resourcesVpcConfig={subnetIds in >=2 AZs, endpointPublicAccess: true}) and poll describe_cluster until status == 'ACTIVE'.
2. create_nodegroup(clusterName=<n>, nodegroupName=<ng>, scalingConfig={min:2,max:2,desired:2}, instanceTypes=['t3.medium'], amiType='AL2023_x86_64_STANDARD') and poll describe_nodegroup until status == 'ACTIVE'.
3. GET /apis/apps/v1/namespaces/kube-system/daemonsets/kube-proxy on the cluster's advertised endpoint (trusting only cluster.certificateAuthority.data, bearer token k8s-aws-v1.<presigned sts GetCallerIdentity with x-k8s-aws-id: <n>>) -> expect 200 with a container named 'kube-proxy'; record its image.
4. describe_addon_versions(addonName='kube-proxy', kubernetesVersion=<cluster version>) -> expect exactly one compatibility entry with defaultVersion true and at least two compatible addonVersions.
5. create_addon(clusterName=<n>, addonName='kube-proxy', addonVersion=<a compatible version whose tag is not the one recorded in step 3>, resolveConflicts='OVERWRITE'); poll describe_addon until status == 'ACTIVE' and assert addon.addonVersion == the pinned version.
6. Re-GET the kube-proxy DaemonSet -> its 'kube-proxy' container image must now end in ':<pinned version>' and differ from the step-3 image; then poll its status until numberReady == updatedNumberScheduled == desiredNumberScheduled, with desiredNumberScheduled equal to the count from GET /api/v1/nodes?labelSelector=eks.amazonaws.com%2Fnodegroup%3D<ng> and numberMisscheduled == 0.
Every stage must settle promptly enough for the whole flow to finish in one client session. Replay eks.eks-pinned-addon-version-is-the-image-running-in-the-cluster to confirm.
