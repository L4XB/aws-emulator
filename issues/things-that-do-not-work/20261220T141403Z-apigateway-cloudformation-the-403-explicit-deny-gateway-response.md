Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens
Issue-Key: apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens|run#22|AssertionError|assert denied == want, f"a ticket the function denies got {denied!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway__cloudformation: the 403 explicit-deny gateway-response body from a CFN-provisioned authorizer gate is served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates the 403 explicit-deny gateway-response body with a single LF that AWS does not send. The check is listed under the apigateway__cloudformation heading and is not marked ALREADY FILED or OWNED in the replay report. This is the same serializer defect reported for the apigateway heading in the sibling issue filed in this same pass ('every default gateway-response body is served with a trailing newline'); it is filed separately because it belongs to a different service heading and takes its own verdict.

AWS: recorded behavior only for the body bytes (the Smithy model defines the gateway-response surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include ACCESS_DENIED, and statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recording shows a request whose Lambda authorizer returns a policy with an explicit Deny answered 403 with body exactly '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}' and nothing after the closing brace. The whole JSON object is FIXED text, including the capital 'M' in "Message" that distinguishes this body from the lower-case "message" of the other default responses; there is no variable part taken from the request or from emulator state. The only request-derived fact is the 403 status.

Emulator: the CloudFormation-deployed stack's authorizer-gated stage answers the same 403 with the same body plus one appended byte 0x0A. Replay output, verbatim: a ticket the function denies got (403, '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n'), expected (403, '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}').

Why: a client that compares the refusal body byte-for-byte, hashes it, or reads Content-Length / $context.responseLength for it sees one byte more than AWS sends, so a contract test or fixture pinned to AWS's deny body fails against the emulator even though the status and the policy evaluation are right. For a CloudFormation-provisioned gate this is the only observable difference between a correctly denied caller on AWS and on the emulator.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders the authorizer explicit-deny (ACCESS_DENIED) body must emit the JSON object with NO terminating LF, and the responseLength / Content-Length it reports must equal that byte count. Nothing in the CloudFormation resource provisioning is at fault: the stack deployed, the authorizer id resolved through Fn::GetAtt, and the deny decision itself is correct.

Traces: apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens.

## Evidence
check apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens:
  AssertionError: a ticket the function denies got (403, '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n'), expected (403, '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}')

  Expected (real AWS): status 403, body '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'
  Actual (emulator):   status 403, the identical body with one 0x0A appended.
  Difference: the single trailing LF. The status matches, and the missing-token leg of the same check reached the deny leg, so the gate itself behaves correctly.

Fixed text vs variable parts: the entire JSON object — key 'Message' (capital M) and the sentence 'User is not authorized to access this resource with an explicit deny in an identity-based policy' — is fixed text for this refusal class. No part of it is taken from the request, the principal, the stack or the authorizer, so there is no recorded value to template in.

## Steps to Reproduce
1. CreateStack with a template defining AWS::ApiGateway::RestApi, an AWS::ApiGateway::Authorizer (TOKEN type backed by a Lambda that returns Deny for a given token), a method whose AuthorizerId comes from Fn::GetAtt on that authorizer, a MOCK integration, and a Deployment/Stage named 'gated'.
2. Wait for CREATE_COMPLETE.
3. GET {invoke-url}/gated/<path> with an Authorization token the authorizer denies (the function returns a policy document with Effect: Deny).
   AWS: 403 with body exactly '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}' — no newline.
   Emulator: the same 403 and the same text, followed by one LF byte.
