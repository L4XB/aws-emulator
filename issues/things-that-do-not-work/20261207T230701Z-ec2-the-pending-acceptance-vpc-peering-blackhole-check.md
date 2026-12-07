Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted|<lambda>#6|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Commit: dba3df56ff8e11733abf24111e2349f44d8bc6cf

# ec2: the pending-acceptance VPC peering blackhole check reaches no verdict — a launched guest never becomes an Online SSM managed node, so the check is killed at the 60 s budget before its first observation

> _Note: this issue was identified against the code base at commit `dba3df56ff8e11733abf24111e2349f44d8bc6cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Cause 1 of 1: a guest launched with an SSM-capable AMI, an instance profile carrying AmazonSSMManagedInstanceCore and an internet-gateway route never registers as a managed node, so every in-guest observation of VPC routing is unreachable and the check is killed by the suite's 60 s budget with no assertion graded.

AWS: recorded behavior only for the registration itself (ssm:DescribeInstanceInformation reports the instance with PingStatus 'Online' within minutes of boot, after which SendCommand with AWS-RunShellScript executes in the guest and its invocation ends 'Success' with the command's stdout). The behavior the check then grades is EC2's: a route whose target is a VPC peering connection in pending-acceptance state is created with State 'blackhole' and DROPS TCP in both directions (curl exits 28, operation timeout, not 7, connection refused); accepting the peering moves the same routes to State 'active' and they then carry traffic between the two VPCs' fixed private addresses; deleting the peering reverts both routes to 'blackhole' and traffic stops again.

Emulator: the check never reaches the peering at all. Its fixture barrier — poll ssm:DescribeInstanceInformation until PingStatus == 'Online' for both sides, then prove each guest answers its own nonce on 127.0.0.1:8080 — never passes, and the check is killed with "Check timed out after 60.0s". Nothing about blackhole vs active routing is observed, so the emulator's answer there is unknown rather than correct.

Why: a client cannot validate VPC peering at all against this emulator. The control-plane route State it reads may look right while packets are not actually gated by it, and the standard way to confirm reachability — run a command in the guest through Systems Manager — returns nothing, so a peering misconfiguration is indistinguishable from a working one.

Fix: the instance boot path and its SSM managed-node registration (the agent's reachability to the ssm/ssmmessages/ec2messages endpoints and the instance-information state DescribeInstanceInformation reads), plus the in-guest command execution SendCommand drives; and, once the barrier passes, the VPC route-table state that must mark a route to a pending-acceptance peering 'blackhole' and drop its packets. Open issue 20261111T133150Z-ec2-4-net-new-causes-resources-leak-across.md describes the same never-Online symptom as its Cause 4 and lists this check, but under a different replay key (a _poll TimeoutError on the agent-Online wait); the check now dies at the suite budget instead, so this key is not carried by it.

Traces: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted.

## Evidence
Actual: "Error: Check timed out after 60.0s" — the check is killed with no response or assertion recorded.
The waits it is killed inside, in order: ssm:DescribeInstanceInformation polled for PingStatus 'Online' for side a and side b (timeout 600 s, interval 2 s, described as "the SSM agent on side <k> (<instance-id>) coming Online over its own internet gateway <igw-id>"), then a 420 s poll that each side's own listener answers 127.0.0.1:8080 with its nonce. Steps before that did pass: ssm:GetParameter for /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64, the two VPCs (10.63.0.0/16 and 10.64.0.0/16), subnets, internet gateways, security groups, the instance role and both RunInstances with pinned private addresses 10.63.1.10 and 10.64.1.10.
Expected once the barrier passes: CreateRoute to a pending-acceptance peering yields a route with State 'blackhole'; an in-guest curl across it exits 28 (operation timeout) in both directions; AcceptVpcPeeringConnection moves both routes to State 'active' and each side then retrieves the other's nonce; DeleteVpcPeeringConnection returns them to 'blackhole' and the curl exits 28 again. (The generated instance/VPC/igw ids are per-run values.)

## Steps to Reproduce
Replay the behavioral suite and re-run ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted. Individually:
1. Build two VPCs (10.63.0.0/16, 10.64.0.0/16) each with a /24 subnet in one zone, an internet gateway and default route, a security group allowing TCP 8080 from the peer CIDR, and an instance profile with AmazonSSMManagedInstanceCore.
2. RunInstances one t3.micro per side from the AL2023 AMI resolved through ssm:GetParameter, pinning PrivateIpAddress 10.63.1.10 and 10.64.1.10.
3. Poll ssm:DescribeInstanceInformation until both report PingStatus 'Online' — this is where the emulator stalls — then ssm:SendCommand AWS-RunShellScript to start a listener on 8080 and confirm each host answers its own nonce on 127.0.0.1.
4. CreateVpcPeeringConnection (do NOT accept it) and CreateRoute on both sides targeting it: DescribeRouteTables must report State 'blackhole', and an in-guest curl to the peer address must exit 28. Accept the peering: both routes go 'active' and the curl returns the peer's nonce. Delete the peering: both routes return to 'blackhole' and the curl exits 28.
