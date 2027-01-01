Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected bedrock-agentcore-control__iam.create-code-evaluator-needs-caller-lambda-get-function bedrock-agentcore-control__iam.create-code-interpreter-role-not-trusting-agentcore-rejected bedrock-agentcore-control__iam.create-gateway-without-pass-role-on-execution-role-denied bedrock-agentcore-control__iam.create-memory-execution-role-trusting-other-service-rejected bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity bedrock-agentcore-control__iam.forbid-guardrail-reading-response-context-rejected bedrock-agentcore-control__iam.sensitive-information-guardrail-condition-without-aggregation-rejected
Issue-Key: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected|_refused#10|AssertionError|raise AssertionError(f"CreateBrowser was expected to be refused but returned {resp.get('status')!r}")
Issue-Key: bedrock-agentcore-control__iam.create-code-evaluator-needs-caller-lambda-get-function|_first_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but CreateEvaluator succeeded: {result!r}")
Issue-Key: bedrock-agentcore-control__iam.create-code-interpreter-role-not-trusting-agentcore-rejected|run#8|AssertionError|raise AssertionError(
Issue-Key: bedrock-agentcore-control__iam.create-gateway-without-pass-role-on-execution-role-denied|_denial#19|AssertionError|raise AssertionError(f"CreateGateway was expected to be refused but returned {resp.get('status')!r}")
Issue-Key: bedrock-agentcore-control__iam.create-memory-execution-role-trusting-other-service-rejected|_refused#9|AssertionError|raise AssertionError(f"CreateMemory was expected to be refused but returned {resp['memory'].get('status')!r}")
Issue-Key: bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity|run#14|AssertionError|assert code == "AccessDeniedException", (
Issue-Key: bedrock-agentcore-control__iam.forbid-guardrail-reading-response-context-rejected|_refusal#30|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: bedrock-agentcore-control__iam.sensitive-information-guardrail-condition-without-aggregation-rejected|_refusal#29|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# Bedrock AgentCore control plane accepts Create* calls AWS refuses: execution roles are never validated, IAM/PassRole is never authorized, and invalid guardrail policy statements are stored

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBrowser

## Description
Three net-new root causes in the AgentCore control plane, all of which turn a refusal into an acceptance.

Cause 1 of 3: the execution role named on a Create* request is never checked for existence or for a trust policy admitting bedrock-agentcore.amazonaws.com.
AWS: CreateBrowser, CreateCodeInterpreter and CreateMemory validate the supplied executionRoleArn/memoryExecutionRoleArn synchronously and refuse the request — HTTP 400 with error code ValidationException and a message naming the role and the missing trust, e.g. `Role <role-arn> does not exist or does not have the required trust relationship with bedrock-agentcore.amazonaws.com` (fixed text as quoted; <role-arn> comes from the request). Recorded behavior only for the exact wording: the operations model ValidationException/AccessDeniedException but no role-specific error.
Emulator: each call is accepted. CreateBrowser answers a resource whose `status` is `READY`, CreateCodeInterpreter answers `READY` for a role only lambda.amazonaws.com may assume, and CreateMemory answers `CREATING` for a role trusting a different service. No refusal is produced and the resource is created.
Why: a client gets an agent runtime resource that can never actually assume its execution role; the misconfiguration surfaces only at invocation time, not at create time where AWS reports it.
Fix: the request validation of the agentcore-control CreateBrowser, CreateCodeInterpreter and CreateMemory handlers (resolve the role in IAM and check its trust policy before persisting).
Traces: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected, bedrock-agentcore-control__iam.create-code-interpreter-role-not-trusting-agentcore-rejected, bedrock-agentcore-control__iam.create-memory-execution-role-trusting-other-service-rejected.

