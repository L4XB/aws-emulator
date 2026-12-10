Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-authorizer-cognito-test-invoke
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-authorizer-cognito-test-invoke
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.acr
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.amr
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.exp
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.iat
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.claims.iss
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.log
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# apigateway TestInvokeAuthorizer on a COGNITO_USER_POOLS authorizer drops claims and composes its own execution log (2 causes)

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeAuthorizer

## Description
TWO net-new causes on the apigateway (REST, BackplaneControlService) wire surface, both on TestInvokeAuthorizer against a COGNITO_USER_POOLS authorizer: the claims map the emulator surfaces is missing claims AWS returns, and the execution log it publishes is emulator-authored prose instead of API Gateway's execution-log vocabulary. BOTH causes must be closed before this issue is submitted.

Cause 1 of 2: the claims map omits the acr and amr claims (fixture apigateway-authorizer-cognito-test-invoke, step task#9).
AWS: Smithy TestInvokeAuthorizer - POST /restapis/{restApiId}/authorizers/{authorizerId}, success code 200; output TestInvokeAuthorizerResponse{clientStatus: Integer, log: String, latency: Long, principalId: String, policy: String, authorization: MapOfStringToList, claims: MapOfStringToString}; errors BadRequestException 400, NotFoundException 404, TooManyRequestsException 429, UnauthorizedException 401. The model does not enumerate which claims appear, so the claim SET is RECORDED BEHAVIOR ONLY: for an accepted Cognito user-pool ID token the recording returns the token's full claim set, which includes `acr` ('urn:cognito:loa:1') and `amr` ('pwd') alongside iss/exp/iat and the rest. Those two are fixed-vocabulary values of the authentication-context/authentication-methods claims, not per-run data.
Emulator: answers 200 but $.claims carries no acr and no amr member at all (both reported missing). The exp/iat members ARE present and differ only in their per-run epoch seconds, and iss matches the recorded value exactly - neither of those is part of this cause.
Why: a method or Lambda integration that authorizes on $context.authorizer.claims.acr / .amr (step-up / MFA-strength gating is the standard use of these two claims) sees them as absent against the emulator, so a policy that AWS would satisfy denies, and a negative test that must see 'pwd' cannot be written at all.
Fix: the claim set TestInvokeAuthorizer surfaces for a COGNITO_USER_POOLS authorizer - carry every claim of the presented ID token through to the `claims` map, and have the user-pool ID token the emulator issues carry the acr and amr claims AWS issues.
Traces: apigateway-authorizer-cognito-test-invoke#task#9 (TestInvokeAuthorizer, 200 vs 200, keys $.claims.acr, $.claims.amr).

Cause 2 of 2: the execution log is emulator-composed prose, not API Gateway execution-log lines (fixture apigateway-authorizer-cognito-test-invoke, step task#10).
AWS: TestInvokeAuthorizerResponse.log is API Gateway's execution log for the simulated authorization. Its exact text is not asserted by the recording (RECORDED BEHAVIOR ONLY), but its shape is: a header 'Execution log for request <request-id>' followed by '<Day Mon DD HH:MM:SS UTC YYYY> : <event>' lines drawn from API Gateway's OWN fixed event vocabulary (starting execution, the authorizer's id/type/identity source, the method request path/query/headers/body, and the service's own fixed phrasing for an unaccepted token and the gateway response it answered through).
Emulator: answers 200 with a log whose trailing events are sentences no AWS service emits - "Authorizer <authorizer-name> did not accept the presented identity token: the presented value is not a token: it is not a JSON Web Token (three '.'-separated base64url segments)" and "Answered through this API's UNAUTHORIZED gateway response: the client would have received HTTP 401". Hypothesis: the authorizer simulator formats its own internal diagnostic into the log line instead of mapping the outcome onto API Gateway's log event text.
Why: the execution log is what callers and tooling read to diagnose an authorizer refusal; log scrapers and runbooks keyed to API Gateway's event wording find nothing, and the text leaks emulator-internal reasoning (base64url segment counting) as though it were service output.
Fix: the TestInvokeAuthorizer handler's log composer - emit API Gateway's own execution-log events for the unaccepted-token and gateway-response outcomes, keeping only the request id, the authorizer id/type/identity source and the request values as the variable parts.
Traces: apigateway-authorizer-cognito-test-invoke#task#10 (TestInvokeAuthorizer, 200 vs 200, key $.log).

Related but NOT covering: open issue 20261207T150523Z-apigateway-read-responses-publish-emulator-composed-addresses-cursors.md covers the TestInvokeMethod $.log cluster (and the GetExport url / GetApiKeys position cursors) and owns those steps; this TestInvokeAuthorizer log cluster reports owned_by [] and is not re-replayed by it. Open issue 20261208T162840Z-apigateway-cognito-idp-lambda-the-id-token-s--r2.md concerns the ID token's iss claim naming a real AWS host - the iss value here matches the recording exactly and nothing in this issue rests on it.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 269 fixtures replayed, 2592 steps (2539 passed, 50 mismatched, 3 blocked), score_pct 98.0, 35 clusters, bootstrap_signal false. Both clusters: service apigateway, verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture apigateway-authorizer-cognito-test-invoke, step task#9, operation TestInvokeAuthorizer, divergence_key service=apigateway|TestInvokeAuthorizer|status=200->200|keys=$.claims.acr,$.claims.amr,$.claims.exp,$.claims.iat,$.claims.iss, affected_count 1:
  status: expected 200, got 200.
  $.claims.acr: missing - expected 'urn:cognito:loa:1', got None.
  $.claims.amr: missing - expected 'pwd', got None.
  $.claims.exp / $.claims.iat: the recording does not assert their values (expected '<shaped-not-asserted>'); the emulator's '1796929320'/'1796925720' are per-run epoch seconds and are NOT part of this finding.
  $.claims.iss: expected and actual are the identical string 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_<pool>' (flagged host_not_own only because that host is not the emulator's own); the recorded AWS value is the same, so nothing here is filed on it.
  Smithy: TestInvokeAuthorizer POST /restapis/{restApiId}/authorizers/{authorizerId} code 200, output claims: MapOfStringToString.

Cause 2 - fixture apigateway-authorizer-cognito-test-invoke, step task#10, operation TestInvokeAuthorizer, divergence_key service=apigateway|TestInvokeAuthorizer|status=200->200|keys=$.log, affected_count 1:
  status: expected 200, got 200.
  $.log: value_mismatch against the recording's shaped expectation. Emulator text (per-run request id and timestamps elided): 'Execution log for request <id>' / '<ts> : Starting execution for request: <id>' / '<ts> : Authorizer: <authorizer-id>, type: COGNITO_USER_POOLS, identity source: method.request.header.Authorization' / '<ts> : Method request path: /' / '<ts> : Method request query string: {}' / '<ts> : Method request headers: {Authorization=[TRUNCATED]}' / '<ts> : Method request body before transformations: ' / "<ts> : Authorizer <authorizer-name> did not accept the presented identity token: the presented value is not a token: it is not a JSON Web Token (three '.'-separated base64url segments)" / "<ts> : Answered through this API's UNAUTHORIZED gateway response: the client would have received HTTP 401". The last two lines are the diverging ones: their fixed text is emulator-authored, not API Gateway's.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). Both clusters are in Evidence (service=apigateway, verdict mismatch, owned_by []).
2. Cause 1: create a Cognito user pool + client, create a COGNITO_USER_POOLS authorizer with identitySource method.request.header.Authorization, obtain an ID token, then POST /restapis/{restApiId}/authorizers/{authorizerId} with headers {Authorization: <id-token>} and read $.claims. Expect the token's full claim set including acr='urn:cognito:loa:1' and amr='pwd'; actual neither member is present. Replay apigateway-authorizer-cognito-test-invoke (task#9).
3. Cause 2: repeat with a value that is not a JWT in the Authorization header and read $.log. Expect API Gateway's execution-log events for an unaccepted token and the UNAUTHORIZED gateway response; actual two emulator-composed sentences (base64url segment counting, "the client would have received HTTP 401"). Replay apigateway-authorizer-cognito-test-invoke (task#10).
