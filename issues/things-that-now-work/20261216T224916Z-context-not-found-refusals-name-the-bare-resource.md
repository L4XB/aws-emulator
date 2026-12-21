Issue-Source: trace-sweep-divergence
Issue-Trace: context-agent-context-missing-and-invalid-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-agent-context-missing-and-invalid-refusals context-agent-context-refusals context-connection-request-envelopes
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|CreateAgentContext|4xx->4xx|$.message
Issue-Key: context|CreateAgentContext|4xx->4xx|$.resourceId
Issue-Key: context|GetAgentContext|4xx->4xx|$.message
Issue-Key: context|DeleteAgentContext|4xx->4xx|$.message
Issue-Key: context|GetConnection|4xx->4xx|$.message
Issue-Related: 20261216T224916Z-context-validationexception-messages-interpolate-the-rejected-value-and.md
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 88832b8d892dd10fdfacbb9ce63c015d952cda8a

# context not-found refusals name the bare resource id instead of its ARN and reword the message (6 causes)

> _Note: this issue was identified against the code base at commit `88832b8d892dd10fdfacbb9ce63c015d952cda8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentContext

## Description
The context emulator refuses missing/unreferenceable resources with the correct status (404) and the correct error shape (ResourceNotFoundException), but it composes the refusal text from its own template - "<Resource> <id> not found." - instead of AWS's, and it populates ResourceNotFoundException.resourceId with the bare id where AWS populates the resource ARN. One validation refusal (Cause 2) is likewise reworded. All 6 causes sit in the same place: the context service's error-construction helper for resource lookups and its CreateAgentContext input validation.

AWS's template for the agent-context lookup failure is "Agent context not found: <agentContextArn>": the fixed text is "Agent context not found: " and the variable part is the fully-qualified ARN of the requested context, built from the emulator's partition/region/account and the identifier the request supplied (the model lets the caller pass either a bare id or an ARN - AgentContextIdentifier @pattern ^(arn:(aws|aws-cn|aws-us-gov):context:[a-z0-9\\-]{1,32}:\\d{12}:agent-context/)?[a-z0-9]+(-[a-z0-9]+)*$ - and AWS answers with the ARN form either way). Recorded account/region/id values below are examples filling that template, not requirements.

Cause 1 of 6: UpdateAgentContext against a missing agent context.
AWS: Smithy: UpdateAgentContext errors include ResourceNotFoundException httpError 404, whose members are message (required), resourceId and resourceType. Recorded response: 404, message "Agent context not found: arn:aws:context:<region>:<account>:agent-context/<id>".
Emulator: 404, message "Agent context <id> not found." - different word order, trailing period, and the bare id in place of the ARN.
Why: a client that parses the ARN out of the refusal (to report which resource in which account/region was missing) gets nothing parseable, and any assertion on AWS's sentence fails.
Fix: the context service's ResourceNotFoundException construction for agent-context lookups - render the identifier as its ARN and use AWS's sentence.
Traces: context-agent-context-missing-and-invalid-refusals#task#1.

Cause 2 of 6: CreateAgentContext with an empty connectionMappings list.
AWS: Smithy says connectionMappings is required with @length min 0 max 20, so the at-least-one-entry rule is recorded behavior only. Recorded response: 400 ValidationException, message "connectionMappings must contain at least 1 entry on CreateAgentContext." - fixed text "<member> must contain at least <n> entry on <Operation>.", with the member name, the minimum and the operation name as its variable parts.
Emulator: 400 with "CreateAgentContext requires at least one connection mapping." - a re-worded sentence that names no member.
Why: the refusal no longer tells a client which input member to fix in machine-readable form.
Fix: CreateAgentContext's input validation.
Traces: context-agent-context-refusals#task#2.

Cause 3 of 6: CreateAgentContext whose connectionMappings reference a connection that does not exist - message AND resourceId diverge.
AWS: ResourceNotFoundException 404 (modelled on CreateAgentContext). Recorded: message "Connection does not exist or is not accessible: arn:aws:context:<region>:<account>:connection/<connectionId>" and $.resourceId set to that same connection ARN. Fixed text "Connection does not exist or is not accessible: "; the variable part is the connection ARN. Note AWS deliberately does not distinguish absent from inaccessible here.
Emulator: message "Connection <connectionId> not found." and $.resourceId "<connectionId>" (bare id).
Why: a client reading resourceId to retry or report against the referenced connection receives an id where the API contract (ResourceNotFoundException.resourceId, "The ID of the resource that was not found") is populated by AWS with the ARN; and the message leaks a not-found/no-access distinction AWS does not make.
Fix: the same error-construction helper, plus the connection-reference check inside CreateAgentContext.
Traces: context-agent-context-refusals#task#3.

Cause 4 of 6: GetAgentContext against a missing agent context.
AWS: ResourceNotFoundException 404, message "Agent context not found: <agentContextArn>".
Emulator: 404, "Agent context <id> not found."
Fix: same helper (the cluster also covers a second GetAgentContext step, so the fault is in the shared path, not one handler).
Traces: context-agent-context-refusals#task#4 (cluster also covers context-agent-context-refusals#task#6).

Cause 5 of 6: DeleteAgentContext against a missing agent context.
AWS: ResourceNotFoundException 404, message "Agent context not found: <agentContextArn>".
Emulator: 404, "Agent context <id> not found."
Fix: same helper.
Traces: context-agent-context-refusals#task#5.

Cause 6 of 6: GetConnection against a missing connection.
AWS: Smithy: GetConnection errors include ResourceNotFoundException 404. Recorded: 404, message "Connection not found: <connectionId>" - fixed text "Connection not found: " followed by the identifier exactly as the request supplied it (here the bare id, not an ARN - so the connection-lookup refusal echoes the caller's identifier while the agent-context one in Causes 1/4/5 is ARN-qualified).
Emulator: 404, "Connection <connectionId> not found."
Fix: same helper, connection branch.
Traces: context-connection-request-envelopes#task#3.

No open issue covers the context service.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 6 mismatch clusters, all verdict=mismatch with expected_status == actual_status (status and error shape correct, body members diverging):
- context-agent-context-missing-and-invalid-refusals#task#1 UpdateAgentContext 404->404: $.message expected "Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/ac-sim2real-probe-ctx-3b4da5160a8d", got "Agent context ac-sim2real-probe-ctx-3b4da5160a8d not found.".
- context-agent-context-refusals#task#2 CreateAgentContext 400->400: expected "connectionMappings must contain at least 1 entry on CreateAgentContext.", got "CreateAgentContext requires at least one connection mapping.".
- context-agent-context-refusals#task#3 CreateAgentContext 404->404: $.message expected "Connection does not exist or is not accessible: arn:aws:context:us-west-2:000000000000:connection/conn-sim2real-probe-5b12f794", got "Connection conn-sim2real-probe-5b12f794 not found."; $.resourceId expected the same ARN, got "conn-sim2real-probe-5b12f794".
- context-agent-context-refusals#task#4 (cluster also covers #task#6) GetAgentContext 404->404: expected "Agent context not found: arn:aws:context:us-west-2:000000000000:agent-context/sim2real-probe-ctx-missing-fc33c4d1", got "Agent context sim2real-probe-ctx-missing-fc33c4d1 not found.".
- context-agent-context-refusals#task#5 DeleteAgentContext 404->404: same expected/actual pair as above.
- context-connection-request-envelopes#task#3 GetConnection 404->404: expected "Connection not found: conn-1507162fb3feedff4caf682c11fd910d", got "Connection conn-1507162fb3feedff4caf682c11fd910d not found.".
Model evidence: smithy_query on services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json - ResourceNotFoundException (httpError 404) carries message (required), resourceId ("The ID of the resource that was not found") and resourceType; AgentContextIdentifier/ConnectionIdentifier accept either a bare id or the matching ARN; CreateAgentContext.connectionMappings is required with @length min 0 max 20 (the at-least-one rule is recorded behavior only).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Inspect the refusal bodies of: context-agent-context-missing-and-invalid-refusals step task#1; context-agent-context-refusals steps task#2, task#3, task#4, task#5 (and task#6); context-connection-request-envelopes step task#3.
4. Each returns the expected status (404, or 400 for the CreateAgentContext connectionMappings check) and the expected error shape, but $.message uses the emulator's "<Resource> <id> not found." wording instead of AWS's "Agent context not found: <arn>" / "Connection does not exist or is not accessible: <arn>" / "Connection not found: <id>", and in the CreateAgentContext connection-reference case $.resourceId holds the bare connection id instead of the connection ARN.
