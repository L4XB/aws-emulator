Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# ecr__eks__logs: the ECR-read-only managed node group still never settles into an observable runnable data plane, so the pull-through-cache pod flow reaches no verdict

> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: a CloudFormation-provisioned EKS cluster plus managed node group whose node role carries AmazonEKSWorkerNodePolicy / AmazonEKS_CNI_Policy / AmazonEC2ContainerRegistryReadOnly never produces an observable runnable data plane, so a pod that pulls its image through an AWS::ECR::PullThroughCacheRule and runs to completion can never be graded. The suite report lists this check under '### ecr__eks__logs' and marks it neither ALREADY FILED nor OWNED.

Relation to what is already filed: a long run of still-open issues describes this same scenario (for example 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261218T143829Z-ecr-eks-logs-the-ecr-read-only-managed-7a36d2.md, 20261219T040353Z-ecr-eks-logs-the-eks-managed-node-group-60e6d5.md and 20261219T054420Z-ecr-eks-logs-an-eks-managed-node-group-b9fa3d.md). None of them carries this replay's key — a timeout yields none — so the report does not mark the check owned and it is filed here rather than left unrun; a fixer should close it together with those. It is not a REOPENS: no call is refused, the flow simply never settles.

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model) models CreateNodegroup POST /clusters/{clusterName}/node-groups with required clusterName/nodegroupName/subnets/nodeRole plus scalingConfig, instanceTypes and amiType, and DescribeNodegroup -> Nodegroup.status over the NodegroupStatus enum (CREATING -> ACTIVE); DescribeCluster -> Cluster.status over ClusterStatus likewise reaches ACTIVE. On AWS, once the stack reaches CREATE_COMPLETE the node group reaches ACTIVE, `aws eks update-kubeconfig --name <cluster>` yields a kubeconfig whose server is Cluster.endpoint and whose CA is Cluster.certificateAuthority.data, `kubectl get nodes -o json` reports at least one node carrying condition {type: "Ready", status: "True"}, and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest pulls through the cache rule — ECR creates the mirrored repository <prefix>/amazonlinux/amazonlinux on first pull, via the ecr:BatchImportUpstreamImage / ecr:CreateRepository actions the node role's inline grant names — and the pod reaches the terminal phase Succeeded. The in-cluster half (node Ready condition, pod phase, `kubectl` observations) is recorded behavior only: no Smithy model covers it.

Emulator: the flow reaches no assertion. The replay verdict is 'the check timed out: its process outlived its 60s budget and was killed'. No node with Ready=True is ever observed and no pod ever reaches a terminal phase, so neither the node group settling into a runnable node nor the pull-through-cache pull can be judged. There is no diverging status code, error code or error message to quote — nothing is answered that is graded; the flow is cut off inside a wait.

Why: a client that provisions a managed node group in order to schedule a workload on it — the whole point of a managed node group — never sees a node join the cluster nor a pod pull its image, so the AmazonEC2ContainerRegistryReadOnly node-role grant and the ECR pull-through cache it feeds are untestable against the emulator, and any CI or IaC flow that waits for a Ready node hangs until its own budget ends.

Fix: the EKS managed-node-group lifecycle handler and the served cluster data plane — the node group's progression to ACTIVE and the Node object it registers in the Kubernetes API the emulator serves, plus the pod-image pull path that resolves an ECR pull-through-cache reference and creates the mirrored repository on first pull — together with the settling time that whole path consumes, which must fit inside a normal client session.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — no Ready node and no terminal pod phase is ever observed; the process is killed before any assertion is evaluated, so the scenario produces no verdict and no status/error to quote.
Expected (AWS): the stack reaches CREATE_COMPLETE; DescribeNodegroup reports status ACTIVE and DescribeCluster reports status ACTIVE; `aws eks update-kubeconfig --name <cluster> --region <region>` succeeds; `kubectl get nodes -o json` returns at least one item whose status.conditions[] contains {type: "Ready", status: "True"}; `kubectl apply` of a restartPolicy=Never Pod whose image is <ecr-proxy-host>/<prefix>/amazonlinux/amazonlinux:latest running `sh -c 'echo pulled-ok'` reaches status.phase == "Succeeded", with the mirrored repository <prefix>/amazonlinux/amazonlinux created on first pull.
The stack under test: AWS::IAM::Role (cluster role, AmazonEKSClusterPolicy), AWS::IAM::Role (node role with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly and an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<prefix>/*), AWS::EKS::Cluster over >=2 subnets in distinct AZs, AWS::EKS::Nodegroup (t3.medium, desired 1) and AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws). Cluster/role/repository names and the registry host are per-run values; the registry host is taken from ecr:GetAuthorizationToken authorizationData[0].proxyEndpoint, never built from the region.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy; observe it is killed at its 60 s budget.
2. By hand: CreateStack with (a) a cluster IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy, (b) a node IAM role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<prefix>/*, (c) an AWS::EKS::Cluster over >=2 subnets in distinct AZs, (d) an AWS::EKS::Nodegroup with Min/Max/Desired 1, t3.medium, AL2023_x86_64_STANDARD, and (e) an AWS::ECR::PullThroughCacheRule with EcrRepositoryPrefix <prefix> and UpstreamRegistryUrl public.ecr.aws.
3. Wait for CREATE_COMPLETE, then DescribeNodegroup and observe whether status ever becomes ACTIVE.
4. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then poll `kubectl --kubeconfig <path> get nodes -o json` for an item with condition Ready=True.
5. Take the registry host from `aws ecr get-authorization-token` authorizationData[0].proxyEndpoint, `kubectl apply` a Pod whose container image is <host>/<prefix>/amazonlinux/amazonlinux:latest with command ["sh","-c","echo pulled-ok"], and poll its status.phase for a terminal value.
6. Observe no Ready node and no terminal pod phase ever appear, and the flow consumes the whole client budget without a verdict.
7. Re-replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy to confirm the fix.
