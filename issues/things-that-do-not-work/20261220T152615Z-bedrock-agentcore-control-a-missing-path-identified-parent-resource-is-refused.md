Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-rate-limit-list-paging-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-rate-limit-list-paging-edges bedrock-agentcore-control-payment-error-paths
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListGatewayRateLimits|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListGatewayRateLimits|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|ListGatewayRateLimits|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreatePaymentConnector|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 69bf34eaf6d6dcf0feca6ba9ce3b181294131f36

# A missing path-identified parent resource is refused 400 ValidationException instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `69bf34eaf6d6dcf0feca6ba9ce3b181294131f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayRateLimits, CreatePaymentConnector

## Description
Two net-new causes, one root cause: when the resource named by an httpLabel path member does not exist AND some other part of the request is also objectionable, the emulator validates the other part first and answers 400 ValidationException about it, where AWS resolves the path resource first and answers 404 ResourceNotFoundException about the missing parent. The status, the error code and the message all diverge.

Cause 1 of 2 — ListGatewayRateLimits, fixture bedrock-agentcore-control-gateway-rate-limit-list-paging-edges#task#4. AWS: Smithy models GET /gateways/{gatewayIdentifier}/rate-limits with gatewayIdentifier @required @httpLabel (pattern ^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$) and errors ResourceNotFoundException (404) and ValidationException (400); a request whose gatewayIdentifier names no gateway is refused 404 ResourceNotFoundException with the message "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier." — that sentence is entirely fixed text for this error class (the only variable element is the resource noun, "gateway"). Emulator: 400 with x-amzn-errortype ValidationException and the message "The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it." — it judges the pagination token before it ever looks for the gateway, so a request against a non-existent gateway is reported as a paging-token problem.

Cause 2 of 2 — CreatePaymentConnector, fixture bedrock-agentcore-control-payment-error-paths#task#4. AWS: Smithy models POST /payments/managers/{paymentManagerId}/connectors (success 202) with paymentManagerId @required @httpLabel and errors ResourceNotFoundException (404) and ValidationException (400); naming a payment manager that does not exist is refused 404 ResourceNotFoundException with the message "Payment manager not found: managerId=<paymentManagerId>" — fixed text "Payment manager not found: managerId=" plus the paymentManagerId taken from the request path (recorded: missingmgr-aaaaaaaaaa). Emulator: 400 ValidationException "credentialProviderArn does not reference an existing payment credential provider", refusing on the body's credentialProviderConfigurations reference instead of on the absent manager the path names.

Why: these are different error classes with different client contracts. ResourceNotFoundException is the signal a client uses to create-if-missing, to stop retrying, or to tell its user that the gateway/payment manager is gone; ValidationException tells it the REQUEST is malformed and must be rewritten. An SDK caller that catches ResourceNotFoundException sees nothing to catch, retries the "invalid" request forever or surfaces a bogus complaint about a nextToken or a credential-provider ARN that is not actually the problem. The 400-vs-404 split also changes retry classification in generated clients.

Fix: the ordering of existence resolution against request validation in the two handlers — services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_gateway_rate_limits.rs (resolve gatewayIdentifier before decoding/validating nextToken) and src/ops/create_payment_connector.rs (resolve paymentManagerId before validating credentialProviderConfigurations). Both must raise ResourceNotFoundException with AWS's message template for the missing path resource.

Traces: bedrock-agentcore-control-gateway-rate-limit-list-paging-edges#task#4; bedrock-agentcore-control-payment-error-paths#task#4.

## Evidence
Cause 1 — ListGatewayRateLimits: status expected 404, got 400; $.message expected "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier.", got "The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it."; $headers.x-amzn-errortype expected a 404-shaped error (ResourceNotFoundException), got "ValidationException".

Cause 2 — CreatePaymentConnector: status expected 404, got 400; $.message expected "Payment manager not found: managerId=missingmgr-aaaaaaaaaa", got "credentialProviderArn does not reference an existing payment credential provider"; $headers.x-amzn-errortype expected a 404-shaped error, got "ValidationException". ("missingmgr-aaaaaaaaaa" is this recording's paymentManagerId filling the template's variable part.)

## Steps to Reproduce
1. Boot the emulator and point a bedrock-agentcore-control client at it.
2. Cause 1: ListGatewayRateLimits(gatewayIdentifier=<a well-formed gateway id that was never created>, nextToken=<any token not issued by this emulator>).
   Expected: 404 ResourceNotFoundException "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier."
   Actual: 400 ValidationException about the nextToken.
3. Cause 2: CreatePaymentConnector(paymentManagerId=<a well-formed manager id that was never created>, name=<name>, type=<a modeled PaymentConnectorType>, credentialProviderConfigurations=[{credentialProviderArn: <an ARN of no existing payment credential provider>}]).
   Expected: 404 ResourceNotFoundException "Payment manager not found: managerId=<paymentManagerId>".
   Actual: 400 ValidationException "credentialProviderArn does not reference an existing payment credential provider".
