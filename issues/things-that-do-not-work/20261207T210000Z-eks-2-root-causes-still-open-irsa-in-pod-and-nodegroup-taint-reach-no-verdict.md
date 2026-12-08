Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.eks-irsa-projected-token-assumed-inside-the-pod-and-sub-condition-denied eks.nodegroup-taint-effect-is-translated-and-repels-an-untolerating-pod
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.eks-irsa-projected-token-assumed-inside-the-pod-and-sub-condition-denied|_wait_for#34|Timeout|return val
Issue-Key: eks.nodegroup-taint-effect-is-translated-and-repels-an-untolerating-pod|_hold_while#41|Timeout|val = fn()
Issue-Commit: 218b7cc94d822c7e3dcca44975848e243a26449c

# eks: 2 root causes still open in the served cluster data plane — the IRSA in-pod differential and the node-group taint flow reach no verdict inside the check budget

> _Note: these were causes 2 and 3 of 4 of
> `20261206T233626Z-eks-4-net-new-root-causes-in-the-e525af.md`, whose cause 1 (a Deployment that
> never converges and an in-cluster Service address that never serves) and cause 4 (an S3 refusal
> under pod-identity credentials with no `AccessDenied` payload) are fixed and replay green. They
> are SPLIT OUT here, unchanged apart from this note and the state section below, so that each
> stays open and owned by a report rather than being closed with the causes that are fixed. They
> were identified against the code base at commit `218b7cc94d822c7e3dcca44975848e243a26449c`, so
> the code base you are working in can have drifted._

## Operation
DescribeCluster (served cluster Kubernetes API)

## Description
Two root causes in the Kubernetes data plane the emulator serves at the address DescribeCluster publishes as cluster.endpoint. Everything reached THROUGH that endpoint is recorded behavior only; the modelled halves are named per cause. Each cause below is a SEPARATE defect and must be closed separately; each carries its own failing check id.

=== Cause 1 of 2: the IRSA flow (projected service-account token → AssumeRoleWithWebIdentity inside the pod) reaches no verdict ===
AWS: recorded behavior only for the in-pod half; the modeled half is that DescribeCluster returns identity.oidc.issuer and certificateAuthority.data, and that an IAM OIDC provider registered on that issuer lets sts:AssumeRoleWithWebIdentity exchange the pod's projected token for the role named by the ServiceAccount annotation. The recording's flow: a pod with a ServiceAccount whose role trust policy requires StringEquals on <issuer-host>:sub = system:serviceaccount:<ns>:<sa> and <issuer-host>:aud = sts.amazonaws.com gets AWS_WEB_IDENTITY_TOKEN_FILE projected, its in-container SDK reaches a terminal phase (Succeeded/Failed), GET /api/v1/namespaces/<ns>/pods/<pod>/log returns 200, the allowed pod writes its S3 object, and the pod whose subject fails the trust condition gets AccessDenied and leaves no object.
Emulator: the check is killed at the 60 s harness cap ('Check timed out after 60.0s'); no in-pod section (TOKENFILE / WHOAMI / PUT) is ever read, so neither the positive exchange nor the sub-condition denial is answered. The cap lands at the END of the check's own `_wait_for` helper (`_wait_for#34|return val`), i.e. where that helper returns rather than inside its poll, so the replay reports no divergence of any call.
Why: IRSA is the documented way a workload gets AWS credentials on EKS. A client that relies on it gets neither credentials nor a refusal.
Fix: the served cluster data plane — projection of the service-account token volume into an admitted pod, the pod lifecycle that must reach a terminal phase, the pods/log subresource, and the issuer/JWKS material the STS web-identity exchange validates against.
Traces: eks.eks-irsa-projected-token-assumed-inside-the-pod-and-sub-condition-denied

=== Cause 2 of 2: a managed node group's taint never reaches a verdict — neither the Node object's spec.taints translation nor the Pending/FailedScheduling repulsion is observable ===
AWS: Smithy: CreateNodegroup takes taints: [Taint{key (@length 1-63), value (@length 0-63), effect: TaintEffect}] and TaintEffect's values are NO_SCHEDULE | NO_EXECUTE | PREFER_NO_SCHEDULE; DescribeNodegroup returns nodegroup.taints in exactly that API spelling. Recorded behavior for the translation: the Node the node group registers carries the same key/value with the KUBERNETES spelling of the effect (NO_SCHEDULE → NoSchedule, NO_EXECUTE → NoExecute, PREFER_NO_SCHEDULE → PreferNoSchedule), a pod without a matching toleration stays phase Pending with a PodScheduled condition of status False and a FailedScheduling Event whose message mentions the untolerated taint, its tolerating twin runs to Succeeded, and removing the taint via UpdateNodegroupConfig lets the pending pod schedule.
Emulator: the check is killed at the 60 s harness cap, inside its own `_hold_while` helper (`_hold_while#41|val = fn()`), so no assertion about the taint is ever evaluated and the replay reports no divergence of any call.
Why: node taints are the supported way to reserve a node group's capacity. A client gets no decision at all.
Fix: the node-group lifecycle in the EKS crate (CREATING → ACTIVE plus Node registration into the served Kubernetes API), the API-enum→Kubernetes-effect translation applied to the registered Node's spec.taints, and the scheduler state that must produce Pending + PodScheduled=False + a FailedScheduling Event naming the untolerated taint.
Traces: eks.nodegroup-taint-effect-is-translated-and-repels-an-untolerating-pod

