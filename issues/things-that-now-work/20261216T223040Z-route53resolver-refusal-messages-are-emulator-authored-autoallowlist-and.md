Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.auto-allowlist-domain-views-refuse-mixed-selectors route53resolver.auto-allowlist-managed-list-replace-rejected route53resolver.update-firewall-domains-replace-on-autoallowlist-list-rejected route53resolver.import-firewall-domains-into-autoallowlist-list-rejected route53resolver.second-auto-allowlist-rule-in-one-group-rejected route53resolver.create-resolver-endpoint-outpost-without-instance-type-rejected route53resolver.create-resolver-query-log-config-all-digit-name-rejected route53resolver.disassociate-endpoint-ip-not-held-rejected route53resolver.list-firewall-domain-lists-rule-group-page-token-rejected route53resolver.put-query-log-config-policy-malformed-arn-rejected route53resolver.query-log-config-policy-over-30000-characters-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.auto-allowlist-domain-views-refuse-mixed-selectors|_without_trace#21|AssertionError|assert sep and len(trace) > 1 and trace.endswith('"'), f"no quoted trace id in {message!r}"
Issue-Key: route53resolver.auto-allowlist-managed-list-replace-rejected|_strip_trace#18|AssertionError|assert marker and trace.endswith('"') and len(trace) > 1, f"no trace id suffix in {message!r}"
Issue-Key: route53resolver|UpdateFirewallDomains|ValidationException
Issue-Key: route53resolver|ImportFirewallDomains|ValidationException
Issue-Key: route53resolver.second-auto-allowlist-rule-in-one-group-rejected|_strip_trace#8|AssertionError|assert marker and tail.endswith('"') and len(tail) > 1, f"message has no trace id: {text!r}"
Issue-Key: route53resolver.create-resolver-endpoint-outpost-without-instance-type-rejected|run#13|AssertionError|assert (code, msg) == (
Issue-Key: route53resolver.create-resolver-query-log-config-all-digit-name-rejected|run#17|AssertionError|assert got == expected, f"an all-digit Name drew {got!r}, expected {expected!r}"
Issue-Key: route53resolver.disassociate-endpoint-ip-not-held-rejected|run#24|AssertionError|assert (held_code, held_msg) == (
Issue-Key: route53resolver.list-firewall-domain-lists-rule-group-page-token-rejected|run#12|AssertionError|assert (code, body) == (
Issue-Key: route53resolver.put-query-log-config-policy-malformed-arn-rejected|run#17|AssertionError|assert not_an_arn == (
Issue-Key: route53resolver.query-log-config-policy-over-30000-characters-rejected|run#23|AssertionError|assert got == expected, (
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# route53resolver refusal messages are emulator-authored: AutoAllowlist and selector refusals carry no RSLVR code and no Trace Id clause, and six more paths use the wrong error class, wrong RSLVR code or a truncated value

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFirewallDomains

## Description
Ten net-new root causes, each a refusal whose HTTP status is right but whose error code and/or message diverges from AWS's. Related fixed issues (20261028T035605Z, 20261102T105111Z, 20261114T022311Z) closed the missing Trace Id clause on other operations and resolved issues never cover a new failure; the open issue 20261210T031544Z-route53resolver-endpoint-and-rule-update-refusals-are-missing.md concerns other endpoint/rule refusals and does not carry these checks.

Cause 1 of 10: ListFirewallRuleDomains with both selectors. Failing check id: route53resolver.auto-allowlist-domain-views-refuse-mixed-selectors.
AWS: Smithy (route53resolver): ListFirewallRuleDomains takes FirewallThreatProtectionId and FirewallDomainListId (both optional) and models ValidationException. Naming both is refused with 400 ValidationException '[RSLVR-02213] Provide exactly one of FirewallThreatProtectionId or FirewallDomainListId.' followed by ' Trace Id: "1-<8 hex>-<24 hex>"'. The sentence is fixed text; only the trace id varies per request.
Emulator: 400 ValidationException with "Exactly one of FirewallDomainListId and FirewallThreatProtectionId names the rule to list the domains of" — no RSLVR code, re-worded, and no Trace Id clause.

Cause 2 of 10: UpdateFirewallDomains Operation=REPLACE on an AutoAllowlist managed list. Failing check ids: route53resolver.auto-allowlist-managed-list-replace-rejected, route53resolver.update-firewall-domains-replace-on-autoallowlist-list-rejected.
AWS: 400 ValidationException "The REPLACE operation is not supported for AutoAllowlist domain lists." plus the Trace Id clause — entirely fixed text; the list keeps its entries and returns to COMPLETE.
Emulator: 400 ValidationException "Operation REPLACE is not supported for the managed domain list of an AutoAllowlist rule" with no Trace Id clause.

