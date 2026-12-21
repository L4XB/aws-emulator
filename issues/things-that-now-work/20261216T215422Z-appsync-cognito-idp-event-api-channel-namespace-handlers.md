Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cognito-idp.on-publish-handler-receives-each-cognito-publishers-sub-username-and-groups appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group appsync__cognito-idp.on-subscribe-unauthorized-rejects-cognito-user-from-another-users-inbox appsync__cognito-idp.event-publish-with-token-from-unconfigured-user-pool-rejected
Issue-Key: appsync__cognito-idp.on-publish-handler-receives-each-cognito-publishers-sub-username-and-groups|run#23|AssertionError|assert [s["index"] for s in answer["successful"]] == [0], (
Issue-Key: appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group|run#29|AssertionError|assert sorted(s["index"] for s in answer["successful"]) == [0, 1] and answer["failed"] == [], (
Issue-Key: appsync__cognito-idp.on-subscribe-unauthorized-rejects-cognito-user-from-another-users-inbox|run#23|AssertionError|assert granted == {"type": "subscribe_success"}, f"alice's own inbox answered {granted!r}"
Issue-Key: appsync__cognito-idp.event-publish-with-token-from-unconfigured-user-pool-rejected|run#25|AssertionError|assert refused == _UNAUTHORIZED, f"the foreign pool's publish answered {refused!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# appsync__cognito-idp: Event API channel-namespace handlers get no Cognito identity, and a token from an unconfigured user pool is accepted (2 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishEvents (Event API publish/subscribe)

## Description
Two net-new root causes in the AppSync Event API data plane when the API's auth mode is AMAZON_COGNITO_USER_POOLS.

Cause 1 of 2: the channel-namespace handler invocation carries no identity context.
AWS: when an Event API channel namespace has an onPublish/onSubscribe handler and the request is authorized with a user-pool token, the handler's event carries `ctx.identity` populated from the token's claims — at least `sub`, `username` (cognito:username) and `groups` (cognito:groups) — so a handler may read `ctx.identity.sub`, `ctx.identity.username` and `ctx.identity.groups`. Recorded behavior only for the exact shape; the recordings show handlers reading those members and succeeding.
Emulator: `ctx.identity` is undefined, so every handler aborts inside the emulator's JS runtime. Publishes come back 200 with each item in `failed` carrying code `InternalFailureException` and message "Error: cannot read property 'sub' of undefined\n    at onPublish (channel-namespace-handlers:4:10)" (and the same message for 'groups' at onPublish:5:18), and subscribes come back `{'type': 'subscribe_error', 'errors': [{'errorType': 'UnauthorizedException', 'message': "Error: cannot read property 'username' of undefined\n    at onSubscribe (channel-namespace-handlers:5:66)"}]}`. The fixed text of those messages is the runtime's own "cannot read property '<member>' of undefined" plus the handler frame; the member name and frame are the variable parts — none of it should appear at all, because AWS runs the handler to completion.
Why: a client whose handler authorizes or stamps events from the caller's identity (group gating, per-user inbox routing, author stamping) sees every publish fail with InternalFailureException and every subscribe fail with UnauthorizedException, and cannot distinguish a real authorization denial from the emulator's crash.
Fix: the Event API publish/subscribe path that builds the handler invocation context — it must populate the identity object from the verified user-pool token's claims before invoking the namespace handler.
Traces: appsync__cognito-idp.on-publish-handler-receives-each-cognito-publishers-sub-username-and-groups, appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group, appsync__cognito-idp.on-subscribe-unauthorized-rejects-cognito-user-from-another-users-inbox.

Cause 2 of 2: a publish bearing a token from a user pool the API does not list is accepted.
AWS: AMAZON_COGNITO_USER_POOLS authorization admits only tokens issued by the user pool configured on the API; a token from another (unconfigured) pool is refused — the publish is not performed and the caller is told it is unauthorized (401/UnauthorizedException), not given per-item success.
Emulator: the foreign pool's publish answered (200, {'failed': [], 'successful': [{'identifier': ..., 'index': 0}]}) — the event was accepted and delivered.
Why: any caller holding a token from ANY pool the emulator knows can write to another tenant's channel; an authorization regression in the API's Cognito configuration is invisible under test.
Fix: the Event API request authorizer — the issuer/pool binding check of the presented JWT against the API's configured user-pool authorizer.
Traces: appsync__cognito-idp.event-publish-with-token-from-unconfigured-user-pool-rejected.

## Evidence
Cause 1 — expected: handler runs with the publisher's identity and the batch succeeds / is rejected by the handler's own rule. Actual: {'failed': [{'identifier': ..., 'index': 0, 'code': 'InternalFailureException', 'message': "Error: cannot read property 'sub' of undefined\n    at onPublish (channel-namespace-handlers:4:10)\n"}], 'successful': []}; also "...property 'groups' of undefined at onPublish (channel-namespace-handlers:5:18)" and subscribe_error "...property 'username' of undefined at onSubscribe (channel-namespace-handlers:5:66)".
Cause 2 — expected: the publish is refused as unauthorized. Actual: (200, {'failed': [], 'successful': [{'identifier': '6160da28-02ae-4d5e-92c8-87291fd04283', 'index': 0}]}).

## Steps to Reproduce
1. Create a user pool and a second, unrelated user pool. 2. Create an AppSync Event API whose channel namespace has onPublish/onSubscribe handlers and whose auth mode is AMAZON_COGNITO_USER_POOLS bound to the first pool. 3. Sign in a user of the first pool, publish an event, and observe the handler sees no identity (InternalFailureException 'cannot read property ... of undefined'). 4. Publish with an access token minted by the SECOND pool and observe the event is accepted with HTTP 200 and a successful item instead of being refused.
