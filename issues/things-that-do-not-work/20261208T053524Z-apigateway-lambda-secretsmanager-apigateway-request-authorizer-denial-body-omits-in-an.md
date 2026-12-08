Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key
Issue-Key: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected|run#12|AssertionError|assert text == (
Issue-Key: apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key|run#13|AssertionError|assert text == (
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway REQUEST-authorizer denial body omits ' in an identity-based policy' (secret-key authorizer, 2 checks)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: the explicit-deny 403 body served by the execute-api front door is truncated, so both the wrong-key and post-rotation stale-key refusals carry the wrong message.
AWS: recorded behavior only — the execute-api data plane has no Smithy model. When a REQUEST Lambda authorizer returns a policy denying the invoked methodArn (here because the x-app-key header does not match the value held in Secrets Manager, either a wrong key or a key that was valid before rotation), API Gateway answers HTTP 403 with exactly this fixed text, with no request-derived parts: {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}.
Emulator: answers 403 with {"Message":"User is not authorized to access this resource with an explicit deny"} — the fixed trailing text ' in an identity-based policy' is missing. The 403 status itself is correct in both checks.
Why: a client cannot distinguish this refusal class from the other API Gateway 403 texts, so rotation-sensitive clients and tests that assert AWS's wording (the only signal that the authorizer denied explicitly) break against the emulator.
Fix: the execute-api front door's authorizer-refusal serializer, where the 403 body is rendered after policy evaluation. The same truncation is filed separately under the apigateway__lambda and apigateway__cloudwatch__lambda headings, which is the same component.
Traces: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected and apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key.

## Evidence
apigw-request-authorizer-wrong-secrets-manager-key-rejected (check line 81) — AssertionError: unexpected 403 body for the wrong key: '{"Message":"User is not authorized to access this resource with an explicit deny"}'.
apigw-request-authorizer-secret-rotation-changes-accepted-key (check line 86) — AssertionError: unexpected 403 body for the stale key: same emulator body. Both checks assert the body equals '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'.

## Steps to Reproduce
1. Create a secret in Secrets Manager holding an API key; deploy a REST stage whose REQUEST Lambda authorizer allows only when header x-app-key equals the secret's current value and otherwise returns a Deny policy.
2. GET /secure with a wrong key -> 403 whose body omits ' in an identity-based policy'.
3. Rotate the secret and GET /secure with the now-stale key -> same truncated 403 body.
