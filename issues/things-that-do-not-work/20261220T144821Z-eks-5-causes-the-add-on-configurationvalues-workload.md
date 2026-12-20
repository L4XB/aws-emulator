Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload eks.hpa-min-replicas-above-max-replicas-rejected eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling eks.delete-certificate-authority-in-use-blocked
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.hpa-min-replicas-above-max-replicas-rejected|_run#18|Timeout|return subprocess.run(
Issue-Key: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops|_run#17|Timeout|return subprocess.run(
Issue-Key: eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling|_run#15|Timeout|return subprocess.run(
Issue-Key: eks.delete-certificate-authority-in-use-blocked|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s; last observed={last!r}")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e

# eks: 5 causes — the add-on configurationValues→workload flow, all three HorizontalPodAutoscaler data-plane flows, and the certificate-authority update settlement all reach no verdict

> _Note: this issue was identified against the code base at commit `5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Five net-new root causes in the served EKS cluster surface. None of the five checks below is marked ALREADY FILED or OWNED in the replay report.

=== Cause 1 of 5: an add-on's configurationValues never reach the in-cluster workload ===
AWS: Smithy models CreateAddon (POST /clusters/{clusterName}/addons) and UpdateAddon (POST /clusters/{clusterName}/addons/{addonName}/update) with a `configurationValues` String member, and DeleteAddon removes the add-on. AWS applies those values to the add-on's kube-system workload: a replicaCount in configurationValues becomes the kube-system Deployment's spec.replicas and converges to that many Running+Ready pods, UpdateAddon with a new value moves spec.replicas, and DeleteAddon removes the Deployment. DescribeAddon reports status ACTIVE once applied, and DescribeAddonVersions must list the add-on for the cluster's Kubernetes version (recorded behavior for the data-plane effect; the API shapes are modeled).
Emulator: no part of that is ever observed — the check is killed at its 60 s budget (`the check timed out: its process outlived its 60s budget and was killed`) before any configurationValues effect can be read back. The emulator never produces a settled cluster+nodegroup+add-on from which the kube-system Deployment can be read.
Why: a client that configures an add-on via configurationValues (the documented way to size CoreDNS, metrics-server, VPC CNI) gets an API that accepts the value and a cluster where it has no effect, and no way to tell when the add-on is applied.
Fix: the EKS add-on handlers (CreateAddon/UpdateAddon/DeleteAddon) and the served cluster's Kubernetes state — the add-on's configurationValues must be rendered into the kube-system Deployment the served API exposes, and the add-on/cluster/nodegroup state machines must settle inside a client session.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

=== Cause 2 of 5: the API server does not reject a HorizontalPodAutoscaler with minReplicas above maxReplicas ===
AWS: recorded behavior only (Kubernetes data plane served by the EKS cluster endpoint). `kubectl apply` of an autoscaling/v2 HorizontalPodAutoscaler whose spec.minReplicas exceeds spec.maxReplicas is refused by the API server with a non-zero exit and a validation error whose fixed text reads `... is invalid:` and names the field `spec.maxReplicas`; the variable parts are the object kind/name and the two bound values from the manifest. Nothing is stored: a subsequent GET of that HPA name answers `not found`. The corrected manifest is accepted and a live HPA controller writes status.currentReplicas back.
Emulator: never answered — `Check timed out after 60.0s`. Neither the rejection, the absence-of-effect read, nor the positive control is ever observed.
Why: a client validating autoscaling manifests sees no validation at all, so an HPA with no reachable replica range is silently taken on and never reconciled.
Fix: the served Kubernetes API's HorizontalPodAutoscaler admission/validation path, plus whatever in the cluster-activation path prevents the fixture reaching a Ready node inside a session.
Traces: eks.hpa-min-replicas-above-max-replicas-rejected.

=== Cause 3 of 5: no HPA controller scales a workload out under CPU load and back in when it stops ===
AWS: recorded behavior only. With metrics-server installed, `kubectl top pod` reports per-pod CPU in millicores, the HPA reports status.currentMetrics[].resource(cpu).current.averageUtilization, and a target burning well above its target utilization is scaled out toward maxReplicas; when the load stops, replicas converge back to minReplicas.
Emulator: never answered — `Check timed out after 60.0s`. No metrics reading and no replica change is ever observed.
Why: an autoscaling customer gets a cluster where HPA objects exist but never act, so capacity never follows load in either direction.
Fix: the served cluster's metrics pipeline (metrics-server add-on readings behind `kubectl top`) and the HPA controller that must write status and adjust the Deployment's replica count.
Traces: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops.

=== Cause 4 of 5: an HPA over a target with no CPU request does not report ScalingActive=False / FailedGetResourceMetric ===
AWS: recorded behavior only. An HPA whose Deployment declares no `requests.cpu` cannot compute utilization: the HPA reports condition type ScalingActive with status False and reason exactly `FailedGetResourceMetric`, and its replica count stays unchanged, while an identical Deployment WITH a CPU request under the same load is seen scaling out. The fixed text is the reason token `FailedGetResourceMetric`; the variable parts are the object names.
Emulator: never answered — `Check timed out after 60.0s`; no HPA condition is ever served.
Why: a client cannot tell a blocked autoscaler from a working one — the diagnostic condition AWS surfaces for a missing resource request is absent.
Fix: the HPA controller's status/conditions writer in the served Kubernetes API.
Traces: eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling.

=== Cause 5 of 5: certificate-authority Updates never settle, so the DeleteCertificateAuthority positive control reaches no verdict ===
AWS: Smithy models CreateCertificateAuthority (POST /clusters/{clusterName}/certificate-authorities) and DeleteCertificateAuthority (DELETE /clusters/{clusterName}/certificate-authorities/{certificateAuthorityId}), both returning an `update` plus a `certificateAuthority` summary, with ResourceInUseException (409) and ResourceNotFoundException (404) among their errors. A CertificateAuthorityUpdate progresses and DescribeUpdate (GET /clusters/{name}/updates/{updateId}) eventually reports status Successful or Failed; after a successful delete the CA leaves ListCertificateAuthorities and DescribeCertificateAuthority answers ResourceNotFoundException (404).
Emulator: the IN_USE refusal arm passes, but the flow then stalls: the check reaches its DescribeUpdate poll with no session time left and fails `AssertionError: condition not met within 0.0s; last observed=None` — the create-cluster-to-ACTIVE and create-CA prefix has consumed the whole client session, so the successor CA's update is never seen to settle and the delete arm is never exercised. (Related open issue 20261029T175608Z-eks-3-net-new-root-causes-startinsightsrefresh-response.md describes asynchronous EKS state that never settles, but does not carry this check's replay key.)
Why: a client that appends and then removes a signer cannot observe the update complete, so it can never safely rotate a cluster CA.
Fix: the EKS Update state machine for CertificateAuthorityUpdate (DescribeUpdate must advance to Successful) and the cluster-activation path whose latency consumes the caller's session.
Traces: eks.delete-certificate-authority-in-use-blocked.

## Evidence
Expected vs actual, per cause:

1. eks.addon-configuration-values-reach-the-in-cluster-workload — Expected: CreateAddon with configurationValues sets the kube-system Deployment's spec.replicas, UpdateAddon moves it, DeleteAddon removes it. Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` (no verdict).

