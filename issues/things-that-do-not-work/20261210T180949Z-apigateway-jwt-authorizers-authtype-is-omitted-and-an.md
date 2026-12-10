Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|CreateAuthorizer|2xx->2xx|$.authType
Issue-Key: apigateway|CreateAuthorizer|2xx->2xx|$.jwtConfiguration.issuers[*].jwksUri
Issue-Key: apigateway|GetAuthorizer|2xx->2xx|$.authType
Issue-Key: apigateway|GetAuthorizer|2xx->2xx|$.jwtConfiguration.issuers[*].jwksUri
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$.jwtConfiguration.issuers[*].jwksUri
Issue-Key: apigateway|GetAuthorizers|2xx->2xx|$.item[*]
Issue-Key: apigateway|GetAuthorizers|2xx->2xx|$.item[*].jwtConfiguration.issuers[*].jwksUri
Issue-Related: 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# apigateway JWT authorizers: authType is omitted and an additional claim with two expected values is accepted (4 causes)

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
FOUR net-new causes on the apigateway (REST, BackplaneControlService) wire surface, all on the native JWT authorizer (type JWT): the authorizer body omits the authType member AWS reports for a JWT authorizer on both the create and the read path, and CreateAuthorizer does not enforce the one-expected-value-per-additional-claim rule, so a configuration AWS refuses is created and then listed. All FOUR causes must be closed before this issue is submitted.

Cause 1 of 4: CreateAuthorizer's 201 body omits authType for a JWT authorizer (fixture apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected, step task#5; same cluster also covers apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#5 and apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#7).
AWS: Smithy CreateAuthorizer - POST /restapis/{restApiId}/authorizers, success code 201; input {restApiId (httpLabel, required), name (required), type: AuthorizerType (required), providerARNs, authType, authorizerUri, authorizerCredentials, identitySource, identityValidationExpression, authorizerResultTtlInSeconds, jwtConfiguration: JwtConfigurationInput}; output Authorizer{id, name, type, providerARNs, authType, authorizerUri, authorizerCredentials, identitySource, identityValidationExpression, authorizerResultTtlInSeconds, jwtConfiguration}. Authorizer.authType is documented "Optional customer-defined field, used in OpenAPI imports and exports without functional impact", and the model does not state a default, so the value is RECORDED BEHAVIOR ONLY: for type JWT the recording's 201 body carries authType 'jwt' (the fixed token for that authorizer type, exactly as a COGNITO_USER_POOLS authorizer reports 'cognito_user_pools').
Emulator: answers 201 with NO authType member at all ($.authType missing, expected 'jwt').
Why: authType is what OpenAPI import/export round-trips through x-amazon-apigateway-authorizer; an authorizer created against the emulator exports a securityScheme with no authType, so a re-import produces a different authorizer, and clients that branch on authType see None where AWS always reports a token.
Fix: the CreateAuthorizer handler's response/state for type JWT - set authType to 'jwt' when the caller does not supply one, and serialize the member.
Traces: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected#task#5 (CreateAuthorizer, 201 vs 201, key $.authType); the same cluster also covers apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#5 and apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#7.

