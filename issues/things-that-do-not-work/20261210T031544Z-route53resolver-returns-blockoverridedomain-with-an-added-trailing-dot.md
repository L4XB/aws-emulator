Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-batch-update-firewall-rule-out-of-bounds-rejected
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-batch-update-firewall-rule-out-of-bounds-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|BatchUpdateFirewallRule|2xx->2xx|$.UpdatedFirewallRules[*].BlockOverrideDomain
Issue-Key: route53resolver|ListFirewallRules|2xx->2xx|$.FirewallRules[*].BlockOverrideDomain
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# route53resolver returns BlockOverrideDomain with an added trailing dot on firewall rule reads

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchUpdateFirewallRule

## Description
Two wire divergences from one fault: the emulator normalizes FirewallRule.BlockOverrideDomain into a fully-qualified name by appending a trailing dot, while AWS returns the value exactly as the caller submitted it. Both causes must be closed before this issue is submitted.

=== Cause 1 of 2: BatchUpdateFirewallRule returns BlockOverrideDomain with a trailing dot appended ===
AWS: Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json) defines FirewallRule.BlockOverrideDomain as BlockOverrideDomain @length 1-255, 'The custom DNS record to send back in response to the query. Used for the rule action BLOCK with a BlockResponse setting of OVERRIDE' — no pattern and no normalization trait. Recorded behavior: AWS echoes the stored value VERBATIM, i.e. the domain exactly as it was supplied when the rule was created or updated, with no trailing dot added (unlike resolver-rule DomainName, which AWS does return fully qualified).
Emulator: BatchUpdateFirewallRule answers 200 but $.UpdatedFirewallRules[0].BlockOverrideDomain carries an extra trailing '.' relative to the submitted value (replay: expected 'blocked.example.com', got 'blocked.example.com.').
Why: the override domain is a value clients compare against their own configuration — drift detection, idempotent re-apply loops and infrastructure-as-code reconcilers diff the returned string against the one they sent. An added dot makes every read look like a change, causing spurious updates, and a client that feeds the value straight back into another API that does not accept a root-labelled name fails.
Fix: the firewall-rule state/serializer in the route53resolver crate must store and emit BlockOverrideDomain as submitted; the trailing-dot qualification applied to resolver-rule DomainName must not be applied to this member.
Traces: route53resolver-batch-update-firewall-rule-out-of-bounds-rejected#task#6.

=== Cause 2 of 2: ListFirewallRules returns the same trailing-dot-qualified BlockOverrideDomain ===
AWS: ListFirewallRules returns FirewallRule records with BlockOverrideDomain exactly as stored — the same verbatim value as the update response.
Emulator: $.FirewallRules[0].BlockOverrideDomain likewise carries the appended trailing dot, so the divergence is in the stored/serialized value and is visible on every read path, not only on the update response.
Why: see Cause 1 — the listing is the path inventory and drift tooling reads most, so the mismatch is persistent rather than momentary.
Fix: same component as Cause 1; once the value is stored and serialized unmodified, both read paths agree.
Traces: route53resolver-batch-update-firewall-rule-out-of-bounds-rejected#task#7.

## Evidence
Trace set simparity-wire-aws-v1, 315/350 steps passed; both clusters are [mismatch] verdicts with empty stub_path and no owning issue.

Cause 1 — route53resolver-batch-update-firewall-rule-out-of-bounds-rejected#task#6 (BatchUpdateFirewallRule, 200->200): $.UpdatedFirewallRules[0].BlockOverrideDomain value_mismatch — expected 'blocked.example.com', got 'blocked.example.com.' (the domain itself is the fixture's value; the requirement is that the returned string equals the submitted one, with no appended root label).
Cause 2 — route53resolver-batch-update-firewall-rule-out-of-bounds-rejected#task#7 (ListFirewallRules, 200->200): $.FirewallRules[0].BlockOverrideDomain value_mismatch — same appended trailing dot.

Model evidence (smithy_query query='shape' shape='FirewallRule'): BlockOverrideDomain targets BlockOverrideDomain @length 1-255 with no pattern, no trailing-dot requirement and no normalization trait; nothing in the model authorizes rewriting the submitted value.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, and replay trace set simparity-wire-aws-v1.
2. Or by hand with a botocore route53resolver client: create a firewall domain list and a firewall rule group, then create_firewall_rule(..., Action='BLOCK', BlockResponse='OVERRIDE', BlockOverrideDomain='blocked.example.com', BlockOverrideDnsType='CNAME', BlockOverrideTtl=<ttl>).
3. Call batch_update_firewall_rule (or update_firewall_rule) against that rule and read UpdatedFirewallRules[0].BlockOverrideDomain — it comes back with a trailing dot instead of the submitted value (Cause 1).
4. Call list_firewall_rules(FirewallRuleGroupId=<group>) and read FirewallRules[0].BlockOverrideDomain — same trailing dot (Cause 2).
5. Re-replay these fixture steps to confirm the fix: route53resolver-batch-update-firewall-rule-out-of-bounds-rejected#task#6 and #task#7.
