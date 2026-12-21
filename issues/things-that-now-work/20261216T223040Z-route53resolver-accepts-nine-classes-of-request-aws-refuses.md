Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.associate-firewall-rule-group-priority-at-ceiling-rejected route53resolver.associate-resolver-rule-all-digit-name-rejected route53resolver.auto-allowlist-deny-wildcard-domain-rejected route53resolver.update-firewall-domains-domain-length-bounds-rejected route53resolver.create-firewall-domain-list-reused-creator-request-id-with-other-name-rejected route53resolver.firewall-rule-group-creator-request-id-reused-with-another-name-rejected route53resolver.create-resolver-query-log-config-reused-token-with-other-name-rejected route53resolver.batch-create-firewall-rule-reused-domain-list-entry-rejected route53resolver.list-resolver-dnssec-configs-filter-value-length-bounds-rejected route53resolver.put-query-log-config-policy-disallowed-action-rejected route53resolver.put-resolver-rule-policy-resource-naming-another-rule-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.associate-firewall-rule-group-priority-at-ceiling-rejected|_refused#12|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: route53resolver.associate-resolver-rule-all-digit-name-rejected|_refused#11|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {answer!r}")
Issue-Key: route53resolver.auto-allowlist-deny-wildcard-domain-rejected|_refused#17|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: route53resolver.update-firewall-domains-domain-length-bounds-rejected|_refused#16|AssertionError|raise AssertionError(f"the update was accepted, answering {answer!r}")
Issue-Key: route53resolver.create-firewall-domain-list-reused-creator-request-id-with-other-name-rejected|run#10|AssertionError|raise AssertionError(f"the reused CreatorRequestId with another name was accepted: {made!r}")
Issue-Key: route53resolver.firewall-rule-group-creator-request-id-reused-with-another-name-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the create to be refused, it made {made['FirewallRuleGroup']!r}")
Issue-Key: route53resolver.create-resolver-query-log-config-reused-token-with-other-name-rejected|_refused#19|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Key: route53resolver.batch-create-firewall-rule-reused-domain-list-entry-rejected|run#16|AssertionError|assert created == [good_name], f"CreatedFirewallRules named {created!r}, expected only {good_name!r}"
Issue-Key: route53resolver.list-resolver-dnssec-configs-filter-value-length-bounds-rejected|_refused#7|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: route53resolver.put-query-log-config-policy-disallowed-action-rejected|_refusal#17|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: route53resolver.put-resolver-rule-policy-resource-naming-another-rule-rejected|_refused#6|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# route53resolver accepts nine classes of request AWS refuses: reserved association priority, all-digit names, wildcard/over-length domains, reused idempotency tokens, duplicate domain-list rules, unknown list filters and invalid resource policies

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewallRuleGroup

## Description
Nine net-new root causes, all of the same shape: the emulator answers 2xx and mutates state where AWS answers 400 and stores nothing. Each is listed with its own failing check ids.

Cause 1 of 9: AssociateFirewallRuleGroup accepts the reserved ceiling Priority 9900. Failing check id: route53resolver.associate-firewall-rule-group-priority-at-ceiling-rejected.
AWS: Smithy (route53resolver): AssociateFirewallRuleGroup.Priority is required and models ValidationException. The boundary values of the priority range are reserved, so Priority 9900 is refused with HTTP 400, code ValidationException and the message '[RSLVR-02017] The priority value you provided is reserved. Provide a number between "100" and "9900".' plus the trailing ' Trace Id: "<X-Ray root id>"' clause. The message is entirely fixed text apart from that trace clause; nothing is associated (ListFirewallRuleGroupAssociations for the VPC stays empty).
Emulator: 200 with a FirewallRuleGroupAssociation (Status UPDATING, Priority 9900) — the association is created.

Cause 2 of 9: AssociateResolverRule accepts an all-digit association Name. Failing check id: route53resolver.associate-resolver-rule-all-digit-name-rejected.
AWS: Smithy (route53resolver): AssociateResolverRule.Name targets Name with @pattern ^(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)$, which excludes a value made only of digits. Such a Name is refused with HTTP 400, code ValidationException and the standard constraint message "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)" — fixed text apart from the submitted value; no association is created.
Emulator: 200 with a ResolverRuleAssociation named '8053' in Status CREATING.

Cause 3 of 9: UpdateFirewallDomains Operation=DENY accepts a wildcard domain on an AutoAllowlist managed list. Failing check id: route53resolver.auto-allowlist-deny-wildcard-domain-rejected.
AWS: Smithy (route53resolver): UpdateFirewallDomains models ValidationException. DENY on an AutoAllowlist managed list takes fully qualified names only, so a wildcard entry is refused with HTTP 400, code ValidationException and the message '[RSLVR-02404] The DENY operation only accepts fully qualified domain names (no wildcards) for AutoAllowlist domain lists: <domain>.' plus the trailing Trace Id clause — fixed text apart from the offending domain taken from the request; the list keeps the wildcard entry.
Emulator: 200 with Status COMPLETE, StatusMessage 'Finished domain list update'.

