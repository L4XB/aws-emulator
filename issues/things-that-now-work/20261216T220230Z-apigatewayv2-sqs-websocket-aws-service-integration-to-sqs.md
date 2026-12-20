Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message apigatewayv2__sqs.websocket-two-way-aws-integration-relays-the-send-result-of-the-queued-message apigatewayv2__sqs.websocket-two-way-frame-without-message-body-relays-the-sqs-refusal-rejected
Issue-Key: apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted|_bodies#29|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Key: apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message|_bodies#32|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Key: apigatewayv2__sqs.websocket-two-way-aws-integration-relays-the-send-result-of-the-queued-message|run#34|AssertionError|assert "SendMessageResponse" in reply, f"no SendMessage result was relayed: {reply!r}"
Issue-Key: apigatewayv2__sqs.websocket-two-way-frame-without-message-body-relays-the-sqs-refusal-rejected|run#33|AssertionError|assert "SendMessageResponse" in control, f"the control frame was refused: {control!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# apigatewayv2__sqs: WebSocket AWS-service integration to SQS never sends the message (one-way routes time out, two-way routes answer 'Internal server error')

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegration (WebSocket AWS service integration -> SQS SendMessage)

## Description
Two root causes on the API Gateway v2 WebSocket data plane, both on an `AWS` (service) integration whose target is SQS SendMessage.

Cause 1 of 2: a one-way WebSocket route with an AWS integration to SQS never enqueues the frame.
AWS: recorded behaviour only (no Smithy modelling for the WebSocket data plane). A $default/route-key route whose integration type is AWS with integrationUri `arn:aws:apigateway:<region>:sqs:path/<account>/<queue>` and a requestTemplate renders the frame into a SendMessage call; the frame body appears on the queue, and when the route's role lacks sqs:SendMessage the send is refused until the grant is added, after which the withheld route delivers.
Emulator: neither check ever observed a message on the queue; both ran to the 60s check budget and were killed (`Check timed out after 60.0s`), i.e. the integration never performed SendMessage at all.
Why: a client wiring a WebSocket API to a queue sees connections accepted and frames acknowledged while nothing is ever enqueued, and the permission-dependent behaviour (refused before the grant, delivered after) cannot be observed at all.
Fix: the apigatewayv2 WebSocket route-invocation path — the AWS service integration executor and its request-template rendering into the target service call.
Traces: apigatewayv2__sqs.websocket-aws-integration-send-without-queue-grant-rejected-until-granted, apigatewayv2__sqs.websocket-aws-integration-template-renders-the-frame-into-an-sqs-message.

Cause 2 of 2: a two-way WebSocket route with the same integration answers every frame with a generic 500 envelope instead of relaying the integration result.
AWS: recorded behaviour only. With a route response configured, the integration's response is relayed back over the socket, so the client receives the SQS `SendMessageResponse` document (MessageId/MD5OfMessageBody); when SQS refuses the call (for example a frame with no message body), the SQS refusal itself is relayed, not a gateway error.
Emulator: the reply frame is `{'connectionId': '<id>', 'message': 'Internal server error', 'requestId': '<id>'}` — no SendMessageResponse, and on the refusal leg the control frame that AWS accepts is likewise answered with 'Internal server error'.
Why: a two-way client cannot distinguish its own bad request from a gateway fault, and never receives the MessageId it needs to correlate the queued message.
Fix: the apigatewayv2 WebSocket two-way route-response path — relay the integration response (or the target service's error document) instead of substituting the generic 'Internal server error' envelope.
Traces: apigatewayv2__sqs.websocket-two-way-aws-integration-relays-the-send-result-of-the-queued-message, apigatewayv2__sqs.websocket-two-way-frame-without-message-body-relays-the-sqs-refusal-rejected.

## Evidence
Cause 1 — expected: the frame body on the target queue (and a refusal before the sqs:SendMessage grant, delivery after). Actual: no message ever observed; 'Check timed out after 60.0s' for both checks.
Cause 2 — expected: `"SendMessageResponse" in reply`. Actual: AssertionError: no SendMessage result was relayed: {'connectionId': 'EzCyjTUad5sClZ0=', 'message': 'Internal server error', 'requestId': '...'}; and AssertionError: the control frame was refused: {'connectionId': '...', 'message': 'Internal server error', 'requestId': '...'}.

## Steps to Reproduce
1. Create a WebSocket API, a route with integration type AWS and integrationUri arn:aws:apigateway:<region>:sqs:path/<account>/<queue>, a requestTemplate that maps the frame to Action=SendMessage&MessageBody=..., and deploy a stage.
2. Connect to the stage's wss:// URL and send a frame on that route key; poll the queue — nothing arrives (Cause 1).
3. Add a route response/integration response so the route is two-way, send the same frame, and read the reply frame: it is {'message': 'Internal server error'} instead of the SendMessageResponse document (Cause 2).
4. Send a frame whose template produces a SendMessage with no MessageBody: the reply is again 'Internal server error' instead of the SQS refusal.
