Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.hpa-min-replicas-above-max-replicas-rejected eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling eks.kubectl-applied-deployment-pod-runs-and-serves-its-configmap-through-a-service
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.hpa-min-replicas-above-max-replicas-rejected|_wait_for#9|Timeout|val = fn()
Issue-Key: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops|_wait_for#8|Timeout|val = fn()
Issue-Key: eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling|_wait_for#8|Timeout|val = fn()
Issue-Key: eks.kubectl-applied-deployment-pod-runs-and-serves-its-configmap-through-a-service|_wait_for#48|Timeout|val = fn()
Issue-Commit: 62ff768342d4e177bc6bfdcab6c88b3399d1726a

# eks: the three HorizontalPodAutoscaler flows and the kubectl-applied serving flow still reach no verdict — each is cut off inside a wait, with no assertion evaluated

> _Re-filed from `20261206T050941Z-eks-4-net-new-root-causes-in-the--r3.md` (causes 2 and 3
> of that report), whose causes 1 and 4 are resolved. These four units are UNCHANGED by
> that work: they are kept open here, with their own trace ids and replay keys, so nothing
> unresolved is recorded as working. The sections below are that report's own text for the
> two causes, followed by what has since landed and what is now known about them._

## Operation
DescribeCluster (served cluster Kubernetes API data plane)

## Description

Cause 1 of 2 (cause 2 of the original report): no HorizontalPodAutoscaler flow reaches a
verdict — all three autoscaling/v2 flows are cut off at the replay bound with no assertion
evaluated.
  AWS:      recorded behavior only. Against a real cluster each of these three settles
            promptly: an HPA whose minReplicas exceeds maxReplicas is REFUSED by the
            apiserver's validation (an admission failure naming the field relation) while a
            legal HPA is adopted and reports status.currentReplicas / status.desiredReplicas
            equal to the scale target's live replica count with AbleToScale/ScalingActive
            conditions published; an HPA over a CPU-loaded target scales the target out and
            back in when the load stops; and an HPA whose target declares no
            resources.requests.cpu reports ScalingActive=False with reason
            FailedGetResourceMetric and leaves the replica count unchanged.
  Emulator: all three report exactly `Check timed out after 60.0s` with no comparison made.
  Why:      a client gets no autoscaling of any kind, and gets a hang instead of an error —
            the worst failure mode for an automated caller.
  Traces:   eks.hpa-min-replicas-above-max-replicas-rejected;
            eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops;
            eks.hpa-target-without-a-cpu-request-is-blocked-from-scaling.

Cause 2 of 2 (cause 3 of the original report): the kubectl-applied Deployment + ConfigMap +
Service serving flow never converges — a manifest applied with kubectl never reaches a
serving state within the replay bound.
  AWS:      recorded behavior only. On a real EKS cluster, `kubectl apply` of a ConfigMap, a
            Deployment mounting it and a ClusterIP Service in front of it results in a
            rolled-out Deployment whose pod runs its container command, serves the
            ConfigMap's value over the container port, and is reachable through the
            Service's cluster DNS name; `kubectl rollout status` returns success well inside
            the flow's own 420 s budget.
  Emulator: `Check timed out after 60.0s`, no assertion evaluated. The replay places the
            interrupt inside a kubectl invocation (`_run#51`, `return proc.stdout`), so a
            kubectl command was still running when the bound landed.
  Why:      applying a manifest with kubectl and having the workload serve is the primary
            thing a Kubernetes client does; a hang means a correct manifest is
            indistinguishable from a broken one.
  Traces:   eks.kubectl-applied-deployment-pod-runs-and-serves-its-configmap-through-a-service.

## What has since landed, and what it ruled out

The data-plane work of the original report's causes 1 and 4 landed with these surfaces,
each covered by a test in
`services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/`:

* `watch=true` on a collection — the stream `kubectl rollout status` and `kubectl wait` are
  built on, which this server previously answered with a plain list document, leaving such
  a client re-establishing the watch for ever
  (`src/state/kubernetes_watch.rs`, `tests/all/kubernetes_watch_stream.rs`). That suite
  also drives the sequence `kubectl rollout status` walks — list the one workload by name,
  then watch it — and the Deployment reaches `availableReplicas == spec.replicas` with
  `observedGeneration == metadata.generation` and `Available` true, so the rollout half of
  the kubectl flow converges in process.
* `PATCH` of an object this server replaces, merge and strategic
  (`src/state/kubernetes_patch.rs`).
* the `status` subresource of its objects and the `proxy` subresource of a Service and of a
  pod, the API server's own `healthz`/`livez`/`readyz`, and the
  `apiregistration.k8s.io` registrations
  (`src/state/kubernetes_proxy.rs`, `src/state/kubernetes_api_services.rs`,
  `tests/all/kubernetes_object_subresources.rs`).
* the `metrics.k8s.io/v1beta1` figures the metrics server add-on takes, with the add-on's
  own Deployment becoming available and its aggregated API registered
  (`src/state/kubernetes_metrics.rs`, `tests/all/kubernetes_metrics_api.rs`).

None of them moved these four units: the replay verdict is byte-identical before and after.
So what each flow waits on is still unidentified, and the two things known about it are:

1. the interrupt lands inside a kubectl invocation for two of the four units, and inside a
   polled condition for the other two, and the replay verdict names neither the command nor
   the condition;
2. for `eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops` the measurement itself
   is the obstacle, and it is a PRE-EXISTING design rather than a gap in the surfaces above.
   The cluster's one reading of a container's resource usage is the reservation a RUNNING
   container holds — `src/state/kubernetes_autoscaling.rs` states that rule in its header
   and `tests/all/kubernetes_autoscalers.rs` pins it — so CPU utilisation against the
   request is 100 % for every running container and 0 % for every other one. A load that
   RISES while a generator runs and FALLS when it stops is not a figure any component of
   this emulator observes, so the scale-in half of that flow cannot be reported from what
   the cluster holds. Closing it needs a usage the emulator really observes about a
   container's run (the commands run inside it, the requests its server answered) and a
   measurement rule shared by the autoscaler and the metrics API — a redesign of that
   module, with its tests, rather than a new surface.

## Steps to Reproduce
1. Build and boot the emulator from this checkout. CreateCluster with a valid cluster
   service role and two AZ-distinct eligible subnets; wait ACTIVE; CreateNodegroup and wait
   ACTIVE; build a kubeconfig from cluster.endpoint + cluster.certificateAuthority.data with
   an access entry for the caller — the shared data-plane fixture.
2. Install the metrics-server add-on and wait ACTIVE; (a) POST an autoscaling/v2 HPA with
   minReplicas > maxReplicas -> expect an apiserver validation refusal, and a legal HPA to
   be adopted with status.currentReplicas equal to the target's replica count; (b) drive CPU
   load into the target and expect a scale-out then a scale-in when the load stops; (c)
   target a Deployment declaring no resources.requests.cpu and expect ScalingActive=False /
   FailedGetResourceMetric with the replica count unchanged. Each run is instead interrupted
   at the 60 s replay bound with nothing asserted — replay with per-wait timing and record
   which wait, and which kubectl invocation, the interrupt lands in.
3. `kubectl apply` a ConfigMap + a Deployment mounting it + a ClusterIP Service, then
   `kubectl rollout status` and fetch the served body through the Service -> the flow does
   not settle inside the bound; record which kubectl invocation is in flight when it lands.
4. Re-replay every check id in trace_ids to confirm.
