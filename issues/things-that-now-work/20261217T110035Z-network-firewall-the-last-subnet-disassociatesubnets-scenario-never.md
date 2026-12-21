Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.disassociate-last-subnet-rejected network-firewall.subnet-change-protection-blocks-associate-rejected
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 7827ad91a0ab57330c68a5b6d1690f0bf613c6a5

# network-firewall: the last-subnet DisassociateSubnets scenario never reaches a verdict — the check is killed at the replay budget with no refusal, no unchanged mapping and no positive control

> _Note: this issue was identified against the code base at commit `7827ad91a0ab57330c68a5b6d1690f0bf613c6a5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateSubnets

## Description
One net-new root cause in the network-firewall service (1 of 1).

Cause 1 of 1: removing a firewall's LAST remaining subnet mapping never produces an answer — the scenario stalls and is cut off by the replay budget.
Failing check: network-firewall.disassociate-last-subnet-rejected

AWS: Smithy com.amazonaws.networkfirewall#DisassociateSubnets (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json) takes FirewallArn (ResourceArn, 1-256, ^arn:aws) or FirewallName, an optional UpdateToken and the required SubnetIds (AzSubnets), returns FirewallArn/FirewallName/SubnetMappings/UpdateToken, and models InvalidRequestException, InvalidOperationException, InvalidTokenException and ResourceNotFoundException (all client, HTTP 400). The last-subnet rule itself is recorded behavior only: a DisassociateSubnets that would leave the firewall with zero subnet mappings is refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]" — the fixed text is "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [" … "]" and the only variable part is the bracketed value, which is the SubnetIds entry taken from the request (never a literal id from one run). The refusal is inert: DescribeFirewall still reports that mapping afterwards. The positive control also succeeds on AWS: once AssociateSubnets has mapped a second subnet in another AZ, DisassociateSubnets of the first subnet succeeds and DescribeFirewall reports only the second mapping. Every one of those calls (CreateFirewall, DescribeFirewall, AssociateSubnets, DisassociateSubnets, DeleteFirewall, DeleteFirewallPolicy) is synchronous on AWS and its state converges within seconds.

Emulator: the check produces no verdict at all — replay reports "the check timed out: its process outlived its 60s budget and was killed". No error code, no message and no final SubnetMappings are observed, so whether the emulator enforces the at-least-one-mapping invariant is unknown from its side, and the scenario can neither pass nor fail. Hypothesis (neither the model nor the replay output names the stalling call): the scenario's calls are CreateVpc + the vpc_available waiter, CreateSubnet, CreateFirewallPolicy, CreateFirewall, DescribeFirewall (for UpdateToken), DisassociateSubnets, DescribeAvailabilityZones, a second CreateSubnet, AssociateSubnets, DisassociateSubnets, DescribeFirewall, plus the teardown's DeleteFirewall followed by DescribeFirewall polled until ResourceNotFoundException (up to 90 polls at 5 s), DeleteFirewallPolicy retried while it reads InvalidOperationException (up to 300 s), and DeleteSubnet/DeleteVpc retried while they read DependencyViolation (up to 180 s each) — a subnet-mapping change, a firewall deletion or a dependency release that never converges in one of those loops consumes the whole budget. Sibling network-firewall checks that build the same VPC/subnet/policy/firewall via the same helper do complete, so the stall is in the subnet-mapping change or in the drain that follows it, not in firewall creation.

Why: a client cannot learn that stripping a firewall's only subnet is refused, and instead of an answer it gets a hang. A firewall left with zero subnet mappings has no endpoint and inspects nothing, so code that relies on AWS refusing the call — and any suite asserting this invariant — is validated against nothing here; worse, a non-converging mapping change or deletion blocks every subsequent subnet-mapping and teardown workflow built on the emulator rather than failing fast.

Fix: the Network Firewall DisassociateSubnets handler and the firewall-state convergence it shares with AssociateSubnets and DeleteFirewall. Removing the last mapping must be refused promptly with InvalidRequestException and AWS's message (the request's SubnetIds entry filling the `parameter: [...]` suffix) while leaving SubnetMappings intact; AssociateSubnets/DisassociateSubnets and DeleteFirewall must drive the firewall's status to a terminal state (and release the subnet/VPC dependency) so the scenario completes instead of looping.

Traces: network-firewall.disassociate-last-subnet-rejected.

Related open issue, named because it is not recorded as covering this check: 20261217T031954Z-network-firewall-2-net-new-causes-listfirewallpoliciesv2-refuses.md describes the same stall as its Cause 2, but the replay report did NOT mark this check as OWNED or ALREADY FILED, so its replay key is not carried anywhere a fixer is gated on; this issue re-grounds it in the failing check id. If that issue is being worked, close this one with it. Other open network-firewall issues do not cover it: 20261217T020654Z-network-firewall-firewallpolicyv2response-is-built-from-the-v1.md concerns FirewallPolicyV2Response content, 20261217T020654Z-network-firewall-aws-managed-stateful-rule-groups-are.md concerns AWS-managed rule groups, and 20261201T171133Z-network-firewall-a-stateful-drop-rule-is-never.md concerns data-plane enforcement.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving; overall 35/52 passed; network-firewall 24/28 passed, 4 failed — 3 of those 4 are marked OWNED by existing issues and are excluded here).

[mismatch] network-firewall.disassociate-last-subnet-rejected
Error reported by replay: "the check timed out: its process outlived its 60s budget and was killed".

Setup the check performs before the assertion: CreateVpc CidrBlock=10.88.0.0/16 (+ the vpc_available waiter), DescribeAvailabilityZones(state=available), CreateSubnet 10.88.1.0/24 in the first available AZ, CreateFirewallPolicy with FirewallPolicy={StatelessDefaultActions:[aws:forward_to_sfe], StatelessFragmentDefaultActions:[aws:forward_to_sfe]}, CreateFirewall(FirewallName=<unique>, FirewallPolicyArn=<policy>, VpcId=<vpc>, SubnetMappings=[{SubnetId:<subnet>}], DeleteProtection=false, SubnetChangeProtection=false, FirewallPolicyChangeProtection=false), DescribeFirewall for the UpdateToken.

Failing call: nfw.disassociate_subnets(FirewallArn=<firewall arn>, SubnetIds=[<the only mapped subnet>]).
Expected (recorded AWS behavior): ClientError with Error.Code="InvalidRequestException" and Error.Message="availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<that subnet id>]" — fixed text with the request's SubnetIds entry in the brackets; then DescribeFirewall still reports exactly that one SubnetMappings entry; then AssociateSubnets with a second subnet 10.88.2.0/24 in another AZ succeeds and DisassociateSubnets of the first leaves only the second mapped.
Actual: the process never reaches any assertion — it is killed at the 60 s budget, so no HTTP status, no error code, no message and no SubnetMappings are produced at all.

Model consulted: smithy_query query=operation operation=DisassociateSubnets,AssociateSubnets,DescribeFirewall,DeleteFirewall on services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json — DisassociateSubnets input {UpdateToken, FirewallArn, FirewallName, SubnetIds (required)}, output {FirewallArn, FirewallName, SubnetMappings, UpdateToken}, errors InvalidRequestException/InvalidOperationException/InvalidTokenException/ResourceNotFoundException/ThrottlingException (client, 400) and InternalServerError (500). The model says nothing about the last-mapping rule; that part is recorded behavior only.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from it.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and replay network-firewall.disassociate-last-subnet-rejected — it is killed at the 60 s budget with no verdict.
3. By hand against the emulator, timing each call: CreateVpc CidrBlock=10.88.0.0/16 and wait for it to be available; DescribeAvailabilityZones(Filters=[{Name:state,Values:[available]}]); CreateSubnet VpcId=<vpc> CidrBlock=10.88.1.0/24 AvailabilityZone=<first AZ>; CreateFirewallPolicy(FirewallPolicyName=<name>, FirewallPolicy={"StatelessDefaultActions":["aws:forward_to_sfe"],"StatelessFragmentDefaultActions":["aws:forward_to_sfe"]}); CreateFirewall(FirewallName=<name>, FirewallPolicyArn=<policy arn>, VpcId=<vpc>, SubnetMappings=[{"SubnetId":"<subnet>"}]); DescribeFirewall(FirewallArn=<arn>) for the UpdateToken.
4. Call DisassociateSubnets(FirewallArn=<arn>, SubnetIds=["<the only subnet>"]). Expect an immediate HTTP 400 InvalidRequestException "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<that subnet id>]"; then DescribeFirewall must still show that mapping.
5. Then CreateSubnet 10.88.2.0/24 in a second AZ, AssociateSubnets(FirewallArn=<arn>, SubnetMappings=[{"SubnetId":"<subnet2>"}]), DisassociateSubnets(FirewallArn=<arn>, SubnetIds=["<subnet1>"]), DescribeFirewall — only subnet2 must remain mapped.
6. Then tear down: DeleteFirewall(FirewallArn=<arn>) followed by DescribeFirewall polled until ResourceNotFoundException, DeleteFirewallPolicy(FirewallPolicyArn=<policy arn>), DeleteSubnet for both subnets, DeleteVpc. Note which of these calls fails to converge (keeps returning a non-terminal status, InvalidOperationException, or DependencyViolation) — that loop is what consumes the whole replay budget.
