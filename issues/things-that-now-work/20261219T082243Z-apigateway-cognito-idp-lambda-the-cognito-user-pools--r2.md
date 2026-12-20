Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# apigateway__cognito-idp__lambda: the COGNITO_USER_POOLS authorizer missing-token scenario reaches no verdict — the check is killed at its 60 s cap

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Cause 1 of 1: the scenario that pins a COGNITO_USER_POOLS authorizer's refusal of an unauthenticated request never completes, so the emulator's behavior on that security control is unobservable.

AWS: a REST method whose authorizationType is COGNITO_USER_POOLS with an authorizer of type COGNITO_USER_POOLS (providerARNs naming the user pool, identitySource method.request.header.Authorization) answers HTTP 401 with error code/body {"message":"Unauthorized"} to a request that carries no Authorization header, and likewise to one carrying an invalid token, and in NEITHER case does the integration run — the backend Lambda is not invoked, so no log line of it appears. The same method answers 200 and does invoke the backend when the request carries a real IdToken minted for that pool. Each of these steps is a bounded request/response: CreateAuthorizer, CreateDeployment/CreateStage and the user-pool sign-in all answer promptly, and the first request through the freshly deployed stage settles within the check's polling window. (recorded behavior only for the 401 body text; the Smithy model describes CreateAuthorizer's COGNITO_USER_POOLS type and providerARNs but not the gateway's runtime refusal.)

Emulator: the check reaches no verdict — it is killed at its 60 s cap, having asserted nothing. Because it dies before any assertion, neither the 401 status, nor the Unauthorized body, nor the crucial negative (that the backend was NOT invoked) is observed. The scenario's bounded waits are the Cognito permanent-password settle, the CreateFunction role-propagation retry (60 s budget) and the invoke-URL poll through the new stage, any of which outliving the cap leaves the whole security control untested.

Why: this is the one check in this service that distinguishes 'rejected at the gateway' from 'rejected in the response but the backend already ran'. While it cannot complete, an authorizer that lets an unauthenticated request reach the integration would pass unnoticed — the emulator could be arbitrarily permissive here and nothing would say so.

Fix: whichever of the setup legs does not settle — the cognito-idp admin sign-in path (AdminSetUserPassword then AdminInitiateAuth with ADMIN_USER_PASSWORD_AUTH), the lambda CreateFunction/function-active path, or the apigateway CreateDeployment/CreateStage path that must make the deployed stage's invoke URL answer — must answer within its bounded window, and the apigateway authorizer evaluation must then serve 401 without invoking the integration.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Expected: a GET through the deployed stage with no Authorization header answers HTTP 401 with body {"message":"Unauthorized"} and the backend function's log group contains no 'BACKEND-INVOKED <marker>' line; the same request with an invalid token answers 401 and likewise does not invoke the backend; with a valid IdToken it answers 200 and the backend line appears.

Actual (replay of apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered):
  Error: Check timed out after 60.0s

No assertion was reached, so no status, error code or body was observed — the divergence is that the scenario never completes. The 60 s figure is the harness cap, not a requirement; the marker name in the backend log line is a per-run value.

## Resolution

Cause 1 of 1 — FIXED, and fixed before this report was worked, which the report's own drift note
anticipates.

(a) The difference this report claims — that one of the scenario's setup legs does not settle, so
the `COGNITO_USER_POOLS` security control reaches no verdict and neither the no-token `401`, the
invalid-token `401`, the absence of a backend run, nor the valid-token `200` is observable — does
not hold on this build. Every leg it names answers as a bounded request/response, and the whole
scenario runs end to end in seconds.

