Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.save-browser-session-profile-records-active-session-on-profile bedrock-agentcore.save-browser-session-profile-rejects-stopped-session
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|SaveBrowserSessionProfile|NotImplemented
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: cc5b21d59ad33c046c8c89129ad30880f4460bda

# Implement bedrock-agentcore SaveBrowserSessionProfile: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cc5b21d59ad33c046c8c89129ad30880f4460bda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SaveBrowserSessionProfile

## Description
`SaveBrowserSessionProfile` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/save_browser_session_profile.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `SaveBrowserSessionProfile` call, so each one unblocks only when `SaveBrowserSessionProfile` works: `bedrock-agentcore.save-browser-session-profile-records-active-session-on-profile`, `bedrock-agentcore.save-browser-session-profile-rejects-stopped-session`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/save_browser_session_profile.rs`. Replaying the corpus, the emulator refused the `SaveBrowserSessionProfile` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SaveBrowserSessionProfile operation: operation SaveBrowserSessionProfile is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the bedrock-agentcore emulator
Call SaveBrowserSessionProfile and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