## Where each one stands
The halves these two causes' "Fix:" paragraphs name are now served and pinned end to end, and neither check moved when they landed — so whatever each one still waits on is NOT identifiable from the evidence the replay gives (it reports only the harness cap, with no diverging call), and finding it needs a replay with per-wait timing or the check's own waits named:

* a node group's clock-owed moves settle on every request to the cluster's Kubernetes API, so a client that talks only to that address sees its nodes and the pods waiting for that capacity are placed
  (`services/service-com-amazonaws-eks-awswesleyfrontend/src/state/kubernetes_api.rs`,
  pinned by `tests/all/kubernetes_control_plane_settlement.rs`);
* the taint translation, the Pending pod with `PodScheduled=False`, the `FailedScheduling` event naming the untolerated taint and the tolerating twin running to `Succeeded` are served
  (`src/state/kubernetes_nodes.rs`, pinned by `tests/all/nodegroup_taint_scheduling.rs`), and
  removing the taint through `UpdateNodegroupConfig` now lets the pending pod schedule
  (pinned by `tests/all/kubernetes_control_plane_settlement.rs`);
* the cluster's events are served in `events.k8s.io/v1` as well as in the core group, which is
  the resource a current client reads them through
  (`src/state/kubernetes_events.rs`, pinned by `tests/all/kubernetes_events_api_group.rs`);
* the IRSA in-pod half is served: the projected token is a readable file at the path the
  admission wrote, the in-container CLI exchanges it at `sts:AssumeRoleWithWebIdentity` and
  reports the assumed-role identity, and the role's own policies decide its object-store calls
  (`src/state/kubernetes_container_aws_cli.rs`, driven over the whole emulator by
  `core/router/tests/all/eks_pod_identity_credential_reaches_inside_the_pod.rs`).

Whoever picks this up should re-replay both checks with per-wait timing and record WHICH wait the
cut-off lands in before changing anything: the two surfaces this kind of flow has needed and that
are still not served at all are the pods/exec connection upgrade (blocked in the core, see
`issues/things-that-do-not-work/20261130T094500Z-eks-2-root-causes-still-open-in-the-served-cluster-data-plane-in-pod-surfaces.md`)
and a WATCH on a collection (`?watch=true` is read as a plain list by
`src/state/kubernetes_lists.rs`, so a client that streams a watch is answered one list and never
a stream), either of which a polling client can be written against.

## Evidence
Suite report (322/365 passed), service heading `### eks`:

1. [mismatch] eks.eks-irsa-projected-token-assumed-inside-the-pod-and-sub-condition-denied
   Error: Check timed out after 60.0s
   Expected: the IRSA pod terminates (Succeeded/Failed), GET /api/v1/namespaces/<ns>/pods/<pod>/log returns 200, the OK pod's sts:GetCallerIdentity and s3 PutObject succeed, and the pod whose ServiceAccount fails the role's <issuer-host>:sub condition gets AccessDenied with no object written.
   Actual: no in-pod section observed at all.

2. [mismatch] eks.nodegroup-taint-effect-is-translated-and-repels-an-untolerating-pod
   Error: Check timed out after 60.0s
   Expected: node group with taints=[{key,value,effect:NO_SCHEDULE}] reaches ACTIVE; DescribeNodegroup echoes the taint in the API enum; the registered Node's spec.taints carries the same key/value with effect 'NoSchedule'; the untolerating pod stays Pending with a FailedScheduling Event mentioning the untolerated taint while the tolerating twin reaches Succeeded.
   Actual: no assertion reached.

Model facts used: eks Smithy — Taint{key @length 1-63, value @length 0-63, effect}, TaintEffect = NO_SCHEDULE|NO_EXECUTE|PREFER_NO_SCHEDULE; DescribeNodegroup -> nodegroup.taints; DescribeUpdate -> Update.status in InProgress|Failed|Cancelled|Successful.

## Steps to Reproduce
1. Build and boot the emulator from this checkout (run_behavioral_suite builds and boots it).
2. Re-replay the two checks listed in trace_ids, with per-wait timing, and record which wait the cut-off lands in.
3. Cause 1: register an IAM OIDC provider on the cluster's identity.oidc.issuer, create two roles whose trust policies differ only in the <issuer-host>:sub they allow, run one pod per ServiceAccount, wait for each pod to reach a terminal phase and read /pods/<pod>/log: the allowed pod must write its S3 object, the other must report AccessDenied and write nothing.
4. Cause 2: CreateNodegroup with taints=[{key:'sim2real.io/t-<x>', value:'v-<y>', effect:'NO_SCHEDULE'}]; wait for ACTIVE; assert DescribeNodegroup echoes it; GET the Node labelled eks.amazonaws.com/nodegroup=<ng> and assert spec.taints carries effect 'NoSchedule'; create two otherwise-identical pods differing only in the toleration and assert Pending + FailedScheduling (message mentioning the untolerated taint) vs Succeeded; then UpdateNodegroupConfig removing the taint and assert the pending pod schedules.
