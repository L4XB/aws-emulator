Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall__route53resolver.resolved-ip-validation-unknown-dns-rule-group-rejected network-firewall__route53resolver.resolved-ip-validation-swap-to-unknown-rule-group-rejected
Issue-Key: network-firewall__route53resolver.resolved-ip-validation-unknown-dns-rule-group-rejected|_refused#7|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: network-firewall__route53resolver.resolved-ip-validation-swap-to-unknown-rule-group-rejected|_expect_refusal#12|AssertionError|raise AssertionError(f"the call should have been refused and returned {out!r}")
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112 com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# network-firewall__route53resolver: CreateFirewallPolicy and UpdateFirewallPolicy accept a Route53ResolvedIPValidation.DNSFirewallRuleGroupId that names no DNS Firewall rule group

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewallPolicy

## Description
Cause 1 of 1: the firewall-policy write path does not check that FirewallPolicy.Route53ResolvedIPValidation.DNSFirewallRuleGroupId names a Route 53 Resolver DNS Firewall rule group that exists in the account, so both CreateFirewallPolicy and UpdateFirewallPolicy accept an id that was never minted. Failing check ids: network-firewall__route53resolver.resolved-ip-validation-unknown-dns-rule-group-rejected (CreateFirewallPolicy), network-firewall__route53resolver.resolved-ip-validation-swap-to-unknown-rule-group-rejected (UpdateFirewallPolicy).

AWS: Smithy (network-firewall): CreateFirewallPolicy and UpdateFirewallPolicy both model InvalidRequestException (client, HTTP 400) and both take the FirewallPolicy document that carries Route53ResolvedIPValidation. Resolved IP validation must name an existing, accessible DNS Firewall rule group (https://docs.aws.amazon.com/network-firewall/latest/developerguide/route53-resolved-ip-validation-policy-setting.html); a policy naming an unknown one is refused with HTTP 400, error code InvalidRequestException and the message "Given DNS firewall rule group does not exist or is inaccessible from account" — that text is entirely fixed, it interpolates nothing. Nothing is created or changed: DescribeFirewallPolicy for a refused create answers ResourceNotFoundException, and a refused update leaves the policy's DNSFirewallRuleGroupId and its UpdateToken exactly as they were.
Emulator: both calls are accepted with HTTP 200. CreateFirewallPolicy returns an UpdateToken and a FirewallPolicyResponse with FirewallPolicyStatus ACTIVE for a policy whose DNSFirewallRuleGroupId was never minted; UpdateFirewallPolicy likewise returns 200, advances the policy and its UpdateToken, and swaps the resolved-IP-validation setting onto the nonexistent group.
Why: a client that provisions resolved IP validation gets a policy that looks ACTIVE but references a rule group that does not exist, so the validation it configured silently does nothing; the refusal AWS uses to catch a typo'd or cross-account rule group id never arrives, and a rollback path keyed on it is dead code. For the update case the policy's real rule group is replaced and its update token advanced, so a concurrent writer's token is invalidated by a change AWS would never have made.
Fix: the CreateFirewallPolicy and UpdateFirewallPolicy handlers' validation of the FirewallPolicy document — resolve Route53ResolvedIPValidation.DNSFirewallRuleGroupId against the route53resolver firewall-rule-group state for the caller's account before any state change, and refuse with InvalidRequestException and AWS's message when it does not resolve.
Traces: network-firewall__route53resolver.resolved-ip-validation-unknown-dns-rule-group-rejected, network-firewall__route53resolver.resolved-ip-validation-swap-to-unknown-rule-group-rejected.

## Evidence
network-firewall__route53resolver.resolved-ip-validation-unknown-dns-rule-group-rejected:
  request: CreateFirewallPolicy(FirewallPolicyName=<name>, FirewallPolicy={StatelessDefaultActions:['aws:forward_to_sfe'], StatelessFragmentDefaultActions:['aws:forward_to_sfe'], Route53ResolvedIPValidation:{Action:'DROP', DNSFirewallRuleGroupId:'<never-minted rslvr-frg id>', DNSExpiryExceptionPolicy:'REJECT', SourceIPRanges:[{AddressDefinition:'10.20.0.0/16'}]}})
  expected: 400 InvalidRequestException "Given DNS firewall rule group does not exist or is inaccessible from account", then DescribeFirewallPolicy -> ResourceNotFoundException
  actual: AssertionError: expected a refusal, the call returned {'UpdateToken': ..., 'FirewallPolicyResponse': {'FirewallPolicyName': ..., 'FirewallPolicyStatus': 'ACTIVE', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

network-firewall__route53resolver.resolved-ip-validation-swap-to-unknown-rule-group-rejected:
  request: UpdateFirewallPolicy(FirewallPolicyName=<policy>, UpdateToken=<token of the ACTIVE policy>, FirewallPolicy=<same document with DNSFirewallRuleGroupId 'rslvr-frg-0000000000000000'>)
  expected: 400 InvalidRequestException "Given DNS firewall rule group does not exist or is inaccessible from account"; the policy keeps its original DNSFirewallRuleGroupId and UpdateToken
  actual: AssertionError: the call should have been refused and returned {'UpdateToken': 'cbaf31f4-...', 'FirewallPolicyResponse': {'FirewallPolicyStatus': 'ACTIVE', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

## Steps to Reproduce
1. route53resolver:CreateFirewallRuleGroup twice to get two real rule group ids (rslvr-frg-<hex>).
2. network-firewall:CreateFirewallPolicy with FirewallPolicy.Route53ResolvedIPValidation.DNSFirewallRuleGroupId set to an id of the right shape that was never created (e.g. rslvr-frg-0000000000000000): the emulator answers 200 with FirewallPolicyStatus ACTIVE. AWS answers 400 InvalidRequestException "Given DNS firewall rule group does not exist or is inaccessible from account" and creates nothing (DescribeFirewallPolicy then raises ResourceNotFoundException).
3. network-firewall:CreateFirewallPolicy naming the first REAL rule group, wait until FirewallPolicyStatus is ACTIVE, and note its UpdateToken.
4. network-firewall:UpdateFirewallPolicy with that UpdateToken and the same document pointing at the never-created id: the emulator answers 200 and advances the policy and the token. AWS refuses with the same InvalidRequestException and leaves DNSFirewallRuleGroupId and UpdateToken unchanged.
5. Control: the same UpdateFirewallPolicy naming the second real rule group must be accepted and must change the stored DNSFirewallRuleGroupId and the UpdateToken.
6. Replay: run_behavioral_suite and re-run the two checks in trace_ids.
