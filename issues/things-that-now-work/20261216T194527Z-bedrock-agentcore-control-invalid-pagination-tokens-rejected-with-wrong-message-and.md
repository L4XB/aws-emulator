Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-browser-profile-list-page-bounds-edge
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-browser-profile-list-page-bounds-edge bedrock-agentcore-control-browsers-list-page-size-and-token-edges list-agent-runtime-endpoints-page-bound-edges list-agent-runtimes-page-bound-edges bacc-gateway-targets-paging-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListBrowserProfiles|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListBrowsers|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListAgentRuntimeEndpoints|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListAgentRuntimes|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListGatewayTargets|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListGatewayTargets|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|ListGatewayTargets|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Invalid pagination tokens rejected with wrong message and wrong error class

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBrowsers

## Description
When a list operation is handed a nextToken the service did not issue, AWS answers 400 ValidationException with one fixed sentence; the emulator invents its own wording per handler, and on one operation it misclassifies the failure entirely as 404 ResourceNotFoundException. 5 causes, one shared pagination-token check.

AWS (causes 1-4): recorded behavior only for the wording; Smithy declares ValidationException @httpError 400 on each of these paginated operations (nextToken @length 1..2048, @pattern ^\\S*$). Recorded response: 400 ValidationException with $.message exactly "The pagination token is invalid or expired. Please start a new request without the token to get the first page of results." The whole sentence is fixed text - it carries no value from the request or from state.

Cause 1 of 5 - ListBrowserProfiles with a foreign nextToken.
Emulator: 400 with $.message "nextToken is not a token this service issued".
Why: the message is a wire requirement; a client that surfaces or matches the service's pagination-token diagnostic sees text AWS never emits, and localised/operator tooling keyed on that sentence misses the condition.
Fix: the shared pagination-token validation in the list handlers - emit AWS's single fixed sentence.
Traces: bedrock-agentcore-control-browser-profile-list-page-bounds-edge#task#4.

Cause 2 of 5 - ListBrowsers with a foreign nextToken.
Emulator: 400 with $.message "nextToken is not a token this service issued".
Why / Fix: as cause 1.
Traces: bedrock-agentcore-control-browsers-list-page-size-and-token-edges#task#6.

Cause 3 of 5 - ListAgentRuntimeEndpoints with a foreign nextToken.
Emulator: 400 with $.message "nextToken: must be a nextToken returned by a previous ListAgentRuntimeEndpoints call" - a third, operation-specific wording.
Why / Fix: as cause 1; this handler does not even share the emulator's own wording, so the message is per-handler ad hoc.
Traces: list-agent-runtime-endpoints-page-bound-edges#task#4.

Cause 4 of 5 - ListAgentRuntimes with a foreign nextToken.
Emulator: 400 with $.message "nextToken is not a token this service issued".
Why / Fix: as cause 1.
Traces: list-agent-runtimes-page-bound-edges#task#4.

Cause 5 of 5 - ListGatewayTargets with a foreign nextToken: wrong status AND wrong error class.
AWS: Smithy: ListGatewayTargets declares ValidationException (400) and ResourceNotFoundException (404); nextToken is TargetNextToken @length 1..2048 @pattern ^\\S*$. Recorded response: 400 with $.message "The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it." - entirely fixed text for this operation.
Emulator: 404 with x-amzn-errortype ResourceNotFoundException and $.message "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier." - it resolves the token as though it named a gateway, so an existing gateway is reported absent.
Why: the client sees the GATEWAY as deleted rather than its page cursor as stale; paginating code aborts the whole resource walk (and 404-on-gateway drives cache invalidation / resource-gone handling) instead of restarting pagination.
Fix: the ListGatewayTargets handler's pagination-token path - reject an unknown token as ValidationException (400) with this operation's fixed message, before/instead of the gateway-lookup failure path.
Traces: bacc-gateway-targets-paging-bounds#task#4.

## Evidence
Cause 1 - ListBrowserProfiles, bedrock-agentcore-control-browser-profile-list-page-bounds-edge#task#4: both 400; $.message expected "The pagination token is invalid or expired. Please start a new request without the token to get the first page of results.", got "nextToken is not a token this service issued".
Cause 2 - ListBrowsers, bedrock-agentcore-control-browsers-list-page-size-and-token-edges#task#6: same expected sentence, got "nextToken is not a token this service issued".
Cause 3 - ListAgentRuntimeEndpoints, list-agent-runtime-endpoints-page-bound-edges#task#4: same expected sentence, got "nextToken: must be a nextToken returned by a previous ListAgentRuntimeEndpoints call".
Cause 4 - ListAgentRuntimes, list-agent-runtimes-page-bound-edges#task#4: same expected sentence, got "nextToken is not a token this service issued".
Cause 5 - ListGatewayTargets, bacc-gateway-targets-paging-bounds#task#4: status expected 400, got 404; $.message expected "The nextToken value that you provided is invalid or has expired. Get a new nextToken value and retry your request with it.", got "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier."; $headers.x-amzn-errortype got 'ResourceNotFoundException' where a 400 ValidationException body was expected.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Call ListBrowserProfiles / ListBrowsers / ListAgentRuntimes / ListAgentRuntimeEndpoints with a nextToken value that the emulator did not issue; read $.message of the resulting 400.
3. Call ListGatewayTargets on an EXISTING gateway with a foreign nextToken; observe HTTP 404 ResourceNotFoundException claiming the gateway does not exist instead of HTTP 400 ValidationException about the nextToken.
