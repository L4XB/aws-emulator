Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.m8a-24xlarge-ena-queue-counts-over-the-published-maxima-rejected ec2.m8a-48xlarge-ena-queue-counts-over-the-published-maxima-rejected ec2.op-contract-revoke-security-group-egress ec2.security-group-default-egress-and-rule-ids ec2.security-group-all-protocols-egress-revoke-ignores-the-port-range ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.m8a-24xlarge-ena-queue-counts-over-the-published-maxima-rejected|run#29|AssertionError|assert over == ("InvalidParameterValue",
Issue-Key: ec2.m8a-48xlarge-ena-queue-counts-over-the-published-maxima-rejected|run#29|AssertionError|assert over == ("InvalidParameterValue",
Issue-Key: ec2.op-contract-revoke-security-group-egress|_error_code#15|AssertionError|raise AssertionError(f"real AWS rejects this call, but it SUCCEEDED and returned {result!r}")
Issue-Key: ec2.security-group-default-egress-and-rule-ids|_error#28|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ec2.security-group-all-protocols-egress-revoke-ignores-the-port-range|_error#5|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# ec2: 3 causes — RunInstances ignores the published m8a ENA queue maxima, RevokeSecurityGroupEgress accepts a revoke of a rule the group does not hold, and the cross-Region by-VPC launch scenario never settles

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances, RevokeSecurityGroupEgress

## Description
Three net-new root causes in the ec2 service, all grounded in failing behavioral checks that no open issue carries the replay key for.

Cause 1 of 3: RunInstances does not validate NetworkInterfaces[].EnaQueueCount against the per-interface maximum the instance type publishes (m8a.24xlarge, m8a.48xlarge).
AWS: Smithy: RunInstances input member NetworkInterfaces -> InstanceNetworkInterfaceSpecification.EnaQueueCount (Integer, "The number of ENA queues to be created with the instance"); DescribeInstanceTypes publishes the limits as NetworkCardInfo.MaximumEnaQueueCountPerInterface and NetworkCardInfo.MaximumEnaQueueCount. The model declares no errors for RunInstances (ec2Query common errors), so the refusal is recorded behavior only: a request whose interface asks for more queues than the card's per-interface maximum is refused 400 InvalidParameterValue with the message "The ENA queue count for an interface on network card <NetworkCardIndex> exceeds the maximum allowed value of <MaximumEnaQueueCountPerInterface>", and a request whose interfaces together ask for more than the card pool is refused 400 InvalidParameterValue with "The sum of ENA queue counts for all interfaces on network card <NetworkCardIndex> exceeds the maximum allowed value of <MaximumEnaQueueCount>". In that wording everything except the card index and the limit is fixed text; the card index and the limit are values taken from the request and from the instance type's published network-card info, never from one recording. AWS applies this parameter validation BEFORE the DryRun short-circuit: the recorded refusal is for a DryRun=true request.
Emulator: DescribeInstanceTypes publishes the maxima correctly (the checks assert (per-interface, pool) == (128, 384) for m8a.24xlarge and (128, 768) for m8a.48xlarge and that assertion passes), but RunInstances with a single interface carrying twice the per-interface maximum (256 queues) answers the DryRun success instead of refusing: ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.').
Why: a client that sizes ENA queues from DescribeInstanceTypes gets no feedback that it asked for an impossible interface — the emulator reports the request as launchable, so capacity-planning and negative-path code that depends on InvalidParameterValue never runs, and the same request on real AWS fails at launch.
Fix: the RunInstances handler's request validation for ENA queue counts (the per-interface and per-network-card checks) in the ec2 service crate, which must run before the DryRun reply is produced.
Traces: ec2.m8a-24xlarge-ena-queue-counts-over-the-published-maxima-rejected, ec2.m8a-48xlarge-ena-queue-counts-over-the-published-maxima-rejected. Related but NOT covering these checks: open issues 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md, 20261217T212524Z-ec2-attachnetworkinterface-never-validates-enaqueuecount-and-describeinstancetypes-omits.md and 20261217T094653Z-ec2-network-interface-attachment-state-and-ena-queue.md (those are about DescribeInstanceTypes output and AttachNetworkInterface/ModifyNetworkInterfaceAttribute; here DescribeInstanceTypes is right and the RunInstances launch path is wrong).

