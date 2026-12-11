Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued
Issue-Key: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued|run#32|AssertionError|assert err == want, f"the stage's 400 carried {err!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 90ee453a5a6f9092a083fef9794b943e0992df05

# apigateway__sqs: a REST stage's AWS integration to SQS answers 400 with a body that is not SQS's ErrorResponse document, so the refusal carries no Type, Code or Message

> _Note: this issue was identified against the code base at commit `90ee453a5a6f9092a083fef9794b943e0992df05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
One net-new root cause, grounded in the single failing check under the `### apigateway__sqs` heading of this replay that is marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: when a REST API method with an `AWS` integration to Amazon SQS proxies a SendMessage that SQS refuses, the stage answers the mapped 400 but the response BODY is not SQS's Query-protocol `<ErrorResponse>` document, so a client reading the refusal gets no fault type, no error code and no message.

AWS: the integration posts a form-encoded `Action=SendMessage&MessageBody=…` to `arn:aws:apigateway:<region>:sqs:path/<account>/<queue>.fifo`, i.e. SQS's AWS Query protocol. Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) models SendMessageRequest.MessageGroupId as an optional member and documents, on that member, "If you do not provide a MessageGroupId when sending a message to a FIFO queue, the action fails." The refusal is not one of SendMessage's modelled error shapes; it is the Query protocol's common sender fault, and the recorded response is HTTP 400 whose body is `<ErrorResponse><Error><Type>Sender</Type><Code>MissingParameter</Code><Message>The request must contain the parameter MessageGroupId.</Message></Error>…</ErrorResponse>` — the Type, the Code and the whole sentence are fixed text for this error class, with the member name `MessageGroupId` the one the request omitted. With an integration response declared for `statusCode='400'` with `selectionPattern='400'` and NO responseTemplates, API Gateway passes that body through unchanged, so the stage's own 400 response body IS that document. A control send of the same request carrying the group header is accepted and the stage's 200 body is SQS's `<SendMessageResponse>` with a UUID MessageId and the MD5 of the body.