Cause 2 of 3: AgentCore Create* operations are served without evaluating the caller's identity policy, including iam:PassRole and the permissions the service role itself needs.
AWS: CreateEvaluator requires the caller to hold lambda:GetFunction on the evaluated function, CreateGateway requires iam:PassRole on the gateway's execution role, and CreatePaymentManager requires the service role to allow bedrock-agentcore:CreateWorkloadIdentity. Each missing grant produces HTTP 403 with error code AccessDeniedException and a message of the form `User: <caller-arn> is not authorized to perform: <action> on resource: <resource-arn>` (fixed text as quoted; the action and resource come from the request). Smithy: these operations model AccessDeniedException, so the error shape is modeled; the wording is recorded behavior only.
Emulator: every call succeeds. CreateEvaluator answers HTTP 202 with `status: ACTIVE`; CreateGateway answers `status: CREATING`; CreatePaymentManager answers no error at all (the check reports the error code it saw as `None` where `AccessDeniedException` was required).
Why: least-privilege configuration of AgentCore is unenforceable on the emulator — a caller with no lambda or PassRole grant provisions resources AWS would refuse, and a test for the denial passes here and fails against AWS.
Fix: the authorization step of the agentcore-control CreateEvaluator, CreateGateway and CreatePaymentManager handlers.
Traces: bedrock-agentcore-control__iam.create-code-evaluator-needs-caller-lambda-get-function, bedrock-agentcore-control__iam.create-gateway-without-pass-role-on-execution-role-denied, bedrock-agentcore-control__iam.create-payment-manager-rejected-until-service-role-may-create-workload-identity.

Cause 3 of 3: guardrail conditions in a Cedar policy statement are stored unvalidated, so statements AWS rejects are accepted.
AWS: CreatePolicy rejects a `forbid ... when guardrails { ... }` statement whose guardrail condition reads the response context (`context.output.*`) on a request-time policy, and rejects a SensitiveInformation guardrail condition that indexes a detector without an aggregation. Both are refused with HTTP 400 and error code ValidationException whose message names the offending condition; recorded behavior only for the exact wording.
Emulator: both statements are accepted — HTTP 202 with a policyArn, `status: CREATING`, `enforcementMode: ACTIVE` and the invalid statement echoed verbatim in `definition.policy.statement`.
Why: an author of guardrail policies receives no feedback on a statement that can never evaluate, and the emulator reports a policy as ACTIVE that AWS would never have created.
Fix: the statement/guardrail validation in the agentcore-control CreatePolicy handler.
Traces: bedrock-agentcore-control__iam.forbid-guardrail-reading-response-context-rejected, bedrock-agentcore-control__iam.sensitive-information-guardrail-condition-without-aggregation-rejected.

## Evidence
Cause 1 — expected: HTTP 400 `ValidationException` naming the missing/untrusting role. Actual: `AssertionError: CreateBrowser was expected to be refused but returned 'READY'`; `AssertionError: CreateCodeInterpreter accepted a role only lambda.amazonaws.com may assume: status 'READY'`; `AssertionError: CreateMemory was expected to be refused but returned 'CREATING'`.
Cause 2 — expected: HTTP 403 `AccessDeniedException` naming the un-granted action. Actual: `AssertionError: expected a refusal, but CreateEvaluator succeeded: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'status': 'ACTIVE'}`; `AssertionError: CreateGateway was expected to be refused but returned 'CREATING'`; `AssertionError: CreatePaymentManager with a role lacking CreateWorkloadIdentity answered None, expected 'AccessDeniedException'`.
Cause 3 — expected: HTTP 400 `ValidationException`. Actual: HTTP 202 with the policy created, e.g. `{'status': 'CREATING', 'enforcementMode': 'ACTIVE', 'definition': {'policy': {'statement': 'forbid (...) when guardrails { BedrockGuardrails::ContentFilter(["HATE"], [context.output.memo])["HATE"].confidenceScore.greaterThan(decimal("0.4")) };'}}}`.
Generated ids, ARNs and timestamps in these bodies are this run's values only.

## Steps to Reproduce
Cause 1: call CreateBrowser with an executionRoleArn that does not exist; call CreateCodeInterpreter with a role trusting only lambda.amazonaws.com; call CreateMemory with a memory execution role trusting another service. Each is served instead of refused.
Cause 2: as a role whose policy omits lambda:GetFunction call CreateEvaluator; as a role without iam:PassRole on the gateway execution role call CreateGateway; with a service role that cannot bedrock-agentcore:CreateWorkloadIdentity call CreatePaymentManager. Each is served instead of 403 AccessDeniedException.
Cause 3: call CreatePolicy with a forbid statement whose guardrail condition reads `context.output.*`, and one whose SensitiveInformation condition indexes a detector with no aggregation. Both are stored instead of refused.