Cause 3 of 10: ImportFirewallDomains into an AutoAllowlist managed list. Failing check id: route53resolver.import-firewall-domains-into-autoallowlist-list-rejected.
AWS: the refusal is about the OPERATION, not the Operation member: 400 ValidationException "ImportFirewallDomains is not supported for AutoAllowlist domain lists." plus the Trace Id clause — entirely fixed text; the managed list stays empty and COMPLETE.
Emulator: 400 ValidationException "Operation REPLACE is not supported for the managed domain list of an AutoAllowlist rule" — the UpdateFirewallDomains wording, naming the Operation member instead of the operation, and no Trace Id clause.

Cause 4 of 10: a second AutoAllowlist rule in one rule group. Failing check id: route53resolver.second-auto-allowlist-rule-in-one-group-rejected.
AWS: 400 ValidationException "Only one auto-allowlist rule is permitted per firewall rule group." plus the Trace Id clause — entirely fixed text; the group still lists only the first rule.
Emulator: 400 ValidationException 'Firewall rule group "<group id>" already contains an AutoAllowlist rule' — re-worded, interpolating a group id AWS's message does not carry, and no Trace Id clause.

Cause 5 of 10: CreateResolverEndpoint with OutpostArn and no PreferredInstanceType. Failing check id: route53resolver.create-resolver-endpoint-outpost-without-instance-type-rejected.
AWS: Smithy (route53resolver): CreateResolverEndpoint models InvalidRequestException and takes OutpostArn/PreferredInstanceType. The pair is refused with 400 InvalidRequestException '[RSLVR-00421] PreferredInstanceType must be provided if Outpost Arn is provided' — entirely fixed text, no trace clause. (Supplying the instance type then moves the refusal to '[RSLVR-00424] In order to create a Resolver endpoint in an Outpost, you must first create an Outpost Resolver.')
Emulator: the right class (InvalidRequestException) with the invented message 'OutpostArn and PreferredInstanceType must be specified together'.

Cause 6 of 10: CreateResolverQueryLogConfig with an all-digit Name. Failing check id: route53resolver.create-resolver-query-log-config-all-digit-name-rejected.
AWS: Smithy (route53resolver): CreateResolverQueryLogConfig.Name targets ResolverQueryLogConfigName with @pattern ^(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)$, so the refusal is the standard constraint error: 400 ValidationException "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)" — fixed text apart from the submitted name.
Emulator: the WRONG class and a hand-written message: InvalidParameterException 'Invalid name "<name>": a query logging configuration name must carry at least one letter, digit, hyphen, underscore, apostrophe or space, and cannot consist of only digits.'

Cause 7 of 10: DisassociateResolverEndpointIpAddress naming an address the endpoint does not hold. Failing check id: route53resolver.disassociate-endpoint-ip-not-held-rejected.
AWS: 400 ResourceNotFoundException '[RSLVR-00504] The IP Address does not exist.' — entirely fixed text, naming neither the endpoint nor the address. (The neighbouring case, an IpAddress carrying only a SubnetId, is InvalidRequestException '[RSLVR-00503] Need to specify either the IP ID or both subnet and IP address in order to remove IP address.')
Emulator: the right class with the invented message "Resolver endpoint '<endpoint id>' has no IP address '<ip>'", interpolating two values AWS's message does not carry.

Cause 8 of 10: ListFirewallDomainLists given a NextToken issued by another listing. Failing check id: route53resolver.list-firewall-domain-lists-rule-group-page-token-rejected.
AWS: Smithy (route53resolver): ListFirewallDomainLists models ValidationException (not InvalidNextTokenException). A foreign page token is refused with 400 ValidationException '[RSLVR-02009] The NextToken included in the request isn’t valid. Delete it, and try again.' plus the Trace Id clause — entirely fixed text, it does not echo the token.
Emulator: 400 ValidationException '[RSLVR-00302] Invalid next token: "<hex token>", invalid version.' plus a trace clause — the wrong RSLVR code and a message that echoes the token.

