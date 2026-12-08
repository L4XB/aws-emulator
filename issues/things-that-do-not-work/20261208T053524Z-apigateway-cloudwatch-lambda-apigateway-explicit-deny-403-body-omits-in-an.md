Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx
Issue-Key: apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx|run#13|AssertionError|assert (status, body) == (403, _DENY_BODY), (
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway explicit-deny 403 body omits ' in an identity-based policy' on a REST Lambda-authorizer denial

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: the execute-api explicit-deny refusal body is truncated.
AWS: recorded behavior only — the execute-api data plane is not modelled in Smithy. When a REST stage's Lambda TOKEN authorizer returns a policy whose statement for the invoked methodArn has Effect: Deny, API Gateway answers HTTP 403 (counted as a 4XX, which is what this check is measuring) with the body, all fixed text and no request-derived values: {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}.
Emulator: answers 403 with {"Message":"User is not authorized to access this resource with an explicit deny"}, dropping the fixed trailing text ' in an identity-based policy'.
Why: the status is right but the body is not AWS's; any client, log pipeline or metric-attribution test that matches AWS's refusal wording (and that is the only way to separate an explicit Deny from the 'no identity-based policy allows the execute-api:Invoke action' class) misclassifies the refusal.
Fix: the execute-api front door's authorizer-refusal serializer — the component that renders the 403 body after evaluating a Lambda authorizer's policyDocument.
Traces: apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx. The same truncation is filed for other service headings it also surfaced under (apigateway__lambda, apigateway__lambda__secretsmanager); it is one defect in a shared component, but it is reported per service heading because an issue carries one service token.

## Evidence
AssertionError (check line 265): deny 0: 403 b'{"Message":"User is not authorized to access this resource with an explicit deny"}', expected 403 b'{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'.

## Steps to Reproduce
1. Deploy a REST API stage with an AWS_PROXY Lambda integration behind a Lambda TOKEN authorizer that returns Effect: Deny for a non-'allow' token.
2. GET the method with that token.
3. The response is 403 but its body omits the fixed trailing text ' in an identity-based policy'.
