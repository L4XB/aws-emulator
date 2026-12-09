Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53globalresolver.deploy-access-token-expiry-beyond-one-year-rejected cloudformation__route53globalresolver.deploy-access-token-reads-back-through-global-resolver-then-child-and-stack-delete cloudformation__route53globalresolver.deploy-dns-view-on-resolver-without-public-ips-rejected cloudformation__route53globalresolver.deploy-dns-view-reads-back-then-not-found-after-drop-and-stack-delete cloudformation__route53globalresolver.deploy-global-resolver-access-source-name-over-32-characters-rejected-on-update cloudformation__route53globalresolver.deploy-global-resolver-access-source-reads-back-updates-in-place-then-absent-after-delete cloudformation__route53globalresolver.deploy-global-resolver-firewall-rule-reads-back-then-goes-with-its-stack cloudformation__route53globalresolver.deploy-global-resolver-reads-back-through-route53globalresolver-then-absent cloudformation__route53globalresolver.deploy-global-resolver-single-region-rejected cloudformation__route53globalresolver.deploy-global-resolver-spanning-one-region-rejected cloudformation__route53globalresolver.deploy-global-resolver-with-a-single-region-rejected cloudformation__route53globalresolver.deploy-global-resolver-with-a-single-serving-region-rolls-back cloudformation__route53globalresolver.deploy-hosted-zone-association-reads-back-renames-and-detaches
Issue-Key: cloudformation__route53globalresolver|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation registers no AWS::Route53GlobalResolver::* resource type, so all thirteen global-resolver stacks are refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::Route53GlobalResolver::GlobalResolver, ::DnsView, ::AccessToken, ::AccessSource, ::FirewallDomainList or ::FirewallRule.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the global resolver, DNS views, access tokens/sources, firewall domain lists/rules and hosted-zone associations provisioned, read back, updated in place and removed with the stack, and the single-region and over-32-character cases refused by the service's own validation.
Emulator: every CreateStack carrying one of these types is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [...]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot provision Route 53 global resolver infrastructure through CloudFormation at all. The refusal happens during template validation, so not one of the thirteen behaviours — resolver/DNS-view/access-token/access-source/firewall-rule round trips, in-place updates, renames, detaches, the one-year token-expiry cap, the no-public-IPs refusal and the several single-region refusals — can be exercised.
Fix: the CloudFormation resource-type registry and the CreateStack/UpdateStack template-validation stage, plus AWS::Route53GlobalResolver::* provisioning handlers wired to the route53globalresolver service state.
Traces: all thirteen failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the global-resolver resources reach a terminal stack status.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Route53GlobalResolver::GlobalResolver]` and the variants adding `AWS::Route53GlobalResolver::DnsView`, `::AccessToken`, `::AccessSource`, `::FirewallDomainList, ::FirewallRule`.

## Steps to Reproduce
1. Replay the thirteen checks in trace_ids.
2. CreateStack with a template declaring an AWS::Route53GlobalResolver::GlobalResolver (optionally with a DnsView, AccessToken, AccessSource, FirewallDomainList or FirewallRule).
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
