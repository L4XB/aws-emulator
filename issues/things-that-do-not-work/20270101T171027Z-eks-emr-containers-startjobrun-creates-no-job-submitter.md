Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod
Issue-Key: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod|run#56|AssertionError|assert len(pods) == 1, (
Issue-Finder-Service: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# eks__emr-containers: StartJobRun creates no job submitter pod in the virtual cluster's namespace and drives the run straight to COMPLETED, so emr-job-submitter classification properties never reach the cluster

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Cause 1 of 1: a job run admitted to a virtual cluster never materialises a job submitter pod, and the run reaches its terminal state without one ever existing.
AWS: Smithy (com.amazonaws.emrcontainers#AwsChicagoWebService): StartJobRun POST /virtualclusters/{virtualClusterId}/jobruns accepts configurationOverrides (ConfigurationOverrides, carrying applicationConfiguration) and returns the job-run id; DescribeJobRun GET /virtualclusters/{virtualClusterId}/jobruns/{id} reports JobRun.state over the JobRunState enum [PENDING, SUBMITTED, RUNNING, FAILED, CANCELLED, CANCEL_PENDING, COMPLETED]. Beyond the model (AWS documents this, the recording confirms it): EMR on EKS executes a job run by creating a job submitter pod — a pod carrying a 'job-runner' container — in the virtual cluster's Kubernetes namespace, scheduled onto a node of the backing EKS cluster (spec.nodeName set), and the 'emr-job-submitter' applicationConfiguration classification shapes that pod: jobsubmitter.label.<key>=<value> becomes a pod label, jobsubmitter.node.selector.<label>=<value> becomes an entry of spec.nodeSelector and the pod is placed on a node actually carrying those labels (e.g. topology.kubernetes.io/zone and node.kubernetes.io/instance-type), and jobsubmitter.logging.request.memory becomes the memory request of the submitter's logging container (the container beside job-runner). The pod exists for the life of the run, so a caller that polls the namespace while the run is non-terminal observes exactly one such scheduled pod.
Emulator: listing /api/v1/namespaces/default/pods through the EKS cluster endpoint returns no pod with a 'job-runner' container at any point — the list is empty for the whole polling budget — and the job run meanwhile advances all the way to 'COMPLETED'. The Kubernetes data plane answers (the same check already listed /api/v1/nodes and read a node's labels successfully), so this is not an unreachable cluster endpoint: the submitter pod is simply never created, and therefore none of the emr-job-submitter properties (pod label, node selectors, logging-container memory request) are applied anywhere. The classification is accepted silently and dropped silently; the run reports success for work with no observable execution in the cluster.
Why: a client that submits a job run and then inspects it in the cluster — the documented and only way to see the submitter's placement, its labels and its logging sidecar — finds nothing, while the control plane claims the run COMPLETED. Pod-level customisation through emr-job-submitter (pinning the submitter to a zone/instance type, labelling it for selectors and policy, sizing its logging container) is unverifiable and cannot be relied on, and a job whose submitter could never have been scheduled is reported as having succeeded.
Note on a neighbouring issue: the open 20261231T130132Z-eks-emr-containers-startjobrun-reports-the-job-run.md describes the absent submitter pod while the run sat in 'RUNNING'; the replay report does not mark this check as owned by it, because the check now fails at a different assertion — the run no longer stays RUNNING, it races to 'COMPLETED' with the pod list still empty, which is an additional divergence (a terminal COMPLETED for a run whose submitter pod never existed) on top of the missing pod. A fixer may close both together, but this check's current key is not on that issue.
Fix: the in-cluster side of the StartJobRun handler in the emr-containers service crate — the component that materialises the job submitter pod into the virtual cluster's Kubernetes namespace and applies the emr-job-submitter classification properties to it — together with the pod state the EKS data plane serves from /api/v1/namespaces/<ns>/pods, and the job-run lifecycle that must not report a terminal COMPLETED for a run whose submitter pod was never scheduled.
Traces: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the booted emulator. eks__emr-containers 3/4, this check [mismatch].

[mismatch] eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod
  check source, line 483:
    assert len(pods) == 1, (
        f"expected one scheduled job submitter pod, found {len(pods)} with the job run {state!r}: "
        f"{[p['metadata']['name'] for p in pods]!r}")
  AssertionError: expected one scheduled job submitter pod, found 0 with the job run 'COMPLETED': []

  The polled value is (DescribeJobRun jobRun.state, the pods in namespace 'default' that have a container named 'job-runner' and a non-empty spec.nodeName), read from
  GET /api/v1/namespaces/default/pods through the cluster's Kubernetes endpoint with an EKS bearer token.
  request: StartJobRun(virtualClusterId=<vc>, releaseLabel='emr-6.15.0-latest', jobDriver.sparkSubmitJobDriver=SparkPi,
           configurationOverrides.applicationConfiguration=[{classification: 'emr-job-submitter', properties: {
             'jobsubmitter.label.<key>': '<value>',
             'jobsubmitter.node.selector.topology.kubernetes.io/zone': '<the Ready node's zone>',
             'jobsubmitter.node.selector.node.kubernetes.io/instance-type': 'm5.xlarge',
             'jobsubmitter.logging.request.memory': '300Mi'}}],
           configurationOverrides.monitoringConfiguration={persistentAppUI: 'DISABLED', cloudWatchMonitoringConfiguration: {...}})
  expected: exactly one pod with a 'job-runner' container and spec.nodeName set, carrying the requested label key=value, with spec.nodeSelector containing topology.kubernetes.io/zone=<that zone> and node.kubernetes.io/instance-type=m5.xlarge, running on a node labelled with both, and exactly one non-job-runner container requesting memory '300Mi'.
  actual:   the pod list is empty ([]) for the whole polling budget, while DescribeJobRun reports state 'COMPLETED'.
  (The cluster/virtual-cluster/job ids, the concrete zone and the generated label value are per-run values, not requirements; the requirement is that a job run has one scheduled submitter pod shaped by the classification, and that the run is not reported terminal-successful without one.)
  Positive control within the same check: the EKS Kubernetes API answered GET /api/v1/nodes and returned a Ready node carrying topology.kubernetes.io/zone and node.kubernetes.io/instance-type=m5.xlarge, so the data plane is reachable and serving.

Model evidence (services/service-com-amazonaws-emrcontainers-awschicagowebservice/smithy-model/com-amazonaws-emrcontainers-awschicagowebservice.json):
  StartJobRun: POST /virtualclusters/{virtualClusterId}/jobruns, input members include configurationOverrides -> ConfigurationOverrides; errors {InternalServerException 500, ResourceNotFoundException 400, ValidationException 400}.
  DescribeJobRun: GET /virtualclusters/{virtualClusterId}/jobruns/{id} -> JobRun; JobRun.state -> JobRunState enum [PENDING, SUBMITTED, RUNNING, FAILED, CANCELLED, CANCEL_PENDING, COMPLETED].

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Create an EKS cluster with a managed node group of m5.xlarge instances; wait for the cluster ACTIVE, the node group ACTIVE and a Ready node, and note that node's topology.kubernetes.io/zone label.
3. Register an IAM OIDC provider for the cluster issuer and create an EMR job execution role trusting it.
4. emr-containers:CreateVirtualCluster over the cluster's 'default' namespace.
5. StartJobRun(virtualClusterId, clientToken, executionRoleArn, releaseLabel='emr-6.15.0-latest', jobDriver.sparkSubmitJobDriver = SparkPi, configurationOverrides.applicationConfiguration = [{classification: 'emr-job-submitter', properties: {'jobsubmitter.label.<key>': '<value>', 'jobsubmitter.node.selector.topology.kubernetes.io/zone': '<that zone>', 'jobsubmitter.node.selector.node.kubernetes.io/instance-type': 'm5.xlarge', 'jobsubmitter.logging.request.memory': '300Mi'}}]).
6. While polling DescribeJobRun, GET /api/v1/namespaces/default/pods through the cluster endpoint with an EKS bearer token and select pods that have a 'job-runner' container and a non-empty spec.nodeName. Expected exactly one such pod, labelled and node-selected as requested and with a single non-job-runner container requesting 300Mi; observed none, while the run reaches 'COMPLETED'.
7. Re-replay eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod to confirm the fix.