Emulator: the stage does answer HTTP 400 — the status and the integration-response selection both work — but the body is not an SQS ErrorResponse document: parsing it either fails or yields a root element whose local name is not `ErrorResponse`, so the (Type, Code, Message) triple the client extracts is absent entirely (the check reads `None` where it expects `('Sender', 'MissingParameter', 'The request must contain the parameter MessageGroupId.')`). Hypothesis, which the replay cannot settle on its own: either the Query-protocol refusal is serialized in some other envelope (the emulator answers SQS's SDK traffic as `application/x-amz-json-1.0`) or the stage substitutes a gateway-authored body instead of passing the integration's through. Open issue 20261121T000000Z-sqs-3-causes-left-open-anonymous-sendmessage-trace-header-and-invalid-action.md covers the wording of ONE Query-protocol refusal (`InvalidAction`) and records that SQS's missing-parameter row answers XML correctly for a direct Query call — so it does not cover this failure, where the document never reaches the stage's client at all.

Why: an SQS-backed REST endpoint is a standard front door for untrusted producers, and the contract that makes it usable is that SQS's own refusal reaches the caller verbatim: the caller branches on `Code` (retry vs. repair the request) and shows `Message` to its user. A 400 with no parseable error document leaves a client unable to tell a missing MessageGroupId from a nonexistent queue, a throttle or an authorization failure — every refusal looks the same — and nothing proves the refusal came from SQS rather than from the gateway.

Fix: the AWS-integration response path of the apigateway service (the component that selects the integration response by `selectionPattern` and maps the integration's body to the method response) together with SQS's Query-protocol error serializer that produced the body it forwards — a refusal of a form-encoded `Action=…` request must be an `<ErrorResponse>` document, and with no responseTemplates declared the stage must forward the integration's body byte for byte.

Traces: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1878/2071 passed (90.7%), 158 mismatched, 35 errored, 0 skipped, bootstrap_signal false. Per-service line: `apigateway__sqs 13/14 (93%) 1 failed`.

[mismatch] apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued
  File "check_apigateway__sqs_stage_fifo_send_without_group_id_rejected_as_400_nothing_enqueued.py", line 189, in run
  assert err == want, f"the stage's 400 carried {err!r}, expected {want!r}"
  AssertionError: the stage's 400 carried None, expected ('Sender', 'MissingParameter', 'The request must contain the parameter MessageGroupId.')

`err` is produced by the check's `_sqs_error(body)`, which XML-parses the stage's response body and returns the (Type, Code, Message) of an `ErrorResponse` document, or `None` when the body does not parse as XML or its root element is not `ErrorResponse`. `None` therefore means the 400 body is not SQS's error document.

Everything ahead of that assertion was accepted: CreateQueue of a `.fifo` queue with Attributes {FifoQueue:'true', ContentBasedDeduplication:'true'}, GetQueueAttributes for QueueArn, IAM CreateRole trusting apigateway.amazonaws.com plus PutRolePolicy granting sqs:SendMessage on that ARN, CreateRestApi/CreateResource/PutMethod(authorizationType AWS_IAM), PutIntegration(type 'AWS', integrationHttpMethod POST, uri arn:aws:apigateway:<region>:sqs:path/<account>/<queue>.fifo, passthroughBehavior NEVER, requestTemplates for text/plain emitting `Action=SendMessage&MessageBody=…` and conditionally `&MessageGroupId=…`), PutMethodResponse for 200 and 400, PutIntegrationResponse for 200 and for 400 with selectionPattern '400', and CreateDeployment. The SigV4-signed POST without the group header then DID answer 400 (the check's preceding assertion `status == 400` passed) — only the body diverges.

EXPECTED (AWS): the 400 body is `<ErrorResponse><Error><Type>Sender</Type><Code>MissingParameter</Code><Message>The request must contain the parameter MessageGroupId.</Message></Error><RequestId>…</RequestId></ErrorResponse>`; the Type, Code and the sentence are the fixed text of this error class and `MessageGroupId` is the member the request omitted (the RequestId is a per-run value and is not part of the requirement).
ACTUAL (emulator): a 400 whose body yields no ErrorResponse root, hence no Type/Code/Message at all.

The downstream legs were consequently not graded: the control POST carrying the group header answering 200 with a `<SendMessageResponse>` whose MessageId is a UUID and whose MD5OfMessageBody is the MD5 of the posted text, and the queue then holding ONLY that grouped message (with MessageGroupId 'g1') and nothing from the refused send.

## Steps to Reproduce
1. CreateQueue `<name>.fifo` with Attributes {FifoQueue:'true', ContentBasedDeduplication:'true'}; read its QueueArn.
2. IAM CreateRole trusting apigateway.amazonaws.com and PutRolePolicy allowing sqs:SendMessage on that QueueArn.
3. CreateRestApi (REGIONAL), CreateResource pathPart 'orders', PutMethod POST with authorizationType AWS_IAM and request header `x-order-group` not required.
4. PutIntegration type 'AWS', integrationHttpMethod POST, credentials=<role arn>, uri `arn:aws:apigateway:<region>:sqs:path/<account>/<name>.fifo`, passthroughBehavior NEVER, requestParameters setting integration.request.header.Content-Type to 'application/x-www-form-urlencoded', requestTemplates for `text/plain` emitting `Action=SendMessage&MessageBody=$util.urlEncode($input.body)` plus `&MessageGroupId=…` only when the `x-order-group` header is non-empty.
5. PutMethodResponse for statusCode 200 and 400; PutIntegrationResponse for 200, and for 400 with selectionPattern '400' and NO responseTemplates; CreateDeployment to a stage.
6. POST a text/plain body to `<stage url>/orders`, SigV4-signed for execute-api, WITHOUT the `x-order-group` header.
   Expected: HTTP 400 whose body is SQS's `<ErrorResponse>` with Type 'Sender', Code 'MissingParameter' and Message 'The request must contain the parameter MessageGroupId.'
   Emulator: HTTP 400 whose body is not an ErrorResponse document — XML-parsing it yields no such root, so no Type/Code/Message can be read.
7. POST the same request WITH `x-order-group: g1`: expect HTTP 200 whose body is `<SendMessageResponse>` with a UUID MessageId and MD5OfMessageBody equal to the MD5 of the posted text.
8. Drain the queue with MessageSystemAttributeNames=['MessageGroupId']: it must hold exactly the one grouped message with that MessageId and MessageGroupId 'g1' — the refused send must have enqueued nothing.
