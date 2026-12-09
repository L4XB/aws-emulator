Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.listed-content-category-builds-a-firewall-rule route53resolver.unlisted-content-category-firewall-rule-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListFirewallRuleTypes|NotImplemented
Issue-Commit: e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2

# Implement route53resolver ListFirewallRuleTypes: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
`ListFirewallRuleTypes` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-route53resolver-route53resolver/src/ops/list_firewall_rule_types.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListFirewallRuleTypes` call, so each one unblocks only when `ListFirewallRuleTypes` works: `route53resolver.listed-content-category-builds-a-firewall-rule`, `route53resolver.unlisted-content-category-firewall-rule-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-route53resolver-route53resolver/src/ops/list_firewall_rule_types.rs`. Replaying the corpus, the emulator refused the `ListFirewallRuleTypes` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListFirewallRuleTypes operation: operation ListFirewallRuleTypes is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the route53resolver emulator
Call ListFirewallRuleTypes and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
