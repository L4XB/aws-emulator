Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals apigateway.e2e-custom-authorizer-protected-method-flow
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key|run#22|AssertionError|assert keyless == (403, _FORBIDDEN), f"with no x-api-key the method answered {keyless!r}"
Issue-Key: apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests|run#23|AssertionError|assert rej_text == '{"message":"Too Many Requests"}', (
Issue-Key: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals|run#26|AssertionError|assert missing == (403, None, '{"message":"Missing Authentication Token"}'), (
Issue-Key: apigateway.e2e-custom-authorizer-protected-method-flow|run#46|AssertionError|assert denied_body.decode("utf-8", "replace") == '{"message":"Unauthorized"}', (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway execute-api: every default gateway-response body is served with a trailing newline AWS does not send ({"message":"Forbidden"}\n, Too Many Requests\n, Missing Authentication Token\n, Unauthorized\n)

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates every DEFAULT (non-customised) gateway-response body with a single LF that AWS does not send. Four failing apigateway checks hit it on four different GatewayResponseType values, so this is one serializer defect and not four. None of these four checks is marked ALREADY FILED or OWNED in the replay report.

NOTE on an adjacent open issue: 20261219T194101Z-apigateway-3-causes-the-default-missing-authentication-token.md (open) states Cause 1 in the OPPOSITE direction — it claims AWS terminates the MISSING_AUTHENTICATION_TOKEN body WITH an LF and that the emulator omitted it. That issue does not cover these four checks (none of them is listed in its Issue-Trace-Ids, and the report marks none of them OWNED by it), and the emulator has since flipped: it now EMITS the LF and these four checks, which assert the body with no LF, fail on it. A fixer closing this issue must reconcile the two: the four checks here, the sibling issues filed alongside this one for apigateway__cloudformation / apigateway__cloudwatch__lambda / apigateway__dynamodb__lambda / apigateway__lambda / apigateway__lambda__logs / apigateway__lambda__secretsmanager, and the DEFAULT_5XX evidence below all agree on NO trailing LF.

