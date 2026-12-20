Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e

# ec2__eks: the Auto Mode CreateCluster prefix never settles, so the nonexistent-nodeRoleArn refusal reaches no verdict (killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an EKS Auto Mode CreateCluster flow never produces an observable outcome inside a client session, so neither the refusal arm nor its control arm is ever answered.

AWS: Smithy (service-com-amazonaws-eks-awswesleyfrontend) models CreateCluster with computeConfig/kubernetesNetworkConfig/storageConfig for Auto Mode and the client errors InvalidParameterException (400), ResourceInUseException (409), ResourceLimitExceededException (400), ClientException (400). An Auto Mode CreateCluster whose computeConfig.nodeRoleArn names a role IAM does not hold is refused synchronously by AWS with InvalidParameterException (400) — the create is validated against IAM before the cluster is recorded, so the caller gets an error from the CreateCluster call itself, not an accepted request that is polled forever. The control arm (a well-formed Auto Mode cluster) is accepted and DescribeCluster reports status CREATING and then ACTIVE within a bounded window; DescribeCluster on a never-created name is ResourceNotFoundException (404). Message rule: the fixed text of the Auto Mode node-role refusal names the offending member and the role, with the role ARN taken from the request and the member path from the model; the recorded sentence's variable parts are the role ARN and the member name, its fixed part the invalid-parameter wording.

Emulator: the check never gets an answer at all. The replayed verdict is `the check timed out: its process outlived its 60s budget and was killed` — the Auto Mode create-and-poll prefix consumes the entire client session, so the assertion under test (the InvalidParameterException for a dead nodeRoleArn, and the proof the cluster was NOT created) is never reached. No refusal, and no settled control cluster, is ever observed.

Why: a client that issues an Auto Mode CreateCluster with a bad node role gets neither a refusal it can act on nor a cluster it can use — it hangs on DescribeCluster forever. Terraform/eksctl/CDK all drive Auto Mode this way (create, then poll to ACTIVE or to an error), so every one of them stalls instead of surfacing the validation error AWS returns immediately.

Fix: the EKS CreateCluster handler's Auto Mode path — its synchronous validation of computeConfig.nodeRoleArn against IAM (refuse with InvalidParameterException before any state is written), and the cluster state machine that must advance a created Auto Mode cluster out of CREATING so DescribeCluster settles.

Related already-open issues describe the same family but none carries this check's replay key (the report does not mark it OWNED or ALREADY FILED): 20261220T071943Z-ec2-eks-the-auto-mode-createcluster-control-arm.md, 20261220T042753Z-ec2-eks-the-auto-mode-dead-node-role-bc7256.md, 20261219T224535Z-ec2-eks-the-auto-mode-dead-node-role.md, 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md. This filing records the still-failing check so it is re-replayed.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Expected (AWS): CreateCluster in Auto Mode naming a nonexistent computeConfig.nodeRoleArn is refused synchronously with HTTP 400 InvalidParameterException naming that member and role, and DescribeCluster on the cluster name then answers 404 ResourceNotFoundException (nothing was created); the well-formed control cluster reaches ACTIVE within a bounded poll.

Actual (emulator): no response arm is ever observed. Suite verdict for ec2__eks.auto-mode-node-role-that-does-not-exist-rejected: `Error: the check timed out: its process outlived its 60s budget and was killed`. The create-and-wait prefix absorbs the whole session; the refusal assertion at the top of run() is never executed.

## Steps to Reproduce
1. Build and boot the emulator and replay the behavioral suite.
2. Replay check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
3. Equivalently, by hand: create an EKS cluster role, then call eks CreateCluster with computeConfig={enabled:true, nodeRoleArn:<an IAM role ARN that does not exist>}, nodePools, and a kubernetesNetworkConfig/storageConfig Auto Mode set.
4. Observe no InvalidParameterException is returned; then poll DescribeCluster on the control Auto Mode cluster and observe it never settles, so the client session expires with no verdict.
