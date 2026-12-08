Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway: the Cognito-authorizer missing-token scenario never reaches a verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: a REST stage behind a COGNITO_USER_POOLS authorizer never settles, so the missing-token refusal is unobservable.
AWS: recorded behavior only — the recorded scenario completes well inside the budget: a request to a method protected by a Cognito user-pool authorizer that carries no identity-source token is refused at the gateway (401 'Unauthorized' with x-amzn-ErrorType UnauthorizedException), and the backend function is NEVER invoked, which the check proves by the absence of its 'BACKEND-INVOKED <marker>' line.
Emulator: the check is cut off — 'Check timed out after 60.0s' — so the emulator never produces the state the recording shows (no refusal and/or no observable evidence that the backend did not run). Nothing after the timeout point is served.
Why: a client gets neither AWS's refusal nor a response at all; worse for this check's purpose, an unservable path cannot be distinguished from an overly permissive one, so the 'token missing ⇒ backend never ran' guarantee is unverifiable.
Fix: whichever leg of the scenario stalls — the execute-api front door's COGNITO_USER_POOLS authorizer path for a request with no identity source, and the stage/function observability it depends on. Diagnosis beyond 'no verdict within the budget' is not available from the replay output.
Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered. Open issues 20261029T070719Z-apigatewayv2-cognito-idp-lambda-an-http-api-route.md and 20261117T112621Z-apigateway-cognito-identity-cognito-idp-the-pool-s.md describe neighbouring Cognito-authorizer gaps but neither carries this check's replay key.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' — the check (SERVICES = apigateway, cognito-idp, lambda; GROUP overly-permissive) never reached any assertion, so no status, code or body was produced where the recording produces a gateway refusal with no backend invocation.

## Resolution

Cause 1 of 1 — FIXED, and fixed before this report was worked, which the report's own drift note
anticipates. Its observable claim — "no gateway refusal and no evidence about the backend is ever
observable" — does not hold on this build: a deployed method whose `authorizationType` is
`COGNITO_USER_POOLS` is decided at the edge, before its integration, from the api's own deployed
records and the key sets the user pools the authorizer's `providerARNs` name publish, and every
request is answered terminally on the connection it arrived on — `401`
`{"message":"Unauthorized"}` with `UnauthorizedException` in `x-amzn-errortype` for a value at
`Authorizer$identitySource` that no named pool signed, the integration's own envelope for a token
one of them minted — with the `AWS_PROXY` function's own log group holding exactly one line per
admitted request and nothing for a refused one. That decision lives in
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`authorization_refusal` -> `invoke/cognito_user_pools.rs::evaluate` -> `cognito_refusal`), its
wire form in `invoke/gateway_refusal.rs`, and the admitted path in `invoke/lambda_proxy.rs`. The
earlier reports carrying this same replay key are
`20261105T223150Z-apigateway-cognito-idp-lambda-a-deployed-rest-api.md`,
`20261119T065828Z-apigateway-cognito-idp-lambda-a-request-with-no.md`,
`20261127T012208Z-apigateway-cognito-idp-lambda-apigateway-a-get-on-a-cognito-user-pools.md`,
`20261130T233732Z-apigateway-cognito-idp-lambda-apigateway-the-cognito-user-pools-negative-path-reaches.md`
and `20261205T222509Z-apigateway-cognito-idp-lambda-apigateway-a-get-to-a-deployed-rest-stage.md`.

Added for this report, because it is the one level of the rule nothing had pinned — and the one
this check's own configuration gets: every cognito-gate suite in the tree creates its authorizer
with `authorizerResultTtlInSeconds` at `0`, "authorization caching is disabled", so that one row
cannot be decided by another's held result, while a `CreateAuthorizer` that leaves the member out
(what this check makes) has the documented default of 300 seconds in force. The new suite is
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_gate_holds_no_result_for_another_value.rs`:
one pool every authorizer names, a second pool none of them does, one `AWS_PROXY` function behind
five gated methods whose authorizers differ only in the TTL they carry (the member left out, `0`,
`1`, `300` and the published maximum `3600`), each driven through the same sequence — the pool's
token (admitted), then nothing at all, the header carrying nothing, a value that is no token, the
other pool's token (each refused), then the pool's token again (admitted) — so a held admission
would answer the four refusals after it and a held refusal would answer the admission at the end.
Every request is asserted on its own answer, and the backend's own log group is read afterwards:
one line per admitted request, carrying that request's own marker, and none for any refused one.
The whole scenario takes 3.4 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose recorded failure site is that fixed-window absence watch (`_stays_absent`, at
`time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator answers, reached
only after the refusal ahead of it was served and asserted.

## Steps to Reproduce
1. Create a Cognito user pool and a REST API method with a COGNITO_USER_POOLS authorizer over an AWS_PROXY Lambda integration that prints 'BACKEND-INVOKED <marker>'; deploy a stage.
2. GET the method with NO identity-source header.
3. The scenario does not complete within 60 s: no gateway refusal and no evidence about the backend is ever observable.
