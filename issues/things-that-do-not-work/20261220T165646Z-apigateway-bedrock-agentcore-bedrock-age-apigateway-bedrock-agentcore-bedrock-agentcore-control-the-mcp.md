Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage
Issue-Key: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage|run#34|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 53d9e38e4cacd6cefbc99a1cae7350cf928477c3

# apigateway__bedrock-agentcore__bedrock-agentcore-control: the MCP/CUSTOM HTTP-passthrough target scenario never settles — the check is killed at its 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `53d9e38e4cacd6cefbc99a1cae7350cf928477c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
One root cause.

Cause 1 of 1: the end-to-end flow "two HTTP passthrough gateway targets (protocolType MCP and CUSTOM) forward a gateway path to an IAM-authorized API Gateway REST stage, signed as the gateway's own role" never reaches a verdict against the emulator — the check is killed at its 60 s budget, so none of its assertions (target readiness, protocolType read-back, the out-of-set enum refusal, the target listing, or the data-plane POST through the gateway) are graded.

AWS: Smithy (bedrock-agentcore-control) — CreateGatewayTarget POST /gateways/{gatewayIdentifier}/targets/ returns 202; targetConfiguration is the TargetConfiguration union whose http.passthrough is PassthroughTargetConfiguration with required members endpoint (pattern ^https://...) and protocolType, an enum (PassthroughProtocolType) whose value set is MCP, A2A, INFERENCE, CUSTOM. The target's status is TargetStatus and progresses out of CREATING/UPDATING/SYNCHRONIZING to READY, readable with GetGatewayTarget (GET /gateways/{gatewayIdentifier}/targets/{targetId}/, 200). For the gateway data plane the recording shows the completed behavior: a SigV4-signed (service bedrock-agentcore) POST to <gatewayUrl host>/<target name>/<path> is forwarded to the configured passthrough endpoint and answers HTTP 200 with the stage's body, and the stage sees the caller as a session of the gateway's role (arn:<partition>:sts::<account>:assumed-role/<role name>/<session>); a passthrough target with a protocolType outside the enum is refused 400 ValidationException with the standard constraint sentence "1 validation error detected: Value '<value>' at 'targetConfiguration.http.passthrough.protocolType' failed to satisfy constraint: Member must satisfy enum value set: [A2A, CUSTOM, INFERENCE, MCP]" (fixed text is everything outside <value>, the member path and the value list; <value> and the member path come from the request, the list from the model).

Emulator: the whole scenario hangs — the replay reports only "Error: Check timed out after 60.0s" with no graded assertion. Hypothesis: the create/readiness or the gateway data-plane leg does not complete — either a gateway-target status that never leaves CREATING/SYNCHRONIZING (the check polls GetGatewayTarget every 2 s with a 300 s budget) or a signed POST through the published gatewayUrl that never answers 200 (the check retries 10 times with back-off up to 15 s), either of which exceeds the check's budget. Related open issue 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md reports that the gateway's HTTP passthrough path is not served at all and that gatewayUrl's host does not name the gateway; that issue is scoped to a Lambda-backed gateway and does not cover this API Gateway REST-stage passthrough flow.

Note on an adjacent open issue: 20261216T200854Z-apigateway-bedrock-agentcore-bedrock-age-apigateway-bedrock-agentcore-bedrock-agentcore-control-4-net.md lists this check id in its Issue-Trace-Ids, but its replay key for this check pins the enum-ordering AssertionError at run#28 ("assert rejected == (\"ValidationException\", _ENUM_REFUSAL)"). The check no longer reaches that assertion: it now dies as a timeout, so this failure mode is not covered by that key and the suite did not mark the check as owned.

Why: a client that creates MCP or CUSTOM HTTP passthrough targets in front of an IAM-authorized REST stage can neither observe the target becoming READY nor get a reply through the gateway — calls hang instead of returning the stage's response, and the whole authorization boundary (the gateway signing outbound as its own role, the stage seeing an assumed-role caller) is unverifiable. Any wait-for-READY or invoke loop a caller writes against AWS blocks indefinitely here.

Fix: the bedrock-agentcore-control gateway-target lifecycle (CreateGatewayTarget/GetGatewayTarget status progression for targetConfiguration.http.passthrough) and the bedrock-agentcore gateway data-plane handler that forwards /<target name>/<path> to the passthrough endpoint with GATEWAY_IAM_ROLE outbound credentials.

Traces: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage.

## Evidence
Expected: the check completes — both passthrough targets settle status READY and read back protocolType 'MCP'/'CUSTOM'; CreateGatewayTarget with protocolType 'GRPC' is refused 400 ValidationException "1 validation error detected: Value 'GRPC' at 'targetConfiguration.http.passthrough.protocolType' failed to satisfy constraint: Member must satisfy enum value set: [A2A, CUSTOM, INFERENCE, MCP]"; ListGatewayTargets lists exactly the two created target names; and a SigV4-signed POST to <gatewayUrl>/<target name>/echo answers HTTP 200 with the stage's body and a caller of the form arn:<partition>:sts::<account>:assumed-role/<role name>/<session>.

Actual: [mismatch] apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage — "Error: Check timed out after 60.0s". Nothing was graded; no status, error code or body was produced for any step of the flow.

(Service-heading note: the suite lists this check under the composite heading apigateway__bedrock-agentcore__bedrock-agentcore-control; get_bootstrap_status reports an empty pending set, so none of apigateway, bedrock-agentcore or bedrock-agentcore-control is awaiting bootstrap.)

## Steps to Reproduce
1. Create a REGIONAL REST API with a POST /echo method of authorizationType AWS_IAM, a MOCK integration and a response template echoing a marker, $context.resourcePath and $context.identity.userArn; deploy it to stage v1.
2. Create an IAM role trusted by bedrock-agentcore.amazonaws.com with an inline policy allowing execute-api:Invoke on arn:<partition>:execute-api:<region>:<account>:<apiId>/v1/POST/echo.
3. CreateGateway with authorizerType AWS_IAM and that roleArn; poll GetGateway until status leaves CREATING/UPDATING and assert READY.
4. For protocolType in {MCP, CUSTOM}: CreateGatewayTarget with targetConfiguration={"http":{"passthrough":{"endpoint":<stage invoke URL>,"protocolType":<proto>}}} and credentialProviderConfigurations=[{"credentialProviderType":"GATEWAY_IAM_ROLE","credentialProvider":{"iamCredentialProvider":{"service":"execute-api","region":<region>}}}]; poll GetGatewayTarget until the status leaves CREATING/UPDATING/SYNCHRONIZING and assert READY plus the protocolType read-back.
5. CreateGatewayTarget with protocolType 'GRPC' and read the ValidationException code and message.
6. ListGatewayTargets and compare the names.
7. SigV4-sign (service bedrock-agentcore) a POST of {"jsonrpc":"2.0","id":1,"method":"tools/list"} to <gatewayUrl host>/<target name>/echo and assert HTTP 200, the stage's marker/path, and an assumed-role caller of the gateway's role.
Observed: the replay never reaches a verdict and is killed at the 60 s budget.
