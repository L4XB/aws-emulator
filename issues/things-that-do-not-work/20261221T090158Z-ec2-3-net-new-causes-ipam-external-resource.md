Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ipam-verification-token-not-after-is-14-days-after-creation ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ipam-verification-token-not-after-is-14-days-after-creation|run#13|AssertionError|assert before + _LIFETIME - _SLACK <= expiry <= after + _LIFETIME + _SLACK, (
Issue-Key: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic|_poll#5|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# ec2: 3 net-new causes — IPAM external-resource verification token expires 7 days after creation instead of 14, and two EC2 flows never settle within the check budget

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIpamExternalResourceVerificationToken

## Description
Three distinct root causes in the EC2 emulator, all grounded in failing behavioural checks the suite lists under `### ec2`. A fixer must close all three before submitting.

Cause 1 of 3: CreateIpamExternalResourceVerificationToken mints a token whose NotAfter is 7 days after creation, not 14.
AWS: Smithy: `CreateIpamExternalResourceVerificationToken` returns `IpamExternalResourceVerificationToken`, whose `NotAfter` member is documented only as "Token expiration" (no range or duration in the model), so the lifetime is runtime behavior; AWS issues the token with a fixed validity of 14 days from creation — NotAfter == the token's creation instant + 14 days (recorded behavior only; the check allows 10 minutes of slack for clock skew). NotAfter is a timestamp, not a per-run id: the requirement is the *interval* between the create call and NotAfter, not any particular date.
Emulator: answers a NotAfter exactly 7 days after creation. In the replay the token was created between 2026-12-21T08:28:49.672910+00:00 and 2026-12-21T08:28:49.680045+00:00 and came back with NotAfter 2026-12-28T08:28:49.678340+00:00 — half the documented lifetime. (The dates are per-run values; the defect is the 7-day offset.)
Why: a client that reads NotAfter to schedule re-verification of an externally-advertised resource (BYOIP/BYOASN verification flows) plans its renewal a week early, and a test that asserts the published 14-day validity fails against an emulator that is otherwise accepted as AWS-equivalent.
Fix: the CreateIpamExternalResourceVerificationToken handler (and the state it writes the token record into) — compute NotAfter as creation + 14 days.
Traces: ec2.ipam-verification-token-not-after-is-14-days-after-creation.

Cause 2 of 3: the overlapping-CIDR VPC-peering flow never settles.
AWS: recorded behavior only — a CreateVpcPeeringConnection between two VPCs that deliberately share a CIDR (10.65.0.0/16 on both sides) is accepted and then driven to `failed` with the status message "Failed due to incorrect VPC-ID, Account ID, overlapping CIDR range, or VPC Encryption Control posture", and no traffic ever crosses it, while a disjoint third VPC is the positive control. Every call in the flow is a create/describe/launch AWS answers promptly, and sibling peering checks of this family complete inside the same budget.
Emulator: the check never reaches an assertion — its process outlived the 60 s budget and was killed (`Error: Check timed out after 60.0s`), so some call or state transition in the flow (the peering reaching a terminal `failed` state, or the guest/data-plane step behind it) never returns or never converges. Hypothesis: the peering request with overlapping CIDRs is left in `pending-acceptance`/`initiating-request` forever instead of being settled at `failed`, so the poll waiting for a terminal state never finishes.
Why: a client that creates a peering AWS would reject hangs instead of receiving the failed state and its reason, and never learns the request will not carry traffic.
Fix: the CreateVpcPeeringConnection handler and the peering state machine that must drive an overlapping-CIDR request to `failed` with that status message; identify the non-settling call from the hang.
Traces: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic. Related open issues 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md and 20261212T075923Z-ec2-2-net-new-causes-an-accepted-spot.md own sibling dpeer checks but do not carry this check's replay key.

Cause 3 of 3: the m8i-flex.2xlarge ENA-queue refusal flow never settles.
AWS: recorded behavior only — the same per-interface EnaQueueCount ceiling flow as the rest of this family, on instance type m8i-flex.2xlarge; AWS refuses a count one above the type's published per-interface maximum with HTTP 400 `InvalidParameterValue` and answers every describe/launch/dry-run in the flow promptly. Sibling checks of this family complete inside the same budget.
Emulator: the check never reaches an assertion — `Error: the check timed out: its process outlived its 60s budget and was killed`. Hypothesis: m8i-flex.2xlarge is not resolvable in the emulator's instance-type catalog (or the AL2023 `resolve:ssm:` image lookup behind it does not answer), so a poll in the launch path never converges.
Why: a client exercising this instance type hangs instead of getting either a launch or a refusal.
Fix: whichever EC2 handler in the m8i-flex.2xlarge describe/launch path does not settle — identify it from the hang and make it answer or refuse.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected. NOTE for the fixer: the open issue 20261221T061940Z-ec2-4-net-new-causes-invalidparameterdependency-message-brackets.md already describes this same hang as its Cause 3 and lists this check id in its Issue-Trace-Ids, but the suite did not bind this check's replay key to it (a timed-out check produces no assertion key), so the replay report left it unowned. Close it once in whichever of the two issues is worked first.

## Evidence
Cause 1 — ec2.ipam-verification-token-not-after-is-14-days-after-creation:
  AssertionError: NotAfter 2026-12-28T08:28:49.678340+00:00 is not 14 days after the token was created between 2026-12-21T08:28:49.672910+00:00 and 2026-12-21T08:28:49.680045+00:00
  expected: NotAfter in [create + 14d - 10min, create + 14d + 10min]
  got:      NotAfter == create + 7d

Cause 2 — ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic:
  'Error: Check timed out after 60.0s' (no assertion reached)
  expected terminal peering status message: 'Failed due to incorrect VPC-ID, Account ID, overlapping CIDR range, or VPC Encryption Control posture'

Cause 3 — ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected:
  'Error: the check timed out: its process outlived its 60s budget and was killed' (no assertion reached)

## Steps to Reproduce
Replay the behavioral suite and re-run the three check ids in trace_ids.

Cause 1: CreateIpam, then CreateIpamExternalResourceVerificationToken(IpamId=<ipam>); read `IpamExternalResourceVerificationToken.NotAfter` and compare it with the wall-clock instant of the create call — expect creation + 14 days, observe creation + 7 days.

Cause 2: create two VPCs with the identical CIDR 10.65.0.0/16 plus a disjoint third VPC, call CreateVpcPeeringConnection between the two overlapping VPCs and poll DescribeVpcPeeringConnections for a terminal status; the poll never reaches one and the check is killed at 60 s.

Cause 3: run the m8i-flex.2xlarge variant of the ENA-queue per-interface-maximum flow (RunInstances with DryRun and an EnaQueueCount one above the published per-interface maximum) and observe that it never completes within the 60 s budget.