Cause 4 of 9: UpdateFirewallDomains Operation=ADD accepts a 255-character domain. Failing check id: route53resolver.update-firewall-domains-domain-length-bounds-rejected.
AWS: a domain of 255 characters passes the member length bound but is not a valid domain once the trailing period is added, so it is refused with HTTP 400, code ValidationException and the message '[RSLVR-02020] The request contains domains that aren’t valid. Example: "<domain>.". Correct the domains and try again. ' (note the trailing space) plus the Trace Id clause — fixed text apart from the example domain, which is the offending value from the request with a trailing period. The list's DomainCount and contents are unchanged. (A 254-character domain IS stored, with the trailing period; 256 characters and the empty string are refused by the member length bound instead.)
Emulator: 200 with Status COMPLETE, and the over-long domain is stored.

Cause 5 of 9: a reused @idempotencyToken CreatorRequestId with a different Name is accepted instead of refused, on three creates. Failing check ids: route53resolver.create-firewall-domain-list-reused-creator-request-id-with-other-name-rejected, route53resolver.firewall-rule-group-creator-request-id-reused-with-another-name-rejected, route53resolver.create-resolver-query-log-config-reused-token-with-other-name-rejected.
AWS: Smithy (route53resolver): CreateFirewallDomainList.CreatorRequestId, CreateFirewallRuleGroup.CreatorRequestId and CreateResolverQueryLogConfig.CreatorRequestId all carry @idempotencyToken and are required; a token already spent on one resource cannot name a different one. CreateFirewallDomainList and CreateFirewallRuleGroup refuse with HTTP 400, code ValidationException and the message '[RSLVR-02000] A creator request ID with this name already exists: "<id of the resource that holds the token>". Enter a different name.' plus the Trace Id clause. CreateResolverQueryLogConfig (which models ResourceExistsException) refuses with HTTP 400, code ResourceExistsException and "[RSLVR-01101] The query logging configuration '<existing config id>' with the CreatorRequestId '<token>' already exists." plus the Trace Id clause. In all three the fixed text is the sentence; the variable parts are the existing resource's id and the submitted token. The first resource keeps its Name and nothing is created under the second one.
Emulator: all three return 200 — CreateFirewallDomainList answers the FIRST list's Id/Arn/Name under the second request, CreateFirewallRuleGroup answers the first group, and CreateResolverQueryLogConfig mints a NEW rqlc- configuration under the second Name.

Cause 6 of 9: BatchCreateFirewallRule creates a second rule on a domain list the group already has a rule for. Failing check id: route53resolver.batch-create-firewall-rule-reused-domain-list-entry-rejected.
AWS: a DNS Firewall rule group holds at most one rule per domain list, so the offending ENTRY is reported in CreateErrors (the call itself is 200) with Code ValidationException and Message '[RSLVR-02202] You can’t associate a rule with this DNS Firewall rule group "<group id>". It already has a rule associated with the domain list "<domain list id>".' — fixed text apart from the two ids taken from the entry; CreatedFirewallRules holds only the legal entry and the pre-existing rule is untouched.
Emulator: both entries land in CreatedFirewallRules and CreateErrors is empty, so the group ends up with two rules on one domain list.

Cause 7 of 9: ListResolverDnssecConfigs accepts a filter key AWS rejects. Failing check id: route53resolver.list-resolver-dnssec-configs-filter-value-length-bounds-rejected.
AWS: Smithy (route53resolver): ListResolverDnssecConfigs models InvalidParameterException. A Filters entry whose Name is "ResourceId" is not a valid filter key for this listing and is refused with HTTP 400, code InvalidParameterException and the message '[RSLVR-01809] The filter key "<key>" is invalid.' plus the Trace Id clause — fixed text apart from the submitted key. (Only once the key check is passed do the value-length bounds apply: a 601-character or empty value gives ValidationException "1 validation error detected: Value '[<value>]' at 'filters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 600, Member must have length greater than or equal to 1]".)
Emulator: 200 with ResolverDnssecConfigs [] for every one of those filter values, so neither the key refusal nor the length refusals ever occur.

