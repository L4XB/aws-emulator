Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.create-policy-from-unknown-generation-asset-rejected bedrock-agentcore-control.policy-generation-asset-becomes-active-policy bedrock-agentcore-control.policy-generation-summary-and-assets-follow-start
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|StartPolicyGeneration|NotImplemented
Issue-Commit: 288f91d8f030ba0bd6f731014e881f174e211a5e

# Implement bedrock-agentcore-control StartPolicyGeneration: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `288f91d8f030ba0bd6f731014e881f174e211a5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPolicyGeneration

## Description
`StartPolicyGeneration` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/start_policy_generation.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `StartPolicyGeneration` call, so each one unblocks only when `StartPolicyGeneration` works: `bedrock-agentcore-control.create-policy-from-unknown-generation-asset-rejected`, `bedrock-agentcore-control.policy-generation-asset-becomes-active-policy`, `bedrock-agentcore-control.policy-generation-summary-and-assets-follow-start`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/start_policy_generation.rs`. Replaying the corpus, the emulator refused the `StartPolicyGeneration` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the StartPolicyGeneration operation: operation StartPolicyGeneration is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the bedrock-agentcore-control emulator
Call StartPolicyGeneration and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
