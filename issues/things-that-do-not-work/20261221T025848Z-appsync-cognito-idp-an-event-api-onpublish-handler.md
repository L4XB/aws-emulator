Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group
Issue-Key: appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group|run#35|AssertionError|assert (status, body) == (403, {"errors": [{"errorType": "CustomErrorException",
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: af69c0038fb721a4248d771945fe5d8e1944009d

# appsync__cognito-idp: an Event API onPublish handler that calls util.error answers HTTP 200 with per-event InternalFailureException failures instead of refusing the whole publish with 403 CustomErrorException

> _Note: this issue was identified against the code base at commit `af69c0038fb721a4248d771945fe5d8e1944009d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishEvent

## Description
Cause 1 of 1: when an Event API channel-namespace onPublish handler calls `util.error(<message>)`, the emulator still answers the HTTP publish with 200 and reports the rejection as per-event entries in the `failed` array, with the wrong error code and a JavaScript stack trace glued onto the message, instead of refusing the WHOLE publish with HTTP 403 and AppSync's handler-error envelope. Failing check: appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group.

AWS: recorded behavior only — the Event API data plane (POST /event on the API's HTTP DNS endpoint) is not in the appsync Smithy model (its 74 modeled operations are all control plane: CreateApi, CreateChannelNamespace, ... — no publish operation), so there is no modeled error shape for this path. Per AWS's channel-namespace-handlers contract (https://docs.aws.amazon.com/appsync/latest/eventapi/channel-namespace-handlers.html), an onPublish handler that raises via `util.error` fails the ENTIRE publish request: the HTTP status is 403 and the body is exactly `{"errors": [{"errorType": "CustomErrorException", "message": "<the string passed to util.error>"}]}`. No event of that batch is broadcast, so a subscriber on the channel receives nothing. Message rule for this error class: the fixed text is the `errorType` value `CustomErrorException`; the `message` member is the variable part and is verbatim the single string the handler passed to `util.error` (in the check: the handler's group-membership refusal sentence), with NO appended stack frames and no `errorInfo`. The body carries only the top-level `errors` array — no `successful`/`failed` members at all, because the request was refused rather than partially applied.

Emulator: the publish is answered 200 and the body is the normal partial-success envelope with every event moved into `failed`: `{'failed': [{'identifier': <uuid>, 'index': 0, 'code': 'InternalFailureException', 'message': 'Error: publisher is not in the publishers group\n    at raise (@aws-appsync/utils:3:65)\n    at onPublish (channel-namespace-handlers:7:10)\n'}, {... 'index': 1 ...}], 'successful': []}`. Three things diverge together and are one cause (the handler-error-to-response mapping of the publish path): (a) the status is 200 instead of 403, (b) the envelope is the per-event `successful`/`failed` shape instead of the top-level `errors` shape, and (c) the classification/wording is `code: InternalFailureException` plus a rendered JS stack trace instead of `errorType: CustomErrorException` with the bare handler message. Note the stack-frame text and the per-event `identifier` UUIDs are per-run values, not requirements; the status, the envelope shape, the error type and the message text are.

Why: a client cannot tell a refused publish from a served one. SDKs and HTTP clients branch on the 2xx/4xx boundary, so an authorization refusal written by the namespace handler looks like a successful call whose events happened to fail server-side; retry logic will retry an authorization failure it should surface, and nothing distinguishes a handler-authored refusal (`CustomErrorException`, the caller's fault) from an emulator-side internal fault (`InternalFailureException`, retryable). A client that reads `errors[0].message` to show the handler's own refusal text instead sees a JavaScript stack trace or no `errors` member at all.

Fix: the Event API HTTP publish path's onPublish handler-result mapping in the appsync service — when the handler terminates via `util.error`, it must short-circuit the whole request (no per-event disposition, no broadcast to subscribers) and serialize the 403 `{"errors":[{"errorType":"CustomErrorException","message":<handler message>}]}` envelope; the handler message must be carried through unmodified rather than wrapped in a rendered stack trace, and `InternalFailureException` must stay reserved for emulator-side faults. Related but distinct open issues on this same surface, none of which covers this mapping: 20261217T032104Z-appsync-logs-2-net-new-causes-the-event.md (missing x-amzn-RequestId on the publish response) and 20261217T042729Z-appsync-5-net-new-causes-in-the-realtime.md (realtime subscribe/close frames).

Traces: appsync__cognito-idp.on-publish-error-rejects-whole-batch-from-user-outside-cognito-group.

## Evidence
Expected (AWS): the outsider's publish is answered status=403 with body {"errors": [{"errorType": "CustomErrorException", "message": "publisher is not in the publishers group"}]} (the message being verbatim the string the onPublish handler passed to util.error), and none of the batch's events reaches the subscribed WebSocket client.

Actual (emulator): AssertionError: the outsider's publish answered status=200 body={'failed': [{'identifier': '75b53cd0-9534-4e3c-9e75-c730338ae2c1', 'index': 0, 'code': 'InternalFailureException', 'message': 'Error: publisher is not in the publishers group\n    at raise (@aws-appsync/utils:3:65)\n    at onPublish (channel-namespace-handlers:7:10)\n'}, {'identifier': '38adbc95-d671-4781-9a0b-438988f2af96', 'index': 1, 'code': 'InternalFailureException', 'message': 'Error: publisher is not in the publishers group\n    at raise (@aws-appsync/utils:3:65)\n    at onPublish (channel-namespace-handlers:7:10)\n'}], 'successful': []} — i.e. a 2xx partial-success envelope carrying one InternalFailureException entry per event, with the handler message wrapped in a JS stack trace, rather than the 403 CustomErrorException refusal of the whole request.

## Steps to Reproduce
1. Create a Cognito user pool with a client allowing ALLOW_ADMIN_USER_PASSWORD_AUTH, a group 'publishers', and two confirmed users with permanent passwords; add only the first user to 'publishers'.
2. CreateApi with eventConfig whose authProviders/connectionAuthModes/defaultPublishAuthModes/defaultSubscribeAuthModes are AMAZON_COGNITO_USER_POOLS bound to that pool.
3. CreateChannelNamespace name='crew' with codeHandlers exporting an onPublish that calls util.error('publisher is not in the publishers group') unless ctx.identity.groups includes 'publishers'.
4. Sign both users in (AdminInitiateAuth) to get ID tokens; confirm the outsider's token has no 'cognito:groups' claim.
5. POST {"channel": "/crew/board", "events": [...2 events...]} to <api.dns.HTTP>/event with the GROUP MEMBER's token: it must answer 200 with both indexes in `successful`.
6. POST the identical body with the OUTSIDER's token. Expected: HTTP 403 and body {"errors":[{"errorType":"CustomErrorException","message":"publisher is not in the publishers group"}]}. Observed: HTTP 200 with a `failed`/`successful` envelope and code 'InternalFailureException' per event.
7. Confirm no 'outsider'-tagged event arrives on a WebSocket subscription to /crew/board.
8. Add the outsider to the 'publishers' group, sign in again, and replay the identical publish: it must now answer 200 with both indexes in `successful` and both events must reach the subscriber.
9. Re-replay the check id listed in trace_ids.