Cause 9 of 10: PutResolverQueryLogConfigPolicy with an Arn that is not in ARN form. Failing check id: route53resolver.put-query-log-config-policy-malformed-arn-rejected.
AWS: Smithy (route53resolver): PutResolverQueryLogConfigPolicy models both InvalidParameterException and UnknownResourceException. A malformed Arn fails the ARN check before any lookup: 400 InvalidParameterException '[RSLVR-01010] The specified Amazon Resource Name (ARN) is invalid.' — entirely fixed text. Only a WELL-FORMED ARN of an absent configuration gives ResourceNotFoundException '[RSLVR-01601] The specified query logging configuration doesn't exist.'
Emulator: answers the not-found refusal (400 ResourceNotFoundException '[RSLVR-01601] The specified query logging configuration doesn't exist.') for the malformed ARN, so the two input classes are indistinguishable.

Cause 10 of 10: the over-length policy refusal truncates the value it echoes. Failing check id: route53resolver.query-log-config-policy-over-30000-characters-rejected.
AWS: Smithy (route53resolver): PutResolverQueryLogConfigPolicy.ResolverQueryLogConfigPolicy has @length max 30000. A 30001-character policy is refused with 400 ValidationException "1 validation error detected: Value '<the whole submitted policy>' at 'resolverQueryLogConfigPolicy' failed to satisfy constraint: Member must have length less than or equal to 30000" — the constraint message echoes the offending value IN FULL, so its length is ~30154 characters for a 30001-character value.
Emulator: the right class and the right leading text, but the echoed value is cut off: the whole message is 426 characters. The stored policy is otherwise correctly left as the 30000-character one.

Why (all ten): an error code and an error message are part of the contract. A client that branches on the code (InvalidParameterException vs ResourceNotFoundException for a malformed ARN; ValidationException vs InvalidParameterException for a name that fails a pattern) takes the wrong branch; a client or test that matches the RSLVR code or the documented sentence sees an unknown error; and anything that parses the trailing ' Trace Id: "<root id>"' clause for support correlation finds none. The truncated constraint message hides which value was rejected.
Fix: the refusal paths of ListFirewallRuleDomains (selector check), UpdateFirewallDomains and ImportFirewallDomains (AutoAllowlist guards), CreateFirewallRule (one-AutoAllowlist-per-group guard), CreateResolverEndpoint (Outpost pairing), CreateResolverQueryLogConfig (Name @pattern — route it through the shared constraint-violation serializer instead of a bespoke message), DisassociateResolverEndpointIpAddress, ListFirewallDomainLists (page-token validation), PutResolverQueryLogConfigPolicy (ARN-form check before lookup) — plus the shared error serializer that appends the Trace Id clause and the constraint-message builder that must echo the offending value in full.
Traces: the eleven check ids in trace_ids, attributed per cause above.

## Evidence
route53resolver.auto-allowlist-domain-views-refuse-mixed-selectors:
  expected ('ValidationException', '[RSLVR-02213] Provide exactly one of FirewallThreatProtectionId or FirewallDomainListId.' + ' Trace Id: "1-<8 hex>-<24 hex>"')
  actual: no quoted trace id in 'Exactly one of FirewallDomainListId and FirewallThreatProtectionId names the rule to list the domains of'

route53resolver.auto-allowlist-managed-list-replace-rejected / route53resolver.update-firewall-domains-replace-on-autoallowlist-list-rejected:
  expected ('ValidationException', 'The REPLACE operation is not supported for AutoAllowlist domain lists.' + Trace Id clause)
  actual: no trace id suffix in 'Operation REPLACE is not supported for the managed domain list of an AutoAllowlist rule'

route53resolver.import-firewall-domains-into-autoallowlist-list-rejected:
  expected ('ValidationException', 'ImportFirewallDomains is not supported for AutoAllowlist domain lists.' + Trace Id clause)
  actual: expected a Trace Id suffix on the message, got 'Operation REPLACE is not supported for the managed domain list of an AutoAllowlist rule'

route53resolver.second-auto-allowlist-rule-in-one-group-rejected:
  expected ('ValidationException', 'Only one auto-allowlist rule is permitted per firewall rule group.' + Trace Id clause)
  actual: message has no trace id: 'Firewall rule group "rslvr-frg-910a2dec89025cc1" already contains an AutoAllowlist rule'

route53resolver.create-resolver-endpoint-outpost-without-instance-type-rejected:
  expected ('InvalidRequestException', '[RSLVR-00421] PreferredInstanceType must be provided if Outpost Arn is provided')
  actual: an OutpostArn with no PreferredInstanceType gave 'InvalidRequestException': 'OutpostArn and PreferredInstanceType must be specified together'

route53resolver.create-resolver-query-log-config-all-digit-name-rejected:
  expected ('ValidationException', "1 validation error detected: Value '271021414795336' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)")
  actual: ('InvalidParameterException', 'Invalid name "271021414795336": a query logging configuration name must carry at least one letter, digit, hyphen, underscore, apostrophe or space, and cannot consist of only digits.')

route53resolver.disassociate-endpoint-ip-not-held-rejected:
  expected ('ResourceNotFoundException', '[RSLVR-00504] The IP Address does not exist.')
  actual: ('ResourceNotFoundException', "Resolver endpoint 'rslvr-out-5910a2dec89025cc1' has no IP address '172.31.15.253'")

route53resolver.list-firewall-domain-lists-rule-group-page-token-rejected:
  expected ('ValidationException', '[RSLVR-02009] The NextToken included in the request isn’t valid. Delete it, and try again.' + Trace Id clause)
  actual: ('ValidationException', '[RSLVR-00302] Invalid next token: "4c6973744669726577616c6c52756c6547726f7570732f...", invalid version. Trace Id: "1-..."')

route53resolver.put-query-log-config-policy-malformed-arn-rejected:
  expected (400, 'InvalidParameterException', '[RSLVR-01010] The specified Amazon Resource Name (ARN) is invalid.')
  actual: an Arn without the ARN form answered (400, 'ResourceNotFoundException', "[RSLVR-01601] The specified query logging configuration doesn't exist.")

route53resolver.query-log-config-policy-over-30000-characters-rejected:
  expected ValidationException with a 30154-character message echoing the whole 30001-character policy
  actual: ValidationException with a 426-character message with the same 160-character head — the echoed value is truncated

## Steps to Reproduce
1. CreateFirewallRuleGroup + CreateFirewallRule(FirewallRuleType={'AutoAllowlist': {'InitialDataTimeframeHours': 1}}) to get a threat-protection id and its managed domain list id.
2. ListFirewallRuleDomains(FirewallRuleGroupId=<g>, FirewallDomainListId=<managed>, FirewallThreatProtectionId=<ftp>): compare code and message with '[RSLVR-02213] Provide exactly one of FirewallThreatProtectionId or FirewallDomainListId.' + the Trace Id clause.
3. UpdateFirewallDomains(FirewallDomainListId=<managed>, Operation='REPLACE', Domains=[<d>]): expect 'The REPLACE operation is not supported for AutoAllowlist domain lists.' + Trace Id clause.
4. ImportFirewallDomains(FirewallDomainListId=<managed>, Operation='REPLACE', DomainFileUrl='s3://<bucket>/domains.txt'): expect 'ImportFirewallDomains is not supported for AutoAllowlist domain lists.' + Trace Id clause.
5. CreateFirewallRule a SECOND AutoAllowlist rule in the same group: expect 'Only one auto-allowlist rule is permitted per firewall rule group.' + Trace Id clause.
6. CreateResolverEndpoint(Direction='OUTBOUND', IpAddresses=[2 subnets], OutpostArn='arn:aws:outposts:<region>:<account>:outpost/op-0123456789abcdef0') with no PreferredInstanceType: expect InvalidRequestException '[RSLVR-00421] PreferredInstanceType must be provided if Outpost Arn is provided'.
7. CreateResolverQueryLogConfig(Name='271021414795336', DestinationArn=<s3 arn>): expect ValidationException with the 'name' @pattern constraint message, not InvalidParameterException.
8. CreateResolverEndpoint with 3 IP addresses, wait OPERATIONAL, then DisassociateResolverEndpointIpAddress(IpAddress={'SubnetId': <s>, 'Ip': <an address in the subnet the endpoint does not hold>}): expect '[RSLVR-00504] The IP Address does not exist.'
9. Create 2 rule groups, take a NextToken from ListFirewallRuleGroups(MaxResults=1), then ListFirewallDomainLists(MaxResults=1, NextToken=<that token>): expect '[RSLVR-02009] The NextToken included in the request isn’t valid. Delete it, and try again.' + Trace Id clause.
10. PutResolverQueryLogConfigPolicy(Arn='<a string that is not an ARN>', ResolverQueryLogConfigPolicy=<valid policy>): expect InvalidParameterException '[RSLVR-01010] The specified Amazon Resource Name (ARN) is invalid.' — and keep ResourceNotFoundException [RSLVR-01601] for a WELL-FORMED ARN of an absent config.
11. PutResolverQueryLogConfigPolicy with a 30001-character policy: the ValidationException message must echo the whole value (≈30154 characters), not a truncation.
12. Replay: run_behavioral_suite and re-run the eleven checks in trace_ids.