Cause 8 of 9: PutResolverQueryLogConfigPolicy stores a sharing policy that grants an action outside the shareable set. Failing check id: route53resolver.put-query-log-config-policy-disallowed-action-rejected.
AWS: Smithy (route53resolver): PutResolverQueryLogConfigPolicy models InvalidRequestException. A policy whose Statement grants an action beyond the three shareable query-logging actions (e.g. route53resolver:DeleteResolverQueryLogConfig) is refused with HTTP 400, code InvalidRequestException and the message '[RSLVR-00312] The specified IAM policy for sharing a query logging configuration with another AWS account is invalid.' — entirely fixed text. Nothing is stored: GetResolverQueryLogConfigPolicy then answers 400 AccessDeniedException '[RSLVR-01600] Access denied'.
Emulator: 200 with ReturnValue true, and the over-broad policy is stored.

Cause 9 of 9: PutResolverRulePolicy stores a policy whose Statement Resource names a different rule than Arn. Failing check id: route53resolver.put-resolver-rule-policy-resource-naming-another-rule-rejected.
AWS: Smithy (route53resolver): PutResolverRulePolicy models InvalidPolicyDocument. A statement whose Resource is another rule's ARN than the Arn parameter is refused with HTTP 400, code InvalidPolicyDocument and the message '[RSLVR-00312] Invalid Policy' — entirely fixed text; both rules stay readable and no policy is stored.
Emulator: 200 with ReturnValue true.

Why (all nine): a client relying on these refusals to validate input gets a success and a mutated account — associations at reserved priorities, resources named in ways AWS forbids, invalid domains on firewall lists, duplicate rules per domain list, resources silently created under a replayed idempotency token (the exact case idempotency exists to catch, where AWS either returns the first resource or refuses, never mints a second), and resource policies that grant more than AWS permits. Every one of them makes the emulator's state unreachable on real AWS and hides a user error until a later call fails for an unrelated reason.
Fix: the input-validation and uniqueness layers of each named handler — AssociateFirewallRuleGroup (priority range), AssociateResolverRule (Name @pattern), UpdateFirewallDomains (AutoAllowlist DENY wildcard rule and domain validity), the shared CreatorRequestId/idempotency-token index behind CreateFirewallDomainList / CreateFirewallRuleGroup / CreateResolverQueryLogConfig, BatchCreateFirewallRule's per-entry domain-list uniqueness check, ListResolverDnssecConfigs' filter-key validation, and the policy-document validators of PutResolverQueryLogConfigPolicy and PutResolverRulePolicy.
Traces: the eleven check ids in trace_ids, attributed per cause above.

