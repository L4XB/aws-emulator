Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|2xx->4xx|$.__wire_eventstream__
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|2xx->4xx|$headers.content-type
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|2xx->4xx|$headers.x-amzn-bedrock-agentcore-runtime-session-id
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|2xx->4xx|status
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|2xx->2xx|$.__wire_eventstream__[*].keys[*]
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|2xx->2xx|$.marks.accept-past-max
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|2xx->2xx|$.marks.both-at-max
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|2xx->2xx|$.marks.content-type-past-max
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# InvokeAgentRuntimeCommand refuses media types at and past the modeled 256-character bound and emits an extra contentDelta event

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntimeCommand

## Description
3 causes exercising the Content-Type/Accept length boundary of the runtime command path.

Cause 1 of 3: an over-long media-type header is refused instead of served.
  AWS: Smithy: InvokeAgentRuntimeCommand.contentType / .accept are httpHeader-bound MimeType members with @length 1..256; output is an event stream (contentType required, stream httpPayload @streaming) and the echo header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id. Recorded behavior: a request whose Content-Type (or Accept) exceeds 256 characters is ACCEPTED — HTTP 200, Content-Type 'application/vnd.amazon.eventstream', the runtime session id echoed in X-Amzn-Bedrock-AgentCore-Runtime-Session-Id, and one chunk carrying the keys ['contentStart', 'contentStop']. Hypothesis: AWS does not enforce header-bound length constraints server-side on this path.
  Emulator: HTTP 400 with Content-Type 'application/json', no event stream and no session-id header.
  Why: a client whose media type is long (parameterised vendor types) is refused outright where AWS runs the command, so the whole invocation fails rather than streaming.
  Fix: InvokeAgentRuntimeCommand handler/validation — stop rejecting on contentType/accept length.
  Traces: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length#task#8 (cluster also covers #task#9).

Cause 2 of 3: the accepted at-limit request streams an extra leading contentDelta event.
  AWS: Smithy: InvokeAgentRuntimeCommand output stream -> InvokeAgentRuntimeCommandStreamOutput (@streaming). Recorded behavior: for this command the first chunk's event keys are exactly ['contentStart', 'contentStop'].
  Emulator: HTTP 200, but the chunk's keys are ['contentDelta', 'contentStart', 'contentStop'] — a contentDelta event is emitted ahead of contentStart.
  Why: a consumer that drives a state machine off the event order sees content before the block it belongs to has started, and must either error or drop the event.
  Fix: the InvokeAgentRuntimeCommand event-stream serializer — emit contentStart before any contentDelta and only emit deltas the command produced.
  Traces: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length#task#7.

Cause 3 of 3: the follow-up InvokeAgentRuntime read-back reports none of the marks the command run should have left.
  AWS: Smithy: InvokeAgentRuntime (200, streaming payload). Recorded behavior: the probe agent returns a `marks` map recording each boundary case it was invoked with — 'both-at-max' => '256\n', 'content-type-past-max' => '257\n', 'accept-past-max' => '257\n' (the keys are the probe's case names; the values are the header lengths the agent observed, so the requirement is that a mark is present for each case, with the observed length).
  Emulator: HTTP 200 but all three marks are absent from the response body.
  Why: the refusals in cause 1 mean the agent never observed those requests, so state a client reads back after a boundary invocation is simply missing — the command's side effects are lost, not just its response.
  Fix: follows from cause 1 (the command must reach the runtime); verify the runtime-session state that backs the marks map is written per invocation.
  Traces: bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length#task#10.

## Evidence
task#8/#9: expected 200 with headers content-type='application/vnd.amazon.eventstream' and x-amzn-bedrock-agentcore-runtime-session-id set, body $.__wire_eventstream__=[{type:'chunk', keys:['contentStart','contentStop']}]; got 400 with content-type='application/json', no eventstream, no session-id header.
task#7: expected chunk keys ['contentStart','contentStop']; got ['contentDelta','contentStart','contentStop'].
task#10: expected $.marks['both-at-max']='256\n', $.marks['content-type-past-max']='257\n', $.marks['accept-past-max']='257\n'; all three missing (None).

## Steps to Reproduce
1. Replay fixture bedrock-agentcore-invoke-agent-runtime-command-media-type-past-max-length.
2. Step task#8 (and task#9) send Content-Type / Accept longer than 256 characters — expect 200 + eventstream, observe 400.
3. Step task#7 sends a 256-character media type — compare the event key order of the first chunk.
4. Step task#10 reads the agent's marks map back via InvokeAgentRuntime and compares it with the recording.