AWS: recorded behavior only for the body bytes. The Smithy model defines the gateway-response surface but not the default body bytes: PutGatewayResponse.responseType targets GatewayResponseType, whose values include UNAUTHORIZED, ACCESS_DENIED, INVALID_API_KEY, MISSING_AUTHENTICATION_TOKEN, THROTTLED, QUOTA_EXCEEDED, AUTHORIZER_CONFIGURATION_ERROR, RESOURCE_NOT_FOUND and DEFAULT_4XX/DEFAULT_5XX, and statusCode is constrained ^[1-5]\d\d$. The recordings show each default body as a bare JSON object with NO terminating newline: 403 '{"message":"Forbidden"}', 429 '{"message":"Too Many Requests"}', 403 '{"message":"Missing Authentication Token"}', 401 '{"message":"Unauthorized"}'. In each of these the whole JSON object is FIXED text — there is no variable part taken from the request or from state; the only request-derived facts are the HTTP status and the x-amzn-ErrorType header. The default-5XX body '{"message": "Internal server error"}' (note the space after the colon, which is part of AWS's fixed text for that one) is recorded the same way, unterminated.

Emulator: the same refusals are answered with the correct status and error code but one extra byte: 0x0A appended after the closing brace. Replay output, verbatim: keyless API-key call answered (403, '{"message":"Forbidden"}\n'); the method-settings throttle answered '{"message":"Too Many Requests"}\n'; an unmapped path answered (403, None, '{"message":"Missing Authentication Token"}\n'); the custom-authorizer deny answered status=401 body=b'{"message":"Unauthorized"}\n'.

Why: a client that compares the refusal body byte-for-byte, hashes it, or reads Content-Length / $context.responseLength for it sees one byte more than AWS sends, so every fixture, contract test and length assertion pinned to AWS's refusal body fails. Because this is the body AWS serves for the entire pre-integration refusal family, the off-by-one is visible on every 401/403/404/415/429/500 the gateway itself authors, not just one response type — a caller cannot distinguish an AWS refusal from the emulator's by status or code, only by a stray newline it has no reason to tolerate.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders a default (non-customised) GatewayResponseType body must emit the JSON object with NO terminating LF, and the responseLength / Content-Length it reports must equal that byte count. The DEFAULT_5XX path in the same crate already serves its body unterminated (see the apigateway__lambda__logs sibling issue, where the 502 leg matches while the 403/429/500 legs do not), so the fix is to make the default-4XX/named-response path agree with it rather than the reverse.

Traces: apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key (403 Forbidden), apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests (429 THROTTLED), apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals (403 MISSING_AUTHENTICATION_TOKEN), apigateway.e2e-custom-authorizer-protected-method-flow (401 UNAUTHORIZED).

## Evidence
Cause 1 — four failing checks, one byte of difference each.

check apigateway.api-key-source-patched-to-authorizer-stops-honouring-header-key:
  AssertionError: with no x-api-key the method answered (403, '{"message":"Forbidden"}\n')
  Expected (real AWS): (403, '{"message":"Forbidden"}')
  Actual (emulator):   (403, '{"message":"Forbidden"}\n')

check apigateway.apigw-stage-method-settings-throttle-returns-default-too-many-requests:
  AssertionError: expected the exact default THROTTLED body, got '{"message":"Too Many Requests"}\n'
  Expected (real AWS): '{"message":"Too Many Requests"}'
  Actual (emulator):   '{"message":"Too Many Requests"}\n'

check apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals:
  AssertionError: an unmapped path answered (403, None, '{"message":"Missing Authentication Token"}\n')
  Expected (real AWS): (403, None, '{"message":"Missing Authentication Token"}')
  Actual (emulator):   (403, None, '{"message":"Missing Authentication Token"}\n')

check apigateway.e2e-custom-authorizer-protected-method-flow:
  AssertionError: expected the default 401 Unauthorized body, got status=401 body=b'{"message":"Unauthorized"}\n'
  Expected (real AWS): b'{"message":"Unauthorized"}'
  Actual (emulator):   b'{"message":"Unauthorized"}\n'

In all four the HTTP status and (where asserted) the x-amzn-ErrorType header match; the ONLY divergence is the appended 0x0A. Fixed text vs variable parts: the entire JSON object is fixed text for each response type — nothing in it is derived from the request or from emulator state — so no recorded value needs to be reproduced, only the exact byte sequence without the LF.

## Steps to Reproduce
Any of the four reproduces it; the shortest is the unmapped-path leg.

1. CreateRestApi with endpointConfiguration={'types': ['REGIONAL']}.
2. CreateResource + PutMethod (authorizationType=NONE) + PutIntegration type=MOCK + PutMethodResponse 200 + PutIntegrationResponse 200 on some path.
3. CreateDeployment with a stageName.
4. GET {invoke-url}/{stage}/<a path that matches no resource>.
   AWS: 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body exactly '{"message":"Missing Authentication Token"}' (41 bytes, no newline).
   Emulator: same status and header, body '{"message":"Missing Authentication Token"}\n' (42 bytes).

The other three legs:
- 401 UNAUTHORIZED: add a TOKEN authorizer whose function denies, PutMethod authorizationType=CUSTOM, deploy, call with a denying token -> AWS '{"message":"Unauthorized"}', emulator the same plus LF.
- 403 Forbidden: put a method with apiKeyRequired=true (or patch apiKeySource to AUTHORIZER), deploy, call with no x-api-key -> AWS '{"message":"Forbidden"}', emulator the same plus LF.
- 429 THROTTLED: UpdateStage methodSettings with throttlingRateLimit/throttlingBurstLimit 0, deploy, call the method -> AWS '{"message":"Too Many Requests"}', emulator the same plus LF.
