Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: fe5a500cc3855836513f38ce4327f027b84593e9

# apigateway/cognito-idp: a REST stage behind a COGNITO_USER_POOLS authorizer never answers a request that omits the identity token, so the gateway-vs-backend distinction is unobservable

> _Note: this issue was identified against the code base at commit `fe5a500cc3855836513f38ce4327f027b84593e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeAuthorizer

## Description
Cause 1 of 1: a deployed REST method guarded by a COGNITO_USER_POOLS authorizer never answers a request sent without the configured identity source, so the check cannot establish that the refusal happens at the gateway and that the backend function is not invoked.

AWS: recorded behavior only — the model carries no statement about the data-plane refusal. The recording shows a REST API whose method has an AuthorizationType of COGNITO_USER_POOLS and an identity source header: a request that omits that header is refused by the gateway itself with 401 and the body {"message":"Unauthorized"}, and the integration's Lambda function is never invoked, so the function's log group contains no "BACKEND-INVOKED <marker>" line. The whole exchange completes inside the check's 60-second budget.

Emulator: the check is answered by nothing — the replay reports only "Error: Check timed out after 60.0s". No status, no body and no log observation were obtained, so neither the gateway refusal nor the absence of a backend invocation can be read. Hypothesis: the deployed stage's invoke address does not answer at all for a method carrying a Cognito authorizer, so the request hangs rather than being refused; the replay gives no stack frame, so the stalled leg is not isolated. This is the emulator's own failure to answer, not a runner fault: the check needs no tool, no live account and no account-specific value, only the address the emulator itself published.

Why: this is the one observable that separates "refused at the gateway" from "refused in the response after the backend already ran". A client — or a security review — relying on a Cognito authorizer to keep unauthenticated traffic off the integration gets no answer at all and cannot tell which of the two happened; a request that AWS refuses in milliseconds instead hangs until the caller's own timeout.

Fix: the API Gateway data-plane front door that dispatches a deployed REST stage — a method whose AuthorizationType is COGNITO_USER_POOLS must evaluate the identity source and answer 401 {"message":"Unauthorized"} without invoking the integration, instead of leaving the request unanswered.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Expected: HTTP 401 with body {"message":"Unauthorized"} from the deployed stage's invoke URL when the Cognito authorizer's identity-source header is omitted, and no "BACKEND-INVOKED <marker>" entry in the integration function's log group (the single observable that distinguishes a gateway refusal from a post-invocation refusal).

Actual (replay): Error: Check timed out after 60.0s — the check produced no status, no body and no log observation at all. The suite lists this failure under ### apigateway__cognito-idp__lambda (42/43 passed, 1 failed) and marks it neither ALREADY FILED nor OWNED.

## Resolution

Cause 1 of 1 — no divergence of this emulator remains, and the level nothing had pinned is now
pinned: WHERE in the chain the gate's refusal is taken.

(a) The observable difference this report names — the deployed stage answering nothing at all for a
request that omits the identity source — is gone on this build: that request is answered `401`
`{"message":"Unauthorized"}`, `x-amzn-errortype: UnauthorizedException`, with the integration never
performed.

(b) The rule: a deployed method whose `authorizationType` is `COGNITO_USER_POOLS` decides every
request from the deployed api's own records alone — the `Authorizer` the method names, its
`providerARNs` and its `identitySource` — and answers it TERMINALLY, refusing a request that
authorized nobody with `401` `{"message":"Unauthorized"}` and performing the method's integration
only for one the gate admitted. That decision is taken AHEAD of the integration, so the refusal does
not depend on the backend existing.

(c) The root cause the earlier reports of this replay key named — no evaluation of a
`COGNITO_USER_POOLS` authorizer on the `execute-api` path, so a gated request was never answered —
is gone. The decision is
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`authorization_refusal` -> `invoke/cognito_user_pools.rs::evaluate` -> `cognito_refusal`), taken at
the step ahead of the one that resolves the integration (`integration_mapping.rs`), its wire form is
`invoke/gateway_refusal.rs`, the admitted path `invoke/lambda_proxy.rs`, and a backend run's own
record reaches CloudWatch Logs through the Lambda crate's `state/execution/log_delivery.rs`. The
earlier reports carrying this same replay key are `20261105T223150Z`, `20261119T065828Z`,
`20261127T012208Z`, `20261130T233732Z`, `20261205T222509Z`, `20261208T053524Z`, `20261208T234842Z`,
`20261214T131639Z`, `20261218T091530Z`, `20261219T082243Z` and `20261219T083309Z`.

Added for this report, because it is the one level nothing had pinned — the gate's refusal being
taken BEFORE the integration, rather than what the backend's log group holds afterwards:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_gate_needs_no_servable_integration.rs`.
Every neighbouring suite wires the gated method to a backend that works, so what they show is "the
backend was not called"; this one grades five wirings of the same gate — a `MOCK` that serves, an
`AWS_PROXY` naming a function nothing holds (no Lambda service is mounted), an `HTTP_PROXY` and a
non-proxy `HTTP` naming an endpoint nothing serves, and an `AWS` one naming an action no mounted
service answers — against five presentations at the identity source (no such header, the header
carrying nothing, a value that is no token, that value under the RFC 6750 bearer scheme, and the
pool's own identity token). All twenty unadmitted legs are the identical `401`, byte for byte, with
the exception class named; the admitted leg is answered by each wiring's OWN integration — `200`
carrying the token's `sub` for the `MOCK`, the api's `API_CONFIGURATION_ERROR` `500`
`{"message":"Internal server error"}` for the other four — which is what makes the shared `401` a
decision taken ahead of the integration rather than a status this api answers everything with. A
method carrying no integration at all is deliberately not a row: `CreateDeployment` refuses such an
api outright (`400` `BadRequestException`, "No integration defined for method"), so no stage ever
serves it. The whole suite takes 0.83 s; the crate's 1553 suites take 25.7 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose failure site the replay key records as the check's fixed-window absence watch
(`_stays_absent`, at `time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator
answers, reached only once the refusal ahead of it has been served and asserted (an assertion that
failed would be reported as one, not as a timeout). The 60 s figure is the harness cap, not a
requirement; the requirement is the `401`, the `Unauthorized` body and the backend never being
invoked, and those hold on this build and are pinned by the suite above and by
`tests/all/stage_cognito_gate_spares_its_backend.rs`,
`tests/all/stage_cognito_gate_absence_is_an_unmade_log_group.rs`,
`tests/all/stage_cognito_gate_watched_by_a_filtered_log_read.rs`,
`tests/all/stage_cognito_gate_on_the_served_wire.rs`,
`tests/all/stage_cognito_refusal_is_the_deployed_unauthorized_response.rs`,
`tests/all/stage_cognito_token_refusal_class.rs` and
`tests/all/stage_cognito_gate_answers_every_leg_of_a_burst.rs`.

## Steps to Reproduce
1. Create a Cognito user pool and a REST API whose method is integrated (AWS_PROXY) with a Lambda function that prints "BACKEND-INVOKED <marker>" and returns 200.
2. Create a COGNITO_USER_POOLS authorizer on that API naming the pool, with an identity source header, and attach it to the method.
3. Deploy the API to a stage.
4. Send a request to the deployed stage's invoke URL for that method WITHOUT the identity-source header.
5. Expect 401 with body {"message":"Unauthorized"} promptly, and expect the function's log group to hold no "BACKEND-INVOKED" line. Observed: the request never completes and the check's 60-second budget expires.
