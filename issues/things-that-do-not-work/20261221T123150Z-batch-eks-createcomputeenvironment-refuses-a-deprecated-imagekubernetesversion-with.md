Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__eks.unsupported-image-kubernetes-version-rejected
Issue-Key: batch__eks.unsupported-image-kubernetes-version-rejected|run#19|AssertionError|assert (code, message) == ("ClientException", expected), (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 84326091a8e57a74999eaf5ae57e716a56bff983

# batch__eks: CreateComputeEnvironment refuses a deprecated imageKubernetesVersion with the "is not supported" sentence instead of Batch's deprecation wording

> _Note: this issue was identified against the code base at commit `84326091a8e57a74999eaf5ae57e716a56bff983`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
Cause 1 of 1: an EKS compute environment whose computeResources.ec2Configuration names a Kubernetes version below the oldest one Batch on EKS supports is refused with the right error code and envelope but the WRONG sentence — the emulator emits the generic "is not supported" clause where Batch emits its deprecation clause with the upgrade link. Failing check id: batch__eks.unsupported-image-kubernetes-version-rejected. This is not a REOPENS: the recorded call is a refusal too, and the fixed issue 20261218T145737Z-batch-client-refusals-are-wrapped-in-an-emulator.md (the 'Error executing request' envelope) is matched correctly here; only the inner sentence diverges. Prior art: the open issue 20261217T004949Z-batch-eks-createcomputeenvironment-validates-nothing-about-its-eksconfiguration.md owns the sibling checks batch__eks.eks-compute-environment-deprecated-kubernetes-version-rejected and ...-unsupported-kubernetes-version-rejected, but the report marks neither ALREADY FILED nor OWNED for this check id, so it is filed here; close it together with that issue if the same code path carries both.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json) models CreateComputeEnvironment as POST /v1/createcomputeenvironment -> 200 {computeEnvironmentName, computeEnvironmentArn} with errors ClientException (client, httpError 400) and ServerException (500); computeResources.ec2Configuration carries imageType and imageKubernetesVersion, and the model states no value list for it, so the refusal text is recorded behavior only. The recording shows HTTP 400 with code `ClientException` and a message whose FIXED text is `Error executing request, Exception : At least one imageKubernetesVersion specified in EC2Configuration is deprecated. Please upgrade to a supported Kubernetes version by referring to the documentation https://docs.aws.amazon.com/eks/latest/userguide/kubernetes-versions.html, RequestId: ` followed by the ONE variable part, the request's own request id (the value in the response's x-amzn-requestid / ResponseMetadata.RequestId for that very call). The refused create persists nothing — the environment name is absent from DescribeComputeEnvironments afterwards — and the identical request naming the cluster's own Kubernetes version is accepted and settles VALID with ec2Configuration echoed back. The class rule, not one run's value: a version at or below Batch's deprecated floor (the check uses 1.20) takes the DEPRECATED sentence; a version Batch simply does not offer takes the 'not supported' sentence. The emulator conflates the two.
Emulator: HTTP 400 `ClientException` with message `Error executing request, Exception : At least one imageKubernetesVersion in EC2Configuration is not supported., RequestId: <request id>` — the wrong clause (it also drops the word 'specified' and the documentation URL AWS appends).
Why: a client that keys on the refusal text — the Batch troubleshooting guide for invalid EKS compute environments tells operators to distinguish 'deprecated, upgrade' from 'not supported' — is told the version is unavailable rather than that its cluster must be upgraded, and the documentation link that tells it which versions to move to is missing. Error-message assertions in CI and operator runbooks break.
Fix: the batch crate's CreateComputeEnvironment handler / its eksConfiguration+ec2Configuration validation — the imageKubernetesVersion check must classify a version at or below the deprecated floor separately from one that is merely not offered and render Batch's deprecation sentence (with the kubernetes-versions.html link) inside the existing 'Error executing request, Exception : ..., RequestId: <id>' envelope, still refusing with ClientException/400 and persisting nothing.
Traces: batch__eks.unsupported-image-kubernetes-version-rejected.

## Evidence
[mismatch] batch__eks.unsupported-image-kubernetes-version-rejected
Actual (emulator): ('ClientException', 'Error executing request, Exception : At least one imageKubernetesVersion in EC2Configuration is not supported., RequestId: <request id>')
Expected (AWS): ('ClientException', 'Error executing request, Exception : At least one imageKubernetesVersion specified in EC2Configuration is deprecated. Please upgrade to a supported Kubernetes version by referring to the documentation https://docs.aws.amazon.com/eks/latest/userguide/kubernetes-versions.html, RequestId: <the same call's request id>')
Fixed text: everything except the trailing request id, which is the only variable part and is taken from the response being returned. The compute-environment name, cluster ARN, namespace and request id in the recording are per-run values and are not requirements.
Assertion that failed: check line 372, `assert (code, message) == ("ClientException", expected)`, reported as: create naming Kubernetes 1.20 answered ('ClientException', 'Error executing request, Exception : At least one imageKubernetesVersion in EC2Configuration is not supported., RequestId: ...').

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite; batch__eks.unsupported-image-kubernetes-version-rejected fails on the refusal sentence.
2. By hand: create an EKS cluster (CONFIG_MAP auth) with two subnets and a security group, plus a node instance profile, then call batch:CreateComputeEnvironment with type=MANAGED, state=ENABLED, eksConfiguration={eksClusterArn:<cluster arn>, kubernetesNamespace:<ns>} and computeResources.ec2Configuration=[{imageType:'EKS_AL2023', imageKubernetesVersion:'1.20'}].
3. Compare the 400 ClientException message with the expected text above; confirm the refused name does not appear in DescribeComputeEnvironments.
4. Repeat with imageKubernetesVersion set to the cluster's own version: it must be accepted and settle VALID with the ec2Configuration echoed back.
5. Re-replay batch__eks.unsupported-image-kubernetes-version-rejected to confirm the fix.
