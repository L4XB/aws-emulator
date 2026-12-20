Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected
Issue-Key: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission|run#11|AssertionError|assert text == '{"message":null}', (
Issue-Key: apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key|run#13|AssertionError|assert text == (
Issue-Key: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected|run#12|AssertionError|assert text == (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway__lambda__secretsmanager: the 403 authorizer-deny and 500 authorizer-configuration-error gateway-response bodies are served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates the default gateway-response bodies with a single LF that AWS does not send. All three failing apigateway__lambda__secretsmanager checks hit it — two on the 403 explicit-deny body and one on the 500 AUTHORIZER_CONFIGURATION_ERROR body — so this is one serializer defect and not three. None of the three is marked ALREADY FILED or OWNED in the replay report. It is the same defect reported for the apigateway heading in the sibling issue filed in this same pass; it is filed separately because it belongs to a different service heading and takes its own verdict.

AWS: recorded behavior only for the body bytes (the Smithy model defines the surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include ACCESS_DENIED and AUTHORIZER_CONFIGURATION_ERROR; statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recordings show:
  * a request the authorizer denies (wrong key, or a key made stale by a secret rotation) answered 403 with body exactly '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}' — entirely fixed text, note the capital 'M' in "Message";
  * a request whose authorizer cannot read the secret because its role lacks secretsmanager:GetSecretValue answered 500 with body exactly '{"message":null}' — entirely fixed text, with a JSON null, not a string.
Neither body contains any value taken from the request, the secret, the key or the principal; the only request-derived facts are the status and the x-amzn-ErrorType header.

Emulator: each is answered with the correct status and the correct text plus one appended byte 0x0A. Replay output, verbatim: 'expected the default authorizer-configuration-error body '{"message":null}', got '{"message":null}\n''; 'unexpected 403 body for the stale key: '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n''; 'unexpected 403 body for the wrong key: '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n''.

Why: a client comparing the refusal body byte-for-byte, hashing it, or reading Content-Length / $context.responseLength sees one byte more than AWS sends, so every fixture or contract test pinned to AWS's deny / configuration-error body fails even though the authorizer decision and the Secrets Manager permission check are correct. It also masks the contracts these checks exist to pin — that a rotated secret changes which key is accepted, that a wrong key is denied, and that a missing secretsmanager permission surfaces as a configuration error rather than a deny — because each fails on the body first.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders a default (non-customised) GatewayResponseType body must emit the JSON object with NO terminating LF, and the responseLength / Content-Length it reports must equal that byte count. Nothing in the Secrets Manager or Lambda paths is at fault.

Traces: apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission (500), apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key (403), apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected (403).

## Evidence
Cause 1 — three failing checks, one byte of difference each.

check apigateway__lambda__secretsmanager.apigw-lambda-authorizer-missing-secretsmanager-permission-blocks-admission:
  AssertionError: expected the default authorizer-configuration-error body '{"message":null}', got '{"message":null}\n'
  Expected (real AWS): 500 '{"message":null}'
  Actual (emulator):   500 '{"message":null}\n'

check apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key:
  AssertionError: unexpected 403 body for the stale key: '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n'
  Expected (real AWS): 403 '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'
  Actual (emulator):   the identical body with one 0x0A appended.

check apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected:
  AssertionError: unexpected 403 body for the wrong key: '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n'
  Expected (real AWS): 403 '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'
  Actual (emulator):   the identical body with one 0x0A appended.

In all three the status is right (403 for a deny, 500 for the unreadable secret), so the authorization outcome itself is correct; the ONLY divergence is the appended 0x0A.

Fixed text vs variable parts: both bodies are fixed text in full for their refusal class — '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}' (capital 'M') and '{"message":null}'. The secret name/ARN, the presented key and the rotation version never appear in them, so no per-run value is involved in this comparison.

## Steps to Reproduce
403 explicit deny (wrong key and stale-after-rotation key):
1. CreateSecret holding an API key value. Create a Lambda REQUEST authorizer that reads the secret with GetSecretValue and returns Allow only when the presented header matches the current value, Deny otherwise. Give its role secretsmanager:GetSecretValue.
2. CreateRestApi (REGIONAL), CreateAuthorizer type=REQUEST with identitySource on the key header, PutMethod authorizationType=CUSTOM, PutIntegration, CreateDeployment.
3. Call the stage with a key that does not match (or, after PutSecretValue rotates the secret, with the pre-rotation key).
   AWS: 403 with body exactly '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}' and no newline.
   Emulator: the same 403 and text with one LF appended.

500 authorizer configuration error:
1. Same setup, but WITHOUT secretsmanager:GetSecretValue on the authorizer's role, so the function fails reading the secret.
2. Call the stage with any key.
   AWS: 500, x-amzn-ErrorType: AuthorizerConfigurationException, body exactly '{"message":null}' with no newline.
   Emulator: the same plus one LF.