2. eks.hpa-min-replicas-above-max-replicas-rejected — Expected: `kubectl apply` returns non-zero with stderr containing `is invalid` and `spec.maxReplicas`, and a GET of the rejected HPA says `not found`; the corrected HPA gets status.currentReplicas == 1. Actual: `Error: Check timed out after 60.0s`.

3. eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops — Expected: `kubectl top pod` reports millicores, HPA status.currentMetrics shows CPU averageUtilization above the 60% target, replicas rise toward maxReplicas=4 and return to minReplicas=1 when the burn marker is removed. Actual: `Error: Check timed out after 60.0s`.

4. eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling — Expected: condition ScalingActive=False with reason exactly `FailedGetResourceMetric` and an unchanged replica count, beside a CPU-request control that does scale. Actual: `Error: Check timed out after 60.0s`.

5. eks.delete-certificate-authority-in-use-blocked — Expected: after CreateCertificateAuthority, DescribeUpdate on the returned update id reaches Successful/Failed, DeleteCertificateAuthority on the NOT_USED successor succeeds, the id leaves ListCertificateAuthorities and DescribeCertificateAuthority answers ResourceNotFoundException. Actual: `AssertionError: condition not met within 0.0s; last observed=None` at the DescribeUpdate poll — the session budget was already spent by the cluster-activation prefix, so the update settlement and the delete arm were never observed.

## Steps to Reproduce
1. Build and boot the emulator and replay the behavioral suite.
2. Replay these five checks: eks.addon-configuration-values-reach-the-in-cluster-workload, eks.hpa-min-replicas-above-max-replicas-rejected, eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops, eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling, eks.delete-certificate-authority-in-use-blocked.
3. By hand for causes 1-4: bring up an EKS cluster plus a managed node group, install the metrics-server add-on with configurationValues containing a replicaCount, build a kubeconfig from DescribeCluster, and (a) read the kube-system Deployment's spec.replicas, (b) `kubectl apply` an autoscaling/v2 HPA with minReplicas=4/maxReplicas=1, (c) drive CPU load into a requests.cpu workload and watch replicas, (d) apply an HPA over a Deployment with no requests.cpu and read its conditions.
4. By hand for cause 5: on an ACTIVE cluster call CreateCertificateAuthority, poll DescribeUpdate on the returned update id, then DeleteCertificateAuthority for the NOT_USED successor and poll its update.
