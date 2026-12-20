Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__lambda.event-api-lambda-authorizer-operation-names-connect-subscribe-and-publish appsync__lambda.event-api-lambda-authorizer-without-appsync-invoke-permission-rejected appsync__lambda.event-api-lambda-authorizer-event-carries-publish-request-context appsync__lambda.event-api-lambda-authorizer-handler-context-reaches-publish-identity
Issue-Key: appsync__lambda.event-api-lambda-authorizer-operation-names-connect-subscribe-and-publish|run#17|AssertionError|assert (refused.get("type"), _errors(refused)) == ("connection_error", [_DENIED]), (
Issue-Key: appsync__lambda.event-api-lambda-authorizer-without-appsync-invoke-permission-rejected|run#25|AssertionError|assert (status, body) == (400, _NOT_INVOKABLE), (
Issue-Key: appsync__lambda.event-api-lambda-authorizer-event-carries-publish-request-context|run#19|AssertionError|raise AssertionError("no probe publish reached the subscriber")
Issue-Key: appsync__lambda.event-api-lambda-authorizer-handler-context-reaches-publish-identity|run#20|AssertionError|raise AssertionError("no probe publish reached the subscriber")
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync__lambda: 3 net-new causes — an Event API Lambda authorizer's decision is ignored on connect, a publish whose authorizer cannot be invoked is accepted, and authorized publishes never reach subscribers

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishEvents

## Description
Three independent divergences in the Event API's AWS_LAMBDA authorization path. Each cause is numbered; a fixer must close all three.

Cause 1 of 3: a Lambda authorizer that denies the connect operation is ignored.
AWS: recorded behavior only (reference: Event API Lambda authorization). The authorizer is invoked per operation (connect, subscribe, publish) and its isAuthorized=false for connect closes the handshake with {"type": "connection_error", "errors": [{"errorType": "UnauthorizedException", "message": "You are not authorized to make this call."}]} (fixed text).
Emulator: the realtime connection made with a token the authorizer denies for connect is answered {"type": "connection_ack", "connectionTimeoutMs": 300000}, i.e. the authorizer's decision for the operation is not honored.
Why: a client's authorizer cannot gate connections — a principal AWS refuses is connected, which is an authorization bypass.
Fix: the Event API connect path's handling of the Lambda authorizer response (per-operation decision).
Traces: appsync__lambda.event-api-lambda-authorizer-operation-names-connect-subscribe-and-publish

Cause 2 of 3: a publish whose authorizer function AppSync may not invoke is accepted.
AWS: when the authorizer Lambda carries no resource policy allowing appsync.amazonaws.com to invoke it, the HTTP publish is refused with HTTP 400 and body {"errors": [{"errorType": "BadRequestException"}]} — a bare error type with no message — and nothing is published.
Emulator: answers HTTP 200 with {"failed": [], "successful": [{identifier, index}]}, i.e. a missing lambda:InvokeFunction permission does not stop the publish.
Why: the emulator accepts traffic AWS refuses, so a misconfigured authorizer looks healthy and every publish is treated as authorized.
Fix: the Event API publish path's authorizer invocation (permission check and its 400 refusal).
Traces: appsync__lambda.event-api-lambda-authorizer-without-appsync-invoke-permission-rejected

Cause 3 of 3: with a Lambda authorizer in place, an accepted publish never reaches the subscriber.
AWS: after a subscribe is accepted on the realtime channel, a publish to that channel is delivered to the subscriber as a data frame, which is how the authorizer's event/context can be observed downstream.
Emulator: the probe publish is accepted but no data frame ever arrives on the subscribed socket ("no probe publish reached the subscriber").
Why: publish/subscribe does not work end-to-end under Lambda authorization: the publisher is told the event succeeded while no subscriber receives it. The open issue 20261207T065303Z-appsync-lambda-an-event-api-publish-to-a.md reports non-delivery for a DIRECT Lambda onPublish handler; this is the AWS_LAMBDA-authorized channel path and is not covered by it.
Fix: the Event API publish-to-subscriber delivery path for channels under AWS_LAMBDA authorization.
Traces: appsync__lambda.event-api-lambda-authorizer-event-carries-publish-request-context, appsync__lambda.event-api-lambda-authorizer-handler-context-reaches-publish-identity

## Evidence
appsync__lambda.event-api-lambda-authorizer-operation-names-connect-subscribe-and-publish: "a connection with a subscribe-only token answered {'type': 'connection_ack', 'connectionTimeoutMs': 300000}"; expected ('connection_error', [{'errorType': 'UnauthorizedException', 'message': 'You are not authorized to make this call.'}]).
appsync__lambda.event-api-lambda-authorizer-without-appsync-invoke-permission-rejected: "a Lambda-authorized publish without invoke permission was answered HTTP 200: {'failed': [], 'successful': [{'identifier': '…', 'index': 0}]}"; expected (400, {'errors': [{'errorType': 'BadRequestException'}]}).
appsync__lambda.event-api-lambda-authorizer-event-carries-publish-request-context and …-handler-context-reaches-publish-identity: both raise AssertionError('no probe publish reached the subscriber') after the connection was acked and the subscription accepted.

## Steps to Reproduce
1. Create a Lambda authorizer function returning isAuthorized based on the operation in the event, and CreateApi (Event API) with authProviders/connectionAuthModes/defaultPublishAuthModes AWS_LAMBDA.
2. Open the realtime socket with a token the authorizer denies for 'connect' -> observe connection_ack instead of connection_error/UnauthorizedException.
3. Remove the lambda:InvokeFunction permission for appsync.amazonaws.com and POST /event -> observe HTTP 200 with a 'successful' entry instead of HTTP 400 BadRequestException.
4. Subscribe on the realtime channel, then POST a probe publish to the same channel -> no data frame is delivered to the subscriber.