(b) The rule: a request to a DEPLOYED method whose `authorizationType` is `COGNITO_USER_POOLS` is
decided at the edge, BEFORE its integration, from what the request presented at the authorizer's
`Authorizer$identitySource` and the key sets the user pools its `providerARNs` name publish — a
value no listed pool signed authorized nobody and is answered terminally `401`
`{"message":"Unauthorized"}` with `UnauthorizedException` in `x-amzn-errortype`, with no
integration performed, so that request leaves NOTHING in the backend function's default log group
(which comes into being only when a RUN of that function writes there: until then a prefix listing
reports it not at all and a read of it is refused `ResourceNotFoundException`, "The specified log
group does not exist."), while a token a listed pool minted reaches the integration, which runs
exactly once per admitted request. And every setup call of the scenario leaves its resource usable
with no unbounded wait: the sign-in made right after `AdminSetUserPassword` with `Permanent` true
answers an `AuthenticationResult`, a created function reaches `Active` within the one span the
clock owes that transition, and a stage `CreateStage` makes over a `CreateDeployment` that named no
stage serves the FIRST request through it.

(c) The root cause the earlier reports of this replay key named — no evaluation of a
`COGNITO_USER_POOLS` authorizer in the `execute-api` data plane, so a gated request was never
answered — is gone: the decision is
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`authorization_refusal` -> `invoke/cognito_user_pools.rs::evaluate` -> `cognito_refusal`), its
wire form `invoke/gateway_refusal.rs`, the admitted path `invoke/lambda_proxy.rs`, and the
backend's own record is delivered by the Lambda crate's `state/execution/log_delivery.rs`. The
earlier reports carrying this same replay key are `20261105T223150Z`, `20261119T065828Z`,
`20261127T012208Z`, `20261130T233732Z`, `20261205T222509Z`, `20261208T053524Z`, `20261208T234842Z`,
`20261214T131639Z` and `20261218T091530Z`.

Added for this report, because it is the one level nothing had pinned — the EXISTENCE of the
channel this check reads its crucial negative through, rather than what that channel holds:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_gate_absence_is_an_unmade_log_group.rs`.
It drives this report's own scenario in the shape its Steps to Reproduce give (pool, app client,
user, permanent password, admin sign-in, a `python3.12` function created from a .zip and polled to
`Active`, the api, the `COGNITO_USER_POOLS` authorizer, the `AWS_PROXY` integration, the invoke
grant, a `CreateDeployment` naming no stage and the `CreateStage` over it) and grades eight
presentations on all three reads of the backend's group: before any admitted request the group is
listed by no prefix read and both `FilterLogEvents` and `DescribeLogStreams` are refused
`ResourceNotFoundException` with the sentence for a missing log group — so the absence is the
refusal, not a vacuous empty page — the first admitted request creates it with its stream and its
own line, and the refusals after it add neither a group, a stream nor an event. The whole suite
takes 2.55 s; the same scenario against the STARTED binary over TLS
(`core/router/tests/all/apigateway_started_cognito_user_pools_gate.rs`) takes 2.97 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose failure site the replay key records as the check's fixed-window absence watch
(`_stays_absent`, at `time.sleep(interval_s)`) — a span the check sleeps out whatever this
emulator answers, reached only once the refusals ahead of it have been served and asserted (an
assertion that failed would be reported as one, not as a timeout). This report itself calls the
60 s figure "the harness cap, not a requirement" and states the requirement as the `401`, the
`Unauthorized` body and the backend never being invoked: those hold on this build and are pinned by
the suite above and by `tests/all/stage_cognito_gate_spares_its_backend.rs`,
`tests/all/stage_cognito_gate_watched_by_a_filtered_log_read.rs`,
`tests/all/stage_cognito_gate_on_the_served_wire.rs`,
`tests/all/stage_cognito_gate_metered_refusals.rs` and
`tests/all/stage_cognito_gate_answers_every_leg_of_a_burst.rs`.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point apigateway, cognito-idp and lambda clients at it.
2. Create a user pool and an app client, create a user and set a permanent password, then AdminInitiateAuth with ADMIN_USER_PASSWORD_AUTH to obtain an IdToken; time each call.
3. Create a Lambda function that prints 'BACKEND-INVOKED <marker>' and returns 200; wait for it to go Active.
4. Create a REST API, add a method with authorizationType COGNITO_USER_POOLS and an authorizer of type COGNITO_USER_POOLS (providerARNs = the pool ARN, identitySource method.request.header.Authorization) wired to the function as an AWS_PROXY integration; CreateDeployment and CreateStage.
5. GET the stage invoke URL with no Authorization header, then with a garbage token, then with the real IdToken; after each, read the function's log group.
6. Compare the status, error code and body against the AWS behavior above, and note which of steps 2-5 does not settle within its bounded window.
