Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__sqs.fifo-send-without-group-id-through-stage-rejected apigateway__sqs.rest-stage-default-integration-response-returns-sqs-refusal-as-200 apigateway__sqs.rest-stage-fifo-send-deduplicates-on-header-mapped-deduplication-id apigateway__sqs.rest-stage-fifo-send-without-group-id-rejected-through-status-pattern
Issue-Key: apigateway__sqs.fifo-send-without-group-id-through-stage-rejected|run#31|JSONDecodeError|error = json.loads(text)["Error"]
Issue-Key: apigateway__sqs.rest-stage-default-integration-response-returns-sqs-refusal-as-200|run#23|JSONDecodeError|sent = json.loads(text) if status == 200 else {}
Issue-Key: apigateway__sqs.rest-stage-fifo-send-deduplicates-on-header-mapped-deduplication-id|run#25|JSONDecodeError|first_id = json.loads(text)["SendMessageResponse"]["SendMessageResult"]["MessageId"]
Issue-Key: apigateway__sqs.rest-stage-fifo-send-without-group-id-rejected-through-status-pattern|run#27|JSONDecodeError|err = json.loads(text).get("Error", {})
Issue-Commit: c930132b07862879c695d17df5576b4fdcac02a6

# apigateway__sqs: a REST `AWS` SendMessage integration passes SQS's status code through but serves no JSON body — both the SendMessageResponse payload and SQS's MissingParameter refusal body are lost

> _Note: this issue was identified against the code base at commit `c930132b07862879c695d17df5576b4fdcac02a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
Cause 1 of 1: the body of an SQS response relayed through a REST `AWS` service integration is not JSON (it is empty, or at least not a JSON document), on both the success and the refusal path, while the status code is relayed correctly.
AWS: SQS is awsJson1_0 with the awsQueryCompatible protocol modifier (Smithy: service AmazonSQS 2012-11-05, protocols [awsJson1_0], protocol_modifiers [awsQueryCompatible]; SendMessage input requires MessageBody and QueueUrl, with MessageGroupId/MessageDeduplicationId optional members). API Gateway's `AWS` integration calls SQS with the form-encoded query form (Action=SendMessage&MessageBody=...&MessageGroupId=...), and SQS answers that query-compatible call with a JSON document:
  * accepted send -> HTTP 200 whose body is the query-compatible envelope {"SendMessageResponse":{"SendMessageResult":{"MessageId":"<minted id>","MD5OfMessageBody":"<digest>",...},"ResponseMetadata":{...}}}. The only variable parts are the minted MessageId/digests/request id; the envelope and member names are fixed.
  * a FIFO send with no MessageGroupId -> HTTP 400 whose body carries, as recorded against real AWS, {"Error":{"Code":"MissingParameter","Message":"The request must contain the parameter MessageGroupId."}} — MissingParameter is the query-layer validation error (it is not one of SendMessage's modelled errors), its Code is fixed and its Message is fixed text naming the missing member, here MessageGroupId.
The stage then maps that status through its integration responses: with a 4\d{2} selectionPattern the caller sees 400 and SQS's error body; with only a default (selectionPattern "") integration response the caller sees 200 carrying the very same SQS error body.
Emulator: the statuses are right — the grouped control send answers 200, the group-less FIFO send answers 400 where a 4\d{2} pattern is configured and 200 where only the default response is — but the body the caller receives is not a JSON document at all: json.loads() of the response text fails with 'JSONDecodeError: Expecting value: line 1 column 1 (char 0)' in all four checks, on the 200 success body (where the check needs SendMessageResponse.SendMessageResult.MessageId) and on the 400/200 refusal body (where the check needs Error.Code / Error.Message). So neither the minted MessageId nor the MissingParameter code and message ever reach the caller.
Why: a client that enqueues through a REST `AWS` SQS integration cannot read back the MessageId of the message it just sent (so it cannot correlate it with what it later receives), and it cannot tell WHY a send was refused — the 400 carries no error code and no message, and on the default-integration-response configuration the refusal is indistinguishable from success because the 200 body is empty too. Every error-propagation and deduplication contract built on that body breaks.
Fix: the REST `AWS` service-integration response path (the component that copies the integration's response body into the method response) together with SQS's awsQueryCompatible response serializer — a form-encoded Action=SendMessage call must be answered with the query-compatible JSON envelope on success and with the {"Error":{"Code":...,"Message":...}} JSON document on a validation refusal, and the stage must relay those bytes unchanged. Related but not covering this: the open issue 20261107T173512Z-apigateway-dynamodb-lambda-logs-6-net-new-causes.md records REST AWS-service integrations answering 500 API_CONFIGURATION_ERROR for DynamoDB; here the action is performed and the status relayed, only the body is lost.
Traces: all four apigateway__sqs checks below; the JSONDecodeError is the same in each, raised on the stage's response text (check lines 17421/17580/17775/17964 of the respective sources: json.loads(text)["Error"] and json.loads(text)["SendMessageResponse"]).

## Evidence
All four failing checks error with the identical tail: 'File "decoder.py", line 338, in decode ... json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)' — i.e. the stage's response body is not a JSON document.
- apigateway__sqs.fifo-send-without-group-id-through-stage-rejected: `assert status == 400` passed, then `json.loads(text)["Error"]` raised; expected ("MissingParameter", "The request must contain the parameter MessageGroupId.").
- apigateway__sqs.rest-stage-fifo-send-without-group-id-rejected-through-status-pattern: `assert status == 400` passed, then `json.loads(text).get("Error", {})` raised; same expected code/message.
- apigateway__sqs.rest-stage-default-integration-response-returns-sqs-refusal-as-200: the grouped send answered 200 and `sent = json.loads(text)` raised, so the 200 body is not the {"SendMessageResponse":...} envelope.
- apigateway__sqs.rest-stage-fifo-send-deduplicates-on-header-mapped-deduplication-id: `assert status == 200` passed, then `json.loads(text)["SendMessageResponse"]["SendMessageResult"]["MessageId"]` raised.

## Steps to Reproduce
1. CreateQueue a FIFO queue (FifoQueue=true) and an IAM role trusted by apigateway.amazonaws.com with sqs:SendMessage on it.
2. CreateRestApi (REGIONAL), add POST /orders with authorizationType=AWS_IAM and PutIntegration type=AWS, integrationHttpMethod=POST, uri=arn:aws:apigateway:<region>:sqs:path/<account>/<queue>.fifo, credentials=<role arn>, passthroughBehavior=NEVER, integration.request.header.Content-Type='application/x-www-form-urlencoded' and a requestTemplate rendering Action=SendMessage&MessageBody=$util.urlEncode($input.body) plus &MessageGroupId=... only when the caller supplies one.
3. PutMethodResponse 200 (and 400), PutIntegrationResponse 200 with selectionPattern "" and (optionally) 400 with selectionPattern 4\\d{2}; CreateDeployment to a stage.
4. SigV4-sign a POST with a group id: the answer is 200 but the body is not the {"SendMessageResponse":{"SendMessageResult":{"MessageId":...}}} JSON envelope.
5. SigV4-sign a POST with no group id: the answer is 400 (or 200 with only the default integration response) but the body is not {"Error":{"Code":"MissingParameter","Message":"The request must contain the parameter MessageGroupId."}} — json.loads of the text fails at character 0.