Cause 2 of 4: GetAuthorizer omits authType too, so the stored authorizer has none (fixture apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected, step task#6; same cluster also covers ...claim-two-expected-values-rejected#task#6 and ...signing-algorithm-outside-enum-rejected#task#8).
AWS: GetAuthorizer - GET /restapis/{restApiId}/authorizers/{authorizerId}, success 200, output Authorizer; the recording returns authType 'jwt' for the JWT authorizer.
Emulator: answers 200 with $.authType missing - the member is absent from state, not merely from the create response.
Why: the read path is what GetExport and tooling consult, so the omission persists for the life of the authorizer.
Fix: state follow-on of cause 1 - persist authType with the authorizer and serialize it on every Authorizer-shaped read (GetAuthorizer, GetAuthorizers, GetExport).
Traces: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected#task#6 (GetAuthorizer, 200 vs 200, key $.authType).

Cause 3 of 4: CreateAuthorizer accepts an additionalClaim carrying TWO expectedValues where AWS refuses 400 (fixture apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected, step task#3; same cluster also covers apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#5).
AWS: Smithy JwtAdditionalClaim{claimName (required), format: JwtClaimFormat (required), required (default false), expectedValues: ListOfString} documents expectedValues as "The accepted value for the claim. The value cannot be empty. When a value is specified, the claim must match it exactly, and the match is case-sensitive. When no value is specified, the claim only has to be present." - singular: at most ONE expected value per additional claim. The recording refuses the two-value configuration with 400 (BadRequestException is modeled on CreateAuthorizer) and the message 'Invalid number of expected values for claim <claimName> of issuer <issuer>: <count>. Each additional claim should have at most 1 expected value.' - the fixed text is everything but the claim name, the issuer URL and the submitted count, which come from the request. Nothing is created.
Emulator: answers 201 and stores the authorizer, with jwtConfiguration.issuers[0].additionalClaims[0].expectedValues carrying both values and a derived jwksUri; no message and no x-amzn-errortype are produced.
Why: the bound is what makes claim matching deterministic. A caller who writes two expected values against the emulator ships an authorizer AWS refuses outright, and the negative test that protects that configuration inverts; at invoke time the emulator must pick a matching semantic (any-of vs all-of) that AWS never defined.
Fix: CreateAuthorizer's (and UpdateAuthorizer's patch path's) jwtConfiguration validation - refuse with BadRequestException 400 and AWS's message when any issuer's additionalClaims entry carries more than one expectedValues element, before anything is committed.
Traces: apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#3 (CreateAuthorizer, 400 vs 201, keys $.message, $headers.x-amzn-errortype, status); the same cluster also covers apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#5.

Cause 4 of 4: GetAuthorizers lists the authorizer AWS never created (fixture apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected, step task#4; same cluster also covers ...signing-algorithm-outside-enum-rejected#task#6).
AWS: GetAuthorizers - GET /restapis/{restApiId}/authorizers, success 200, output Authorizers{items (jsonName "item"), position}. After the refusal in cause 3 the recording lists NO authorizer for the API (item absent/empty).
Emulator: answers 200 with item[0] present - the refused JWT authorizer, including its additionalClaims entry holding two expectedValues and a jwksUri derived from the issuer - so refused configuration has entered state and is observable.
Why: the listing is how a caller verifies what the API actually has; a phantom authorizer here means a method can be attached to an authorizer AWS would not have, which changes every authorization decision for that API.
Fix: state follow-on of cause 3 - with the validation in place nothing is written, so the listing is empty.
Traces: apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#4 (GetAuthorizers, 200 vs 200, key $.item[0]).

Note on jwksUri: the replay flags $.jwtConfiguration.issuers[0].jwksUri as host_not_own in causes 1, 2 and 4, but in causes 1 and 2 the expected and actual strings are IDENTICAL to the recorded AWS value (https://cognito-idp.<region>.amazonaws.com/<pool-id>/.well-known/jwks.json), so no divergence from AWS is filed on it; in cause 4 it is flagged only because the whole body should not exist.

Related but NOT covering: open issue 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md bundles other missing control-plane validations (import failOnWarnings, mapping-expression sources, securityPolicy, DeleteRestApi 404) and owns those steps; the JWT expectedValues rule and the authType omission are not in it and all four clusters here report owned_by []. Open issue 20261209T124555Z-apigateway-cloudformation-api-gateway-cloudformation-a-template-set-authorizerid-rolls.md concerns CloudFormation authorizer refusal messages, not these.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 269 fixtures replayed, 2592 steps (2539 passed, 50 mismatched, 3 blocked), score_pct 98.0, 35 clusters, bootstrap_signal false. All four clusters: service apigateway, verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected, step task#5, operation CreateAuthorizer, divergence_key service=apigateway|CreateAuthorizer|status=201->201|keys=$.authType,$.jwtConfiguration.issuers[0].jwksUri, affected_count 3 (apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#5, apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#7):
  status: expected 201, got 201.
  $.authType: missing - expected 'jwt', got None.
  $.jwtConfiguration.issuers[0].jwksUri: expected and actual the identical recorded string; not filed.
  Smithy: CreateAuthorizer POST /restapis/{restApiId}/authorizers code 201, output Authorizer{authType: String, jwtConfiguration: JwtConfiguration}.

Cause 2 - fixture apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected, step task#6, operation GetAuthorizer, divergence_key service=apigateway|GetAuthorizer|status=200->200|keys=$.authType,$.jwtConfiguration.issuers[0].jwksUri, affected_count 3 (...claim-two-expected-values-rejected#task#6, ...signing-algorithm-outside-enum-rejected#task#8):
  status: expected 200, got 200.
  $.authType: missing - expected 'jwt', got None.

Cause 3 - fixture apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected, step task#3, operation CreateAuthorizer, divergence_key service=apigateway|CreateAuthorizer|status=400->201|keys=$.jwtConfiguration.issuers[0].jwksUri,$.message,$headers.x-amzn-errortype,status, affected_count 2 (...signing-algorithm-outside-enum-rejected#task#5):
  status: expected 400, got 201.
  $.message: missing - expected 'Invalid number of expected values for claim tenant of issuer https://cognito-idp.<region>.amazonaws.com/<pool-id>: 2. Each additional claim should have at most 1 expected value.' (fixed text apart from the claim name 'tenant', the issuer URL and the count 2, all taken from the request), got None.
  $headers.x-amzn-errortype: missing - expected an error type header (value not asserted), got None.
  $.jwtConfiguration.issuers[0].jwksUri: flagged only because the emulator returned a 201 body where AWS returned none.
  Smithy: JwtAdditionalClaim.expectedValues doc - "The accepted value for the claim..." (singular); BadRequestException 400 modeled on CreateAuthorizer.

Cause 4 - fixture apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected, step task#4, operation GetAuthorizers, divergence_key service=apigateway|GetAuthorizers|status=200->200|keys=$.item[0],$.item[0].jwtConfiguration.issuers[0].jwksUri, affected_count 2 (...signing-algorithm-outside-enum-rejected#task#6):
  status: expected 200, got 200.
  $.item[0]: extra - expected None, got the refused authorizer {id, name 'orders-jwt-gate', type 'JWT', identitySource 'method.request.header.Authorization', jwtConfiguration {issuers [{issuer, audiences ['orders-api'], additionalClaims [{claimName 'tenant', format 'SINGLE_STRING', required False, expectedValues ['north','south']}], jwksUri}], defaultAlgorithms ['RS256']}} (ids are per-run; the two expectedValues are the point).

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). The four clusters are in Evidence (service=apigateway, verdict mismatch, owned_by []).
2. Cause 1: POST /restapis/{restApiId}/authorizers with type JWT, identitySource method.request.header.Authorization and a jwtConfiguration naming one issuer (audiences, defaultAlgorithms ['RS256']). Expect the 201 body to carry authType 'jwt'; actual the member is absent. Replay apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected (task#5).
3. Cause 2: GET /restapis/{restApiId}/authorizers/{authorizerId} for that authorizer - authType is absent from the stored object too. Replay apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected (task#6).
4. Cause 3: POST /restapis/{restApiId}/authorizers with type JWT whose issuer carries additionalClaims [{claimName 'tenant', format 'SINGLE_STRING', expectedValues ['north','south']}]. Expect 400 BadRequestException 'Invalid number of expected values for claim tenant of issuer <issuer>: 2. Each additional claim should have at most 1 expected value.' and nothing created; actual 201 with the authorizer stored. Replay apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected (task#3).
5. Cause 4: GET /restapis/{restApiId}/authorizers after step 4. Expect no authorizer listed; actual the refused authorizer is item[0]. Replay apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected (task#4).
