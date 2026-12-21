Issue-Source: trace-sweep-divergence
Issue-Trace: iam-simulate-arn-condition-account-wildcard-confined-to-account-component
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-simulate-arn-condition-account-wildcard-confined-to-account-component
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|SimulateCustomPolicy|2xx->2xx|$.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.EvalDecision
Issue-Key: iam|SimulateCustomPolicy|2xx->2xx|$.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.MatchedStatements
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# iam SimulateCustomPolicy ARN condition wildcards match across ARN component separators

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SimulateCustomPolicy

## Description
Cause 1 of 1: SimulateCustomPolicy's ARN-condition evaluator lets a wildcard placed in one ARN component match across the ':' component separators, so a statement whose condition should NOT match is treated as matching and the simulated action is allowed where IAM implicitly denies it.
AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json) — SimulateCustomPolicy takes PolicyInputList (required) and ActionNames (required) plus ResourceArns, CallerArn and ContextEntries, and returns EvaluationResults (EvaluationResultsListType) whose members carry EvalDecision and MatchedStatements; the modeled errors are InvalidInputException and PolicyEvaluationException, neither of which applies here (the call succeeds with 200 on both sides). The evaluation semantics are recorded behavior: the recording shows that when a policy statement's ARN condition carries a wildcard confined to the ACCOUNT component of the ARN, that wildcard does not span the component separators, so it does not match a request ARN whose other components differ. With no statement matching, IAM returns EvalDecision 'implicitDeny' and an EMPTY MatchedStatements list for that action/resource pair. The requirement is the decision and the emptiness of MatchedStatements, not the particular policy or ARN of one run.
Emulator: the call answers 200, but $.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.EvalDecision is 'allowed' instead of 'implicitDeny', and MatchedStatements is populated (a member naming SourcePolicyId 'PolicyInputList.1', SourcePolicyType 'IAM Policy' and the statement's Start/End positions) where AWS reports an empty list — i.e. the emulator's wildcard matcher glob-matches the whole ARN string and therefore lets the account-component wildcard swallow the separator and the components beyond it.
Why: SimulateCustomPolicy exists so that callers can verify a policy denies what they think it denies before deploying it. An evaluator that over-matches ARN condition wildcards reports 'allowed' for requests IAM implicitly denies, so a policy-review or CI guardrail built on the simulator passes a policy that is in fact more restrictive (or, with the same bug inverted on a Deny statement, less restrictive) than the simulation claims — the single worst failure mode for this API, because the whole point of the response is its EvalDecision.
Fix: the ARN condition-operator matching in the policy-evaluation component behind SimulateCustomPolicy in the IAM service crate (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/) — match ARN condition values component-wise, so '*' and '?' inside a component never cross the ':' separators, and only report a statement under MatchedStatements when it actually matched.
Traces: iam-simulate-arn-condition-account-wildcard-confined-to-account-component#task#2 (verdict mismatch, 200 on both sides); the same cluster also covers task#3, task#4 and task#5 of that fixture.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 375 fixtures replayed, 3019 steps, 2737 passed, 242 mismatched, score 90.7%, 37 divergence clusters. This cluster is reported with stub_path empty and owned_by empty (no open issue carries its replay key; list_existing_issues has no SimulateCustomPolicy issue at all).

Fixture iam-simulate-arn-condition-account-wildcard-confined-to-account-component, step task#2, service iam, operation SimulateCustomPolicy, expected status 200, actual status 200 (cluster also covers task#3, task#4, task#5):
  $.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.EvalDecision: value_mismatch (expected 'implicitDeny', got 'allowed')
  $.SimulateCustomPolicyResponse.SimulateCustomPolicyResult.EvaluationResults.member.MatchedStatements: type_mismatch (expected '' i.e. an empty list, got {'member': {'SourcePolicyId': 'PolicyInputList.1', 'SourcePolicyType': 'IAM Policy', 'StartPosition': {'Line': '1', 'Column': '38'}, 'EndPosition': {'Line': '3', 'Column': '2'}}})

The SourcePolicyId/positions shown are artifacts of the one policy document this fixture submits; the requirement is that an ARN condition wilddcard confined to one ARN component does not match a request ARN differing in another component, hence EvalDecision 'implicitDeny' with an empty MatchedStatements list.

Model grounding: smithy_query query=operation for SimulateCustomPolicy on services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json (output EvaluationResults/IsTruncated/Marker; errors InvalidInputException, PolicyEvaluationException).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture iam-simulate-arn-condition-account-wildcard-confined-to-account-component, step task#2 — iam.simulate_custom_policy(PolicyInputList=[<policy whose statement carries an ARN condition with a wildcard confined to the account component>], ActionNames=[...], ResourceArns=[<an ARN that differs from the condition value outside the account component>]).
4. Read EvaluationResults[0]: the emulator reports EvalDecision 'allowed' with the statement listed under MatchedStatements; AWS reports 'implicitDeny' with an empty MatchedStatements list. Steps task#3-task#5 of the same fixture repeat the pattern with the other wildcard placements.
