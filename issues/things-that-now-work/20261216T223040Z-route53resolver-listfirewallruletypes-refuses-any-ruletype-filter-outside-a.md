Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.list-firewall-rule-types-rule-type-over-128-characters-rejected route53resolver.list-firewall-rule-types-filter-and-page-size-past-max-rejected route53resolver.list-firewall-rule-types-omits-auto-allowlist-batch-create-accepts route53resolver.auto-allowlist-rule-builds-though-rule-types-never-list-it
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListFirewallRuleTypes|ValidationException
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# route53resolver ListFirewallRuleTypes refuses any RuleType filter outside a hard-coded set instead of filtering by a free-form string and enforcing its 128-character bound

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
REOPENS 20261209T184227Z-route53resolver-listfirewallruletypes-stub.md: its fix left the call refused.

Cause 1 of 1: ListFirewallRuleTypes validates the RuleType filter against a hard-coded four-value set and raises ValidationException for anything else, so a request AWS answers 200 to is refused. Failing check ids: route53resolver.list-firewall-rule-types-rule-type-over-128-characters-rejected, route53resolver.list-firewall-rule-types-filter-and-page-size-past-max-rejected, route53resolver.list-firewall-rule-types-omits-auto-allowlist-batch-create-accepts, route53resolver.auto-allowlist-rule-builds-though-rule-types-never-list-it.

AWS: Smithy (route53resolver): ListFirewallRuleTypes.RuleType targets RuleTypeName, a string with @length min 0 max 128 — it is NOT an enum, so the only input constraint on it is that length. A RuleType that names no variant (for example "AutoAllowlist", or a 128-character string) is a legal filter that matches nothing: the call answers HTTP 200 with FirewallRuleTypes []. Only a value past the bound is refused, and then with the standard constraint message: HTTP 400, code ValidationException, message "1 validation error detected: Value '<value>' at 'ruleType' failed to satisfy constraint: Member must have length less than or equal to 128" — fixed text "1 validation error detected: Value '", "' at 'ruleType' failed to satisfy constraint: Member must have length less than or equal to "; variable parts: the submitted value and the bound 128 from the model.
Emulator: every one of these requests is refused with HTTP 400, code ValidationException and the message 'RuleType must be one of ["FirewallAdvancedContentCategory", "FirewallAdvancedThreatCategory", "DnsThreatProtection", "PartnerThreatProtection"]' — a message AWS never emits, in place of both the empty 200 page and the length-constraint refusal.
Why: paginating or filtering the rule-type catalogue by any value the emulator's list does not contain raises instead of returning an empty page, so a client that probes for a variant (the documented way to discover whether a rule-type family such as AutoAllowlist is offered) crashes; and the real 128-character bound is never reported, so a client cannot learn the actual constraint. Three further checks never reach their AutoAllowlist rule-building assertions at all because this call aborts them.
Fix: the ListFirewallRuleTypes handler's input validation — drop the enum membership check, enforce only RuleTypeName's @length max 128 with the standard constraint message, and answer 200 with an empty FirewallRuleTypes list for a well-formed filter that matches no variant. The open issue 20261215T031726Z-route53resolver-listfirewallruletypes-omits-the-partnerthreatprotection-rule-type-family.md concerns which variants the listing CONTAINS and does not cover this refusal of the filter itself.
Traces: the four check ids above.

## Evidence
route53resolver.list-firewall-rule-types-rule-type-over-128-characters-rejected and route53resolver.list-firewall-rule-types-filter-and-page-size-past-max-rejected:
  request: ListFirewallRuleTypes(RuleType='FirewallAdvancedContentCategory' + 'z'*98)  (129 characters)
  expected: 400 ValidationException "1 validation error detected: Value '<129-char value>' at 'ruleType' failed to satisfy constraint: Member must have length less than or equal to 128"
  then ListFirewallRuleTypes(RuleType=<the same value truncated to 128>) -> 200 with FirewallRuleTypes []
  actual: botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the ListFirewallRuleTypes operation: RuleType must be one of ["FirewallAdvancedContentCategory", "FirewallAdvancedThreatCategory", "DnsThreatProtection", "PartnerThreatProtection"]

route53resolver.list-firewall-rule-types-omits-auto-allowlist-batch-create-accepts and route53resolver.auto-allowlist-rule-builds-though-rule-types-never-list-it:
  request: ListFirewallRuleTypes(RuleType='AutoAllowlist', MaxResults=100)
  expected: 200 with FirewallRuleTypes [] (the variant is not listed, but the filter is legal)
  actual: the same ValidationException 'RuleType must be one of [...]', which aborts the check before any AutoAllowlist rule is created.

## Steps to Reproduce
1. route53resolver:ListFirewallRuleTypes(RuleType='AutoAllowlist'): the emulator raises ValidationException 'RuleType must be one of ["FirewallAdvancedContentCategory", "FirewallAdvancedThreatCategory", "DnsThreatProtection", "PartnerThreatProtection"]'. AWS answers 200 with FirewallRuleTypes [].
2. route53resolver:ListFirewallRuleTypes(RuleType=<any 128-character string>): same wrong refusal; AWS answers 200 with FirewallRuleTypes [].
3. route53resolver:ListFirewallRuleTypes(RuleType=<any 129-character string>): the emulator raises the same 'must be one of' message; AWS raises ValidationException "1 validation error detected: Value '<value>' at 'ruleType' failed to satisfy constraint: Member must have length less than or equal to 128".
4. Control: ListFirewallRuleTypes(RuleType='FirewallAdvancedContentCategory', MaxResults=100) must answer 200 with only that variant's rows, each carrying a Value.
5. Replay: run_behavioral_suite and re-run the four checks in trace_ids.
