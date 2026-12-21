Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# ec2__eks: the auto-mode CreateCluster refusal for a nonexistent node role never settles

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS auto-mode CreateCluster flow whose nodeRoleArn names a role that does not exist never reaches its refusal.
AWS: recorded behavior only — EKS answers a CreateCluster whose auto-mode `computeConfig.nodeRoleArn` names a nonexistent IAM role with a prompt client refusal (no cluster is created and no EC2 network interfaces are placed), and the surrounding VPC/subnet/role setup calls are answered immediately. The sibling auto-mode and create-cluster checks in this service complete inside the same budget.
Emulator: the check never reaches an assertion — `Error: the check timed out: its process outlived its 60s budget and was killed` — so a call or a poll in the flow never returns or never converges (the cluster neither becomes ACTIVE nor FAILED, or a setup/teardown wait never settles) instead of the request being refused up front. Hypothesis: the request is accepted and left in CREATING forever rather than validated against the named role.
Why: a client that mistypes the auto-mode node role hangs instead of receiving the refusal, and it cannot tell whether a cluster was created; worse, the resources it believes were never created may have to be reaped by hand.
Fix: the EKS CreateCluster handler's validation of `computeConfig.nodeRoleArn` (refuse unknown roles before any state is written) and whichever cluster-status transition in that path does not settle.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected. The open issues 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md and 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md own neighbouring CreateCluster checks but do not carry this check's replay key.

## Evidence
ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  'Error: the check timed out: its process outlived its 60s budget and was killed' (no assertion reached)
  Expected: CreateCluster with an auto-mode computeConfig.nodeRoleArn naming a nonexistent role is refused promptly and creates nothing.

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids.

1. Build a VPC with two subnets in two zones and a valid cluster role.
2. Call EKS CreateCluster with auto mode enabled and computeConfig.nodeRoleArn set to an ARN for a role that was never created.
3. Expect a prompt client refusal and no cluster/ENIs; observe that the flow never completes within the 60 s budget.
