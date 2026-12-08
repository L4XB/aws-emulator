Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached
Issue-Key: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached|run#21|Timeout|_call_with_retry(lambda: ec2.stop_instances(InstanceIds=[starved]))
Issue-Commit: a9bef1cf542db1971a477afe2172cabba9e1356a

# ec2__ssm: the SSM-core-policy inventory scenario reaches no verdict — the launched managed-node estate never answers within the check's budget

> _Note: this issue was identified against the code base at commit `a9bef1cf542db1971a477afe2172cabba9e1356a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceInformation

## Description
Cause 1 of 1: the EC2+SSM estate this scenario builds never progresses far enough for any assertion to be evaluated — the check is killed at its 60 s budget with no step verdict, so the whole 'a node whose profile role lacks AmazonSSMManagedInstanceCore stays out of the inventory until the policy is attached' behavior is unobservable on the emulator.
AWS: recorded behavior only (the scenario is an end-to-end flow, not one modelled call). On AWS the flow runs to a verdict: GetServiceSetting('/ssm/managed-instance/default-ec2-instance-management-role') answers with Default Host Management Configuration off; GetParameter('/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2') resolves an ami- id; two instances launch, one with an instance profile whose role carries arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore and one whose role carries no policy; DescribeInstanceInformation reports PingStatus 'Online' for the privileged host and lists NO row for the under-privileged host for the whole absence window; after AttachRolePolicy of the core policy and a stop/start power cycle, the same host registers and DescribeInstanceInformation reports it Online.
Emulator: the replay produces only 'Check timed out after 60.0s' — no refusal, no mismatched value, nothing settles inside the budget. The first unbounded wait in the flow is the poll for the privileged host's PingStatus to become 'Online' (the check allows 600 s for it), so the estate is still short of its very first observable milestone when the budget expires; everything after it (the absence window on the starved host, the attach-and-reboot repair leg) is never reached.
Why: a client cannot tell from this emulator whether SSM managed-node registration depends on the instance role at all — neither the negative (an unprivileged host must not appear in DescribeInstanceInformation) nor the repair (attaching the core policy registers the same host) can be exercised, and any workflow that waits for a node to come Online hangs instead of failing.
Fix: the EC2 RunInstances -> SSM managed-node registration path (the agent-registration/ping bookkeeping behind DescribeInstanceInformation) and whichever leg of this flow consumes the budget; the fixer should re-replay the named check to see which call stalls. Several open issues report the same estate failing for other scenarios and may share the root cause but do NOT cover this check: 20261115T003554Z-ec2-ssm-ssm-managed-nodes-execute-nothing-invocations-end-failed.md, 20261103T200742Z-ec2-ssm-cloudformation-deployed-ec2-ssm-estates-are-unusable-instance.md, 20261129T132721Z-ec2-ssm-ssm-getparameter-does-not-serve-the.md (this check reads an /aws/service public parameter for its AMI) and 20261129T102142Z-ec2-iam-s3-ssm-the-ec2-guest-image.md.
Traces: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached.

## Evidence
Check ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached:
  Error: Check timed out after 60.0s
No assertion in the check was reached: the flow's first blocking milestone is _wait_online() polling DescribeInstanceInformation(Filters=[{Key: 'InstanceIds', Values: [<privileged instance>]}]) for PingStatus == 'Online' (budget 600 s in the check), and the absence window on the under-privileged host plus the AttachRolePolicy + stop/start repair leg follow it. Expected on AWS: the privileged host reports Online, the starved host is absent from the inventory for the whole 60 s absence window, and after the core policy is attached and the host power-cycled it reports Online.

## Steps to Reproduce
1. GetServiceSetting(SettingId='/ssm/managed-instance/default-ec2-instance-management-role') and confirm SettingValue is '$None'.
2. Create a VPC/public subnet/egress-only security group; create two instance profiles — one whose role has AmazonSSMManagedInstanceCore attached, one whose role has no policy.
3. GetParameter('/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2') and RunInstances t3.micro once per profile.
4. Poll DescribeInstanceInformation for the privileged instance until PingStatus == 'Online' (AWS reaches it; the emulator does not within the budget).
5. For 60 s, assert DescribeInstanceInformation lists no row for the under-privileged instance while the privileged one stays listed.
6. AttachRolePolicy(AmazonSSMManagedInstanceCore) on the weak role, StopInstances + StartInstances the under-privileged host, then poll DescribeInstanceInformation until it reports that instance Online.
