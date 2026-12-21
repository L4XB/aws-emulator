Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 6579ab4cb30175f9e273edf6361726f1527699b0

# ec2__eks: an Auto Mode CreateCluster naming a node role IAM no longer holds reaches no verdict — the create/describe flow is killed at the client-session budget instead of answering InvalidParameterException

> _Note: this issue was identified against the code base at commit `6579ab4cb30175f9e273edf6361726f1527699b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
One net-new root cause, grounded in the behavioral check the replay report lists under '### ec2__eks' and marks neither ALREADY FILED nor OWNED by an open issue's replay key. It is not a REOPENS: no call here is a refusal of an operation a fixed issue claimed to fix.

Cause 1 of 1: the EKS Auto Mode CreateCluster path never answers inside a client session, so neither its positive control nor its refusal for a non-existent computeConfig.nodeRoleArn is ever graded. Failing check id: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json) models CreateCluster as POST /clusters -> 200 {cluster: Cluster} with name (required, @length 1-100, pattern ^[0-9A-Za-z][A-Za-z0-9\-_]*$), roleArn (required), resourcesVpcConfig (required), accessConfig, computeConfig (ComputeConfigRequest, carrying enabled/nodePools/nodeRoleArn), kubernetesNetworkConfig, storageConfig, bootstrapSelfManagedAddons and tags, with errors ClientException / InvalidParameterException / ResourceLimitExceededException / UnsupportedAvailabilityZoneException (400), ResourceInUseException (409), ServerException (500) and ServiceUnavailableException (503); DescribeCluster is GET /clusters/{name} -> 200 {cluster: Cluster} with ResourceNotFoundException (404). Recorded behavior: an Auto Mode create (computeConfig.enabled true, nodePools ['general-purpose'], a live nodeRoleArn) is accepted, returns cluster.status 'CREATING' and echoes cluster.computeConfig.nodeRoleArn as submitted; the IDENTICAL request whose computeConfig.nodeRoleArn names a role IAM no longer holds is refused with HTTP 400 InvalidParameterException and the message text 'Provided NodeRole does not exist' — that message is entirely fixed text with no variable part — and the refused create leaves no cluster behind, so DescribeCluster for that name answers ResourceNotFoundException whose message is the fixed template 'No cluster found for name: <name>.' with the requested cluster name substituted.
Emulator: nothing in the flow is graded. The replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — no HTTP status, no error code and no message is produced for either the accepted control create or the refusal, and the post-refusal DescribeCluster is never reached. Hypothesis (neither the model nor the recording states where it stalls): the Auto Mode create path, or the describe-until-gone cleanup that follows DeleteCluster, does not settle within a client session, so the call hangs rather than returning.
Why: a client that mistypes or removes the Auto Mode node role gets no refusal and no diagnosis — the request hangs instead of returning InvalidParameterException, so the caller's own timeout fires with no error code to branch on, and it cannot tell a rejected create (which must leave nothing behind) from an accepted one. Validating IAM references at create time is what keeps a client from provisioning a cluster whose nodes can never join.
Fix: the eks crate's CreateCluster handler and its validation — computeConfig.nodeRoleArn must be resolved against IAM and a missing role refused with 400 InvalidParameterException / 'Provided NodeRole does not exist' while persisting no cluster, the accepted Auto Mode create must return promptly with status CREATING and echo computeConfig.nodeRoleArn, DescribeCluster for an absent name must answer ResourceNotFoundException with the 'No cluster found for name: <name>.' message, and DeleteCluster must converge so the cluster leaves DescribeCluster inside a client session. No call on this path may hang.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Cause 1 — [mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — no HTTP status, no error code and no message for the Auto Mode create (neither the accepted control nor the refusal), and the post-refusal DescribeCluster is never issued. Sibling checks under the same services do reach verdicts inside the same budget, so the budget itself is not the limit being hit.
  Expected (AWS): the control CreateCluster (computeConfig {enabled: true, nodePools: ['general-purpose'], nodeRoleArn: <a live ec2.amazonaws.com role>}, accessConfig.authenticationMode API, bootstrapSelfManagedAddons false, two subnets) returns 200 with cluster.status 'CREATING' and cluster.computeConfig.nodeRoleArn equal to the submitted ARN; the identical request naming a node role IAM has deleted returns HTTP 400 InvalidParameterException with the message exactly 'Provided NodeRole does not exist' (all fixed text); and DescribeCluster for the refused name then returns ResourceNotFoundException with message 'No cluster found for name: <name>.' — fixed text with the requested name substituted — proving the refused create persisted nothing.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite; ec2__eks.auto-mode-node-role-that-does-not-exist-rejected is killed at the 60 s process budget with no assertion graded.
2. By hand: create an eks.amazonaws.com cluster role with AmazonEKSClusterPolicy and two ec2.amazonaws.com node roles with AmazonEKSWorkerNodePolicy; delete one of the node roles and confirm iam.GetRole for it answers NoSuchEntity.
3. Call eks.CreateCluster with two subnets in distinct zones, accessConfig {authenticationMode: API}, computeConfig {enabled: true, nodePools: ['general-purpose'], nodeRoleArn: <the live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled true, storageConfig.blockStorage.enabled true, bootstrapSelfManagedAddons false. Expect a prompt 200 with cluster.status 'CREATING' and computeConfig.nodeRoleArn echoed.
4. Repeat the identical request under a new cluster name with computeConfig.nodeRoleArn set to the DELETED role's ARN. Expect HTTP 400 InvalidParameterException with message 'Provided NodeRole does not exist'.
5. Call eks.DescribeCluster for that second name and expect ResourceNotFoundException with message 'No cluster found for name: <name>.'.
6. Call eks.DeleteCluster for the accepted cluster and poll DescribeCluster until it answers ResourceNotFoundException; confirm this converges inside a client session.
7. Re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
