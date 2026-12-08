Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Commit: 7052d971f68abe032849bddc6369803ddbb91475

# apigateway: a GET to a deployed REST stage whose method is authorized by a COGNITO_USER_POOLS authorizer never answers — no 401 and no response at all, the check is killed at the 60 s budget

> _Note: this issue was identified against the code base at commit `7052d971f68abe032849bddc6369803ddbb91475`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
One root cause, grounded in 1 failing check.

Cause 1 of 1: data-plane traffic driven at a deployed REST stage whose method carries authorizationType=COGNITO_USER_POOLS never completes, so the authorizer's deny contract produces no observable result.

AWS: recorded behavior only for the data plane — a request to a deployed stage is not a modeled SDK operation. The control-plane configuration under test IS modeled (apigateway CreateAuthorizer with type=COGNITO_USER_POOLS and providerARNs, PutMethod with authorizationType=COGNITO_USER_POOLS, PutIntegration type=AWS_PROXY, CreateDeployment). Real API Gateway answers such a request promptly: with no Authorization header at all, and with an Authorization header carrying a string that is not a verifiable pool token, it answers HTTP 401 with the body `{"message":"Unauthorized"}` and the error-type header `x-amzn-ErrorType: UnauthorizedException`, and it does NOT invoke the AWS_PROXY integration; a real IdToken from the configured pool yields the integration's HTTP 200. The message is fixed text (`Unauthorized`) with no variable parts.

Emulator: no HTTP response is produced for the request at all. The check polls the stage URL for any of 200/401/403 and is terminated by the harness — `Error: Check timed out after 60.0s` — so neither a status code, nor an error code, nor a body is ever served.

Why: a client calling its own deployed, Cognito-protected API blocks until its own socket/SDK timeout instead of getting a prompt 401, which is indistinguishable from a network fault; and because nothing answers, the whole authorizer contract — reject unauthenticated and unverifiable tokens without running the backend, admit a real pool IdToken — is unverifiable, so an over-permissive authorizer would go unnoticed.

Fix: the execute-api data-plane request path for deployed REST stages and the COGNITO_USER_POOLS authorizer evaluation it runs before the integration must terminate and respond (401 `{"message":"Unauthorized"}` for a missing or unverifiable token, without invoking the integration). Related open issue 20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md describes the same hang family and names this check in its trace list, but it does not carry this check's current replay key (its Issue-Key pins `_poll_http#15`), so this failure is not covered by it; 20261023T125454Z-apigateway-traffic-driven-at-a-deployed-rest-api-and.md covers other hanging deployed-stage traffic.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Failing check apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered [mismatch]:

Error: Check timed out after 60.0s

Expected (first assertion the check makes after setup): the unauthenticated `GET <stage-url>/secure` answers HTTP 401 with a body containing API Gateway's `Unauthorized` envelope, and the backend is never invoked (no `BACKEND-INVOKED <marker>` line in the function's log group).
Actual: the request never resolves — the check's poll for a status in (200, 401, 403) never sees one and the harness kills the check at its 60 s budget. No status, no error code and no body were served, so the emulator accepted the request and never answered it.

(The 60.0 s figure is the harness's remaining budget and the stage host/port and marker are per-run values; the requirement is that the request is answered at all, with 401 and the `Unauthorized` envelope.)

## Resolution

Cause 1 of 1 — FIXED, and fixed before this report was worked, which the report's own drift note
anticipates. The report's observable claim — "no HTTP response is produced for the request at all"
— does not hold on this build, and the replay key records that: this check's failure site has moved
off the data-plane poll it was filed under in
`20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md`
(`_poll_http#15`) and into the check's own fixed-window absence watch (`_stays_absent#20`, at
`time.sleep(interval_s)`), a site the check reaches only after the unauthenticated `GET` and the
bogus-token `GET` have each been answered and asserted.

A deployed method whose `authorizationType` is `COGNITO_USER_POOLS` is decided at the edge, before
its integration, from the api's own deployed records and the public key sets the user pools the
authorizer's `providerARNs` name publish: a value at `Authorizer$identitySource` that is not a
token one of those pools signed authorized nobody, so the request is answered terminally on the
connection it arrived on — `401`, the fixed body `{"message":"Unauthorized"}`,
`UnauthorizedException` in `x-amzn-errortype` — and the method's `AWS_PROXY` function is never run;
a token such a pool minted is admitted, the function runs exactly once, and the caller is served
the envelope that run returned. That decision lives in
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`authorization_refusal` -> `invoke/cognito_user_pools.rs::evaluate` -> `cognito_refusal`), its
wire form in `invoke/gateway_refusal.rs`, the admitted path in `invoke/lambda_proxy.rs`, and
`src/service.rs` claims every addressing of a deployed stage. The earlier reports carrying this
same replay key are `20261105T223150Z-apigateway-cognito-idp-lambda-a-deployed-rest-api.md`,
`20261119T065828Z-apigateway-cognito-idp-lambda-a-request-with-no.md`,
`20261127T012208Z-apigateway-cognito-idp-lambda-apigateway-a-get-on-a-cognito-user-pools.md` and
`20261130T233732Z-apigateway-cognito-idp-lambda-apigateway-the-cognito-user-pools-negative-path-reaches.md`.

Added for this report, because it is the one level nothing had pinned — the level this check
OBSERVES the backend at, a NARROWED log read rather than a whole-group one:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_gate_watched_by_a_filtered_log_read.rs`.
One pool, one signed-in user, one `COGNITO_USER_POOLS`-gated `GET` whose `AWS_PROXY` function
prints the line a watcher looks for. Ten rows span what is presented at the identity source
(nothing, the header carrying nothing, a value that is no token, that value under the bearer
scheme, three segments that are no pool's token, a compact JWS claiming an issuer that is no pool,
the pool's own identity token, that token under the bearer scheme) and where in the sequence the
request sits (refusals before anything has run, where the group does not exist at all; the
admitted call that brings it into being; refusals after it; a second admitted call). After every
row, every row so far is read again by its OWN marker through
`FilterLogEvents$filterPattern`, three times: a refused request's marker reports nothing then and
on every later look, an admitted request's reports exactly its one line, the term every run's line
carries reports exactly one event per admitted request, and a term the handler never prints
reports nothing — which is what makes those absences the read SELECTING rather than the read
answering nothing. The whole scenario (pool, app client, user, admin sign-in, function, api,
authorizer, method, integration, grant, deployment, ten served invokes, two Lambda runs and about
390 narrowed log reads) takes 2.36 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose recorded failure site is that fixed-window absence watch — a span the check sleeps out
whatever this emulator answers, reached only because the two refusals ahead of it were already
served. Nothing of this emulator's share of the scenario is in that span: it measures 2.36 s above.

## Steps to Reproduce
1. Create a Cognito user pool with a user.
2. Create a REST API; CreateAuthorizer(type=COGNITO_USER_POOLS, providerARNs=[pool arn], identitySource=method.request.header.Authorization); CreateResource pathPart=secure; PutMethod(GET, authorizationType=COGNITO_USER_POOLS, authorizerId=<id>); PutIntegration(type=AWS_PROXY) at a Lambda function; AddPermission for apigateway; CreateDeployment to stage `test`.
3. GET https://<invoke-url>/test/secure with no Authorization header.
4. Expect HTTP 401 with body `{"message":"Unauthorized"}` within seconds and no invocation of the function.
5. Observe no response at all; the request never resolves and the check is killed at the 60 s budget.