Cause 2 of 3: RevokeSecurityGroupEgress answers success for a revoke of a rule the group does not hold.
AWS: Smithy: RevokeSecurityGroupEgress output carries Return, UnknownIpPermissions and RevokedSecurityGroupRules; the operation models no errors (ec2Query common errors), so the refusal is recorded behavior only: revoking an IpPermissions entry that the group does not hold — a rule already revoked, a rule never authorized, or the implicit allow-all egress rule after it has been revoked — is refused 400 InvalidPermission.NotFound with the message "The specified rule does not exist in this security group." That message is entirely fixed text; it carries no request or state values.
Emulator: the call succeeds. It answers HTTP 200 with Return=true and echoes the requested permission back in UnknownIpPermissions, e.g. {'Return': True, 'UnknownIpPermissions': [{'IpProtocol': 'tcp', 'FromPort': 8443, 'ToPort': 8443, 'IpRanges': [{'CidrIp': '203.0.113.0/24'}], ...}]} for the re-revoke of a tcp/8443 rule, and {'Return': True, 'UnknownIpPermissions': [{'IpProtocol': '-1', 'IpRanges': [{'CidrIp': '0.0.0.0/0'}], ...}]} for the re-revoke of the implicit allow-all egress rule (with and without a port range beside protocol -1).
Why: a client cannot tell a revoke that removed a rule from a revoke that matched nothing — idempotency and reconciliation logic that keys on InvalidPermission.NotFound sees every revoke as effective, and error-handling paths for a stale rule set are never exercised.
Fix: the RevokeSecurityGroupEgress handler's rule lookup/validation in the ec2 service crate: a permission that matches no rule in the named group must refuse the whole call with InvalidPermission.NotFound rather than be reported under UnknownIpPermissions. (Note the earlier over-refusal in fixed issue 20261209T115042Z-ec2-revokesecuritygroupegress-answers-400-on-a-revoke-aws.md was corrected in the other direction; this is an acceptance of a revoke AWS refuses, not a refusal, so it does not reopen that issue. The stale open stub issue 20261025T021255Z-ec2-revokesecuritygroupegress-stub.md does not describe this: the operation is served, it just answers wrongly.)
Traces: ec2.op-contract-revoke-security-group-egress, ec2.security-group-default-egress-and-rule-ids, ec2.security-group-all-protocols-egress-revoke-ignores-the-port-range (in the last one the first revoke correctly matches the implicit rule for every port range, and only the repeat revoke is wrongly accepted).

Cause 3 of 3: the cross-Region by-VPC launch-refusal scenario never reaches a verdict.
AWS: recorded behavior only — RunInstances in one Region naming another Region's subnet is refused InvalidSubnetID.NotFound "The subnet ID '<subnet-id>' does not exist", and with its own subnet but another Region's security group is refused InvalidGroup.NotFound "The security group '<sg-id>' does not exist in VPC '<vpc-id>'"; neither launch leaves an instance, and the same ids launch in their own Region. The ids in those messages come from the request and the VPC from state; the rest is fixed text.
Emulator: nothing of that is graded — the check's process outlives its 60 s budget and is killed ("the check timed out: its process outlived its 60s budget and was killed"). The check builds a VPC, subnet and group in us-east-1 and us-west-2, polling each VPC to 'available' and each launched instance into its VPC, so the budget is consumed by the emulator's two-Region create/poll path before the first refusal is reached. Hypothesis: one of those waits (VPC available, or the control launch appearing under its VPC filter) never settles for the second Region.
Why: the whole Region-scoping contract of subnet and security-group ids is unverifiable, and any client doing the same two-Region setup hangs instead of completing.
Fix: the ec2 state/handlers behind the multi-Region create-and-settle path (CreateVpc/DescribeVpcs state transition and RunInstances/DescribeInstances visibility per Region).
Traces: ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected. Related but not covering it: open issue 20261219T061229Z-ec2-3-causes-deletevpcpeeringconnection-refuses-an-already-deleted.md mentions two multi-region scenarios that are killed at budget.

