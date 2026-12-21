Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# EKS: the auto-mode CreateCluster refusal flow for a nonexistent node role never settles (check killed at its 60s budget)

> _Note: this issue was identified against the code base at commit `0aca573bb0aa42d604fdcec1cccf4b110d6fa462`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS auto-mode cluster flow that must refuse a nonexistent node role never completes.
AWS: recorded behavior only — the check drives CreateCluster with an auto-mode compute configuration whose nodeRoleArn names a role IAM never created, and AWS answers that request (a refusal) promptly; every other call in the flow is a VPC/subnet/role setup call or a DescribeCluster poll. The sibling auto-mode and create-cluster checks in this same service complete inside the same budget, so the flow itself is within it.
Emulator: the check never reaches an assertion at all — its process outlived the 60 s budget and was killed, so one call in the flow either never returns or the state it polls never reaches a terminal value. Hypothesis: a DescribeCluster/cluster-status poll in the auto-mode path never leaves its in-progress status, or the CreateCluster call with an unresolvable nodeRoleArn neither refuses nor completes.
Why: a client calling CreateCluster with an auto-mode compute configuration naming a role that does not exist hangs instead of receiving the refusal, so neither the error path nor any timeout-free client ever recovers; nothing downstream of the call is reachable.
Fix: the EKS CreateCluster handler's auto-mode path — the node-role resolution/validation and whatever cluster-state transition the flow polls; it must either refuse the unknown role or drive the cluster to a terminal status.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  'Error: the check timed out: its process outlived its 60s budget and was killed'

No assertion was reached, so no expected-vs-actual values were produced: the divergence is that the flow never settles, where the recording settles. Every other failing check under `### ec2__eks` in this run produced an assertion inside the same budget (they are grouped under 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md and 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md), so the budget is not the limiting factor for this service.

## Steps to Reproduce
1. Create a VPC with two subnets in different availability zones and the IAM cluster role EKS requires.
2. eks:CreateCluster with an auto-mode compute configuration (computeConfig enabled) whose nodeRoleArn names an IAM role that does not exist in the account.
3. Observe that the call, or the DescribeCluster poll that follows it, never settles: the flow is still running when the 60 s budget expires, instead of being refused for the unknown node role.