## Evidence
route53resolver.associate-firewall-rule-group-priority-at-ceiling-rejected:
  expected ('ValidationException', '[RSLVR-02017] The priority value you provided is reserved. Provide a number between "100" and "9900".' + Trace Id clause)
  actual: the request was expected to be refused but returned {'FirewallRuleGroupAssociation': {'Id': 'rslvr-frgassoc-...', 'Priority': 9900, 'Status': 'UPDATING', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

route53resolver.associate-resolver-rule-all-digit-name-rejected:
  expected ('ValidationException', "1 validation error detected: Value '8053' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)")
  actual: the request was accepted, expected a refusal: {'ResolverRuleAssociation': {'Id': 'rslvr-rrassoc-...', 'Name': '8053', 'Status': 'CREATING'}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

route53resolver.auto-allowlist-deny-wildcard-domain-rejected:
  expected ('ValidationException', '[RSLVR-02404] The DENY operation only accepts fully qualified domain names (no wildcards) for AutoAllowlist domain lists: <wildcard>.')
  actual: the request was expected to be refused but returned {'Id': 'rslvr-fdl-...', 'Status': 'COMPLETE', 'StatusMessage': 'Finished domain list update', ...} (HTTP 200)

route53resolver.update-firewall-domains-domain-length-bounds-rejected:
  expected ('ValidationException', '[RSLVR-02020] The request contains domains that aren’t valid. Example: "<255-char domain>.". Correct the domains and try again. ')
  actual: the update was accepted, answering {'Id': 'rslvr-fdl-...', 'Status': 'COMPLETE', 'StatusMessage': 'Finished domain list update', ...} (HTTP 200)

route53resolver.create-firewall-domain-list-reused-creator-request-id-with-other-name-rejected:
  expected ('ValidationException', '[RSLVR-02000] A creator request ID with this name already exists: "<first list id>". Enter a different name.')
  actual: the reused CreatorRequestId with another name was accepted: {'Id': 'rslvr-fdl-910a2dec89025cc1', 'Name': '<first name>', 'CreatorRequestId': '<token>', ...}

route53resolver.firewall-rule-group-creator-request-id-reused-with-another-name-rejected:
  expected ('ValidationException', '[RSLVR-02000] A creator request ID with this name already exists: "<first group id>". Enter a different name.' + Trace Id clause)
  actual: expected the create to be refused, it made {'Id': 'rslvr-frg-910a2dec89025cc1', 'Name': '<first name>', 'Status': 'COMPLETE', ...}

route53resolver.create-resolver-query-log-config-reused-token-with-other-name-rejected:
  expected ('ResourceExistsException', "[RSLVR-01101] The query logging configuration '<first config id>' with the CreatorRequestId '<token>' already exists." + Trace Id clause)
  actual: the call was expected to be refused but answered {'ResolverQueryLogConfig': {'Id': 'rqlc-5910a2dec89025cc1', 'Name': '<second name>', 'Status': 'CREATING', ...}} (HTTP 200)

route53resolver.batch-create-firewall-rule-reused-domain-list-entry-rejected:
  expected CreatedFirewallRules == [<good entry>] and one CreateErrors row (<dup entry>, 'ValidationException', '[RSLVR-02202] You can’t associate a rule with this DNS Firewall rule group "<group id>". It already has a rule associated with the domain list "<list id>".')
  actual: CreatedFirewallRules named ['sim2real-bcfr-good-...', 'sim2real-bcfr-dup-...'], expected only the good entry

route53resolver.list-resolver-dnssec-configs-filter-value-length-bounds-rejected:
  request: ListResolverDnssecConfigs(Filters=[{'Name': 'ResourceId', 'Values': ['v']}])
  expected ('InvalidParameterException', '[RSLVR-01809] The filter key "ResourceId" is invalid.' + Trace Id clause)
  actual: the request was accepted, answering {'ResolverDnssecConfigs': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

route53resolver.put-query-log-config-policy-disallowed-action-rejected:
  expected (400, 'InvalidRequestException', '[RSLVR-00312] The specified IAM policy for sharing a query logging configuration with another AWS account is invalid.')
  actual: the request was accepted, answering {'ReturnValue': True, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

route53resolver.put-resolver-rule-policy-resource-naming-another-rule-rejected:
  expected ('InvalidPolicyDocument', '[RSLVR-00312] Invalid Policy')
  actual: the request was accepted, answering {'ReturnValue': True, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

## Steps to Reproduce
1. Priority ceiling: CreateVpc, CreateFirewallRuleGroup, then AssociateFirewallRuleGroup(..., Priority=9900) — accepted with 200 (AWS: ValidationException [RSLVR-02017]); then Priority=9899 must be accepted and settle.
2. All-digit name: CreateResolverRule(RuleType='SYSTEM'), then AssociateResolverRule(ResolverRuleId=<id>, VPCId=<vpc>, Name='8053') — accepted with 200 (AWS: ValidationException on the Name @pattern).
3. Wildcard DENY: CreateFirewallRuleGroup, CreateFirewallRule with FirewallRuleType={'AutoAllowlist': {...}}, ADD a wildcard and a host to the managed list, then UpdateFirewallDomains(Operation='DENY', Domains=[<wildcard>]) — accepted with 200 (AWS: ValidationException [RSLVR-02404]).
4. Domain length: CreateFirewallDomainList, UpdateFirewallDomains(Operation='ADD', Domains=[<254-char domain>]) (stored, with trailing period), then the same with a 255-character domain — accepted with 200 (AWS: ValidationException [RSLVR-02020]).
5. Token reuse: CreateFirewallDomainList(CreatorRequestId=T, Name=A) then (CreatorRequestId=T, Name=B); CreateFirewallRuleGroup(CreatorRequestId=T2, Name=A) then (CreatorRequestId=T2, Name=B); CreateResolverQueryLogConfig(CreatorRequestId=T3, Name=A, DestinationArn=<s3 arn>) then (CreatorRequestId=T3, Name=B) — all three second calls answer 200 (AWS: ValidationException [RSLVR-02000] for the first two, ResourceExistsException [RSLVR-01101] for the third).
6. Duplicate domain-list rule: CreateFirewallRule on (group, listU), then BatchCreateFirewallRule with one entry on a fresh list and one on listU — both are created (AWS: only the fresh one, with a CreateErrors row [RSLVR-02202] for the other).
7. Filter key: ListResolverDnssecConfigs(Filters=[{'Name':'ResourceId','Values':['v']}]) — 200 with [] (AWS: InvalidParameterException [RSLVR-01809]).
8. Query-log policy: CreateResolverQueryLogConfig, then PutResolverQueryLogConfigPolicy with a statement granting route53resolver:DeleteResolverQueryLogConfig — 200 ReturnValue true (AWS: InvalidRequestException [RSLVR-00312]; GetResolverQueryLogConfigPolicy then AccessDeniedException [RSLVR-01600]).
9. Rule policy: create two SYSTEM resolver rules, PutResolverRulePolicy(Arn=<rule A arn>, ResolverRulePolicy=<statement whose Resource is rule B's arn>) — 200 ReturnValue true (AWS: InvalidPolicyDocument '[RSLVR-00312] Invalid Policy').
10. Replay: run_behavioral_suite and re-run the eleven checks in trace_ids.