## Evidence
Check ec2.m8a-24xlarge-ena-queue-counts-over-the-published-maxima-rejected (and the m8a.48xlarge twin):
  expected: ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 128')
  actual:   ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')  [HTTP 200]
  context: DescribeInstanceTypes for the type published MaximumEnaQueueCountPerInterface=128 and MaximumEnaQueueCount=384 (768 for m8a.48xlarge); the DryRun RunInstances asked for 256 queues on one interface.

Check ec2.op-contract-revoke-security-group-egress:
  expected: 400 InvalidPermission.NotFound — "The specified rule does not exist in this security group."
  actual:   200 {'Return': True, 'UnknownIpPermissions': [{'IpProtocol': 'tcp', 'FromPort': 8443, 'ToPort': 8443, 'UserIdGroupPairs': [], 'IpRanges': [{'CidrIp': '203.0.113.0/24'}], 'Ipv6Ranges': [], 'PrefixListIds': []}]}
  (assertion: "real AWS rejects this call, but it SUCCEEDED and returned ...")

Check ec2.security-group-default-egress-and-rule-ids:
  expected: 400 InvalidPermission.NotFound on the second revoke of the implicit allow-all egress rule
  actual:   200 {'Return': True, 'UnknownIpPermissions': [{'IpProtocol': '-1', 'IpRanges': [{'CidrIp': '0.0.0.0/0'}], ...}]}

Check ec2.security-group-all-protocols-egress-revoke-ignores-the-port-range:
  expected: the repeat revoke of protocol -1 (with any of -1/-1, 0/0, 22/22, 0/65535, 5/1) to be ('InvalidPermission.NotFound', 'The specified rule does not exist in this security group.')
  actual:   200 {'Return': True, 'UnknownIpPermissions': [{'IpProtocol': '-1', 'IpRanges': [{'CidrIp': '0.0.0.0/0'}], ...}]}

Check ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected:
  expected: InvalidSubnetID.NotFound / InvalidGroup.NotFound refusals, no leaked instances, and the control launch visible in each Region's own VPC
  actual:   no verdict — "the check timed out: its process outlived its 60s budget and was killed"

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite).
2. ENA queues: call DescribeInstanceTypes for m8a.24xlarge and read NetworkCards[0].MaximumEnaQueueCountPerInterface (128); then call RunInstances with DryRun=true, InstanceType=m8a.24xlarge and NetworkInterfaces=[{DeviceIndex:0, SubnetId:<subnet>, EnaQueueCount:256}]. The emulator answers DryRunOperation; AWS answers 400 InvalidParameterValue "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 128". Same for m8a.48xlarge.
3. Revoke: create a VPC and a security group; AuthorizeSecurityGroupEgress with IpPermissions=[{IpProtocol:tcp, FromPort:8443, ToPort:8443, IpRanges:[{CidrIp:203.0.113.0/24}]}]; RevokeSecurityGroupEgress with the same permission (removes it); call RevokeSecurityGroupEgress again with the same permission. The emulator answers 200 Return=true with the permission under UnknownIpPermissions; AWS refuses 400 InvalidPermission.NotFound "The specified rule does not exist in this security group.". The same holds for a never-authorized permission and for a second revoke of the implicit allow-all (-1, 0.0.0.0/0) egress rule, with or without a port range.
4. Cross-Region: in us-east-1 and us-west-2 create a VPC (wait for available), a subnet and a security group, launch a control instance in us-west-2, then RunInstances in us-west-2 naming the us-east-1 subnet, and again with the us-west-2 subnet plus the us-east-1 group. The replayed check never reaches those calls: it is killed at its 60 s budget.
