Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.deep-apigw-integration-token-authorizer-deny-forbidden-and-context-reaches-backend apigateway__lambda.deep-apigw-integration-authorizer-cache-reuses-method-scoped-policy-denied
Issue-Key: apigateway__lambda.deep-apigw-integration-token-authorizer-deny-forbidden-and-context-reaches-backend|run#25|AssertionError|assert json.loads(d_text) == {
Issue-Key: apigateway__lambda.deep-apigw-integration-authorizer-cache-reuses-method-scoped-policy-denied|run#26|AssertionError|assert json.loads(b_text) == {
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway REST Lambda-authorizer refusals carry the wrong 403 message text (2 causes)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Two net-new causes in the execute-api front door's authorizer-refusal bodies. Both are message-text defects on a 403 whose status and x-amzn-ErrorType (AccessDeniedException) are already correct, so a client that reads the body cannot tell which refusal class it got.

Cause 1 of 2: the EXPLICIT-deny 403 body drops the fixed trailing text ' in an identity-based policy'.
AWS: recorded behavior only — the execute-api data plane is not modelled in Smithy, and the recording shows that when a REQUEST/TOKEN Lambda authorizer returns a policy whose Statement for the requested methodArn has Effect: Deny, API Gateway answers HTTP 403 with header x-amzn-ErrorType: AccessDeniedException and body, as one line of fixed text with no variable parts: {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}.
Emulator: answers 403 with {"Message":"User is not authorized to access this resource with an explicit deny"} — the whole message is fixed text, and the emulator truncates it before ' in an identity-based policy'.
Why: a client (or an SDK/test that classifies refusals by message, as AWS's own documentation of these two distinct texts invites) cannot distinguish an explicit Deny from any other 403; log-based and alarm-based triage keyed on AWS's wording never matches.
Fix: the execute-api front door's authorizer-decision serializer — the component that renders the 403 refusal body after policy evaluation of a Lambda authorizer's returned policyDocument.
Traces: apigateway__lambda.deep-apigw-integration-token-authorizer-deny-forbidden-and-context-reaches-backend (assertion at line 112 of the check: expected {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}, got '{"Message":"User is not authorized to access this resource with an explicit deny"}').

Cause 2 of 2: the IMPLICIT-deny 403 (no statement allows the method) uses a generic message instead of AWS's 'because no identity-based policy allows the execute-api:Invoke action' text.
AWS: recorded behavior only — when the authorizer's policy allows only a DIFFERENT methodArn (so nothing in it allows execute-api:Invoke on the requested method, including when the decision is served from the authorizer result cache), API Gateway answers 403, x-amzn-ErrorType: AccessDeniedException, with the fixed text {"Message":"User is not authorized to access this resource because no identity-based policy allows the execute-api:Invoke action"}. The action name in the message is the fixed action being evaluated (execute-api:Invoke); there are no request-derived values in it.
Emulator: answers 403 with {"Message":"User is not authorized to access this resource"} — it collapses the implicit-deny text to the bare prefix.
Why: the two AWS refusal classes (explicit deny vs. nothing allows the action) are indistinguishable to a client, so a caller cannot tell a policy that denies from a policy that is simply scoped to another method/stage.
Fix: same component as cause 1 — the policy-evaluation outcome must select between the explicit-deny and the no-policy-allows texts, and render each in full.
Traces: apigateway__lambda.deep-apigw-integration-authorizer-cache-reuses-method-scoped-policy-denied (the 403 and the AccessDeniedException header both matched; only the body text diverged).

## Evidence
Check apigateway__lambda.deep-apigw-integration-token-authorizer-deny-forbidden-and-context-reaches-backend — AssertionError: unexpected explicit-deny body '{"Message":"User is not authorized to access this resource with an explicit deny"}'; the check asserts the body equals {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}.

Check apigateway__lambda.deep-apigw-integration-authorizer-cache-reuses-method-scoped-policy-denied — AssertionError: a policy that simply does not cover the method is the non-explicit-deny message, got '{"Message":"User is not authorized to access this resource"}'; the check asserts {"Message": "User is not authorized to access this resource because no identity-based policy allows the execute-api:Invoke action"}. Status 403 and x-amzn-errortype: AccessDeniedException were as expected in both cases.

## Steps to Reproduce
1. Create a REST API with a method backed by an AWS_PROXY Lambda integration and a Lambda TOKEN authorizer; deploy a stage.
2. Cause 1: call the method with a token for which the authorizer returns a policy with Effect: Deny on the invoked methodArn. Observe the 403 body: it omits ' in an identity-based policy'.
3. Cause 2: have the authorizer return a policy that Allows only another method's ARN (e.g. GET /a) and call a different method (GET /b), including on a cached decision. Observe the 403 body is the bare 'User is not authorized to access this resource' instead of '... because no identity-based policy allows the execute-api:Invoke action'.
