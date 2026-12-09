Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping
Issue-Key: apigatewayv2|CreateRoutingRule|NotFoundException
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# acm__apigateway__apigatewayv2: CreateRoutingRule refuses an existing custom domain name with NotFoundException 'Invalid domain name identifier specified'

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoutingRule

## Description
Cause 1 of 1: ApiGatewayV2 CreateRoutingRule cannot resolve a custom domain name that exists, so no routing rule can ever be created on it.
AWS: Smithy (apigatewayv2) CreateRoutingRule — creates a routing rule under POST /v2/domainnames/{DomainName}/routingrules; it resolves the domain name identifier from the path and answers the created rule (Priority, Conditions, Actions, RoutingRuleArn, RoutingRuleId). NotFoundException is modeled for a domain name the account does not hold; for a domain name that was just created and is readable through GetDomainName, the create succeeds. Recorded behaviour in the failing checks: the domain name is created first (and is readable), then CreateRoutingRule is expected to return a rule.
Emulator: every CreateRoutingRule on that domain is refused 404 NotFoundException with message 'Invalid domain name identifier specified', so both checks die on the first rule and the header-priority / base-path-mapping precedence behaviour behind it is never reached.
Why: routing rules are the documented way to send traffic arriving at one custom domain to different APIs by header or path. A client that creates a domain and then a rule is told the domain does not exist, which is self-contradictory state — the domain is simultaneously readable and unknown — and the whole routing-rule surface is unusable.
Emulator-side symptom to check first: the rule handler is almost certainly resolving the domain in a different store/namespace (or by a different key) than the one CreateDomainName wrote to, since GetDomainName on the same name succeeds in the same run.
Fix: the CreateRoutingRule handler's domain-name lookup (and the shared domain-name resolution used by the routingrules sub-resource) — resolve the {DomainName} path label against the same custom-domain state CreateDomainName/GetDomainName use, and reserve NotFoundException 'Invalid domain name identifier specified' for a name that genuinely is not held.
Traces: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping, acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping.

## Evidence
Behavioral suite: both checks listed under '### acm__apigateway__apigatewayv2', verdict [error], neither 'ALREADY FILED' nor 'OWNED by'.

acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping:
  botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the CreateRoutingRule operation: Invalid domain name identifier specified

acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping:
  botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the CreateRoutingRule operation: Invalid domain name identifier specified

In both runs the custom domain name had just been created in the same check (its creation did not raise), so the 404 is the emulator failing to resolve its own state, not a missing resource. Domain names and ids in the recordings are per-run values.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Import an ACM certificate, CreateDomainName for a REGIONAL custom domain, and confirm GetDomainName returns it.
3. Call apigatewayv2 CreateRoutingRule on that domain name with a header/base-path condition and an InvokeApi action. Expect the rule to be created (and later listed by ListRoutingRules); actual: 404 NotFoundException 'Invalid domain name identifier specified'.
