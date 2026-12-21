Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.process-payment-ignores-unmodelled-connector-id-member bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow
Issue-Key: bedrock-agentcore.process-payment-ignores-unmodelled-connector-id-member|run#22|AssertionError|assert control_answer == expected, f"the modelled body answered {control_answer!r}"
Issue-Key: bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow|run#32|AssertionError|assert (code, message) == ("AccessDeniedException", expected), (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Implement bedrock-agentcore ProcessPayment: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ProcessPayment

## Description
`ProcessPayment` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/process_payment.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ProcessPayment` call, so each one unblocks only when `ProcessPayment` works: `bedrock-agentcore.process-payment-ignores-unmodelled-connector-id-member`, `bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/process_payment.rs`. Replaying the corpus, the emulator refused the `ProcessPayment` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_bedrock_agentcore_process_payment_ignores_unmodelled_connector_id_member.py", line 181, in run
    assert control_answer == expected, f"the modelled body answered {control_answer!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: the modelled body answered ('NotImplemented', 'operation ProcessPayment is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the bedrock-agentcore emulator
Call ProcessPayment and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
