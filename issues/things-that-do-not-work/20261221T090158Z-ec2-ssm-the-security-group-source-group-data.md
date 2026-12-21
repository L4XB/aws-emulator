Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal
Issue-Key: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal|_poll#5|Timeout|time.sleep(min(interval_s, max(0.0, deadline - time.monotonic())))
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# ec2__ssm: the security-group source-group data-plane flow never settles — the in-guest reachability probes never complete

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the flow that proves a security-group source-group rule admits only member instances — and that a non-member's packet is dropped as a timeout rather than refused — never completes.
AWS: recorded behavior only — two guests are launched in one VPC (10.83.0.0/16, subnet 10.83.1.0/24, server at 10.83.1.10, t3.micro), the server's group admits its own group as source, and SSM RunShellScript probes from a member and a non-member return promptly: the member reaches the listening port 8080, the member's probe to the admitted-but-unlistened port 8081 is refused (connection refused), and the non-member's probe to 8080 times out (silently dropped, not refused). Every SSM SendCommand/GetCommandInvocation in the flow is answered.
Emulator: the check never reaches an assertion — `Error: Check timed out after 60.0s` — so some step never converges: the instances never become managed nodes, a SendCommand invocation never leaves its in-progress state, or the guest probe never returns. No refusal/timeout distinction is ever observed.
Why: a client diagnosing security-group reachability through managed-node commands hangs instead of learning whether traffic was admitted, refused, or dropped — exactly the distinction this surface exists to report.
Fix: the SSM command-invocation path on an EC2 guest (SendCommand/GetCommandInvocation reaching a terminal status) and the EC2 security-group data-plane that must drop a non-member's packet silently while the admitted-but-unlistened port is refused; identify the non-settling call from the hang.
Traces: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal. The open issues 20261111T133150Z-ec2-ssm-4-net-new-causes-guests-never.md and 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md own sibling guest-network checks in this service but do not carry this check's replay key.

## Evidence
ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal:
  'Error: Check timed out after 60.0s' (no assertion reached)
  Expected: member -> 10.83.1.10:8080 connects; member -> :8081 is refused; non-member -> :8080 times out (dropped, not refused).

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids.

1. Create VPC 10.83.0.0/16 with subnet 10.83.1.0/24, launch a t3.micro server at 10.83.1.10 plus a member and a non-member client as SSM managed nodes.
2. Authorize the server's security group to admit its own group as source on ports 8080 and 8081; listen only on 8080.
3. Through SSM SendCommand (AWS-RunShellScript), probe 10.83.1.10:8080 and :8081 from the member and :8080 from the non-member, then read GetCommandInvocation output. Observe that the flow never completes within the 60 s budget.
