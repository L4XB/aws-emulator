Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__iam.payment-manager-base-policy-scopes-workload-token-to-manager-name-prefix
Issue-Key: bedrock-agentcore__iam.payment-manager-base-policy-scopes-workload-token-to-manager-name-prefix|_until_not_denied#35|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__iam: the payment-manager base-policy workload-token scoping flow never settles — the check is killed at its 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePaymentManager

## Description
Cause 1 of 1: the scenario that checks a payment manager's base IAM policy scopes the issued workload token to the manager-name prefix reaches no verdict.
AWS: recorded behavior only — the recorded run completes: creating a payment manager materialises a base policy whose resource scope is the manager-name prefix, and a workload token issued under it is usable only within that scope.
Emulator: the check is killed at its 60 s budget with nothing graded, so some step of the create/attach/issue chain never settles.
Why: a client that waits on payment-manager creation or on its base policy before issuing a workload token hangs, and the token's resource scoping is unverifiable.
Fix: whichever step of payment-manager creation / base-policy materialisation does not settle.
Traces: bedrock-agentcore__iam.payment-manager-base-policy-scopes-workload-token-to-manager-name-prefix.

## Evidence
Error: Check timed out after 60.0s — no assertion was reached.

## Steps to Reproduce
1. CreatePaymentManager and wait for it to become usable.
2. Read the base IAM policy it materialises and issue a workload token under it.
3. Observe that the flow does not complete within 60 s.
