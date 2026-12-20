Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected
Issue-Key: apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected|_refused#1|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# apigateway__firehose__s3: UpdateStage accepts an access-log destinationArn whose Firehose stream name lacks the amazon-apigateway- prefix

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
Cause 1 of 1: the access-log destination's stream-name rule is not enforced.
AWS: an API Gateway stage may only stream access logs to a Firehose delivery stream whose name begins with 'amazon-apigateway-'. An UpdateStage patch setting /accessLogSettings/destinationArn to a stream without that prefix is refused with error code BadRequestException and a message whose fixed text is "Kinesis Firehose delivery stream name must begin with the characters 'amazon-apigateway-': " followed by the refused stream's resource name in single quotes, as 'deliverystream/<stream-name>' — the stream name is the variable part, taken from the request's ARN. The refused patch changes nothing: GetStage then carries no accessLogSettings at all. The identical patch naming an amazon-apigateway-* stream is accepted and reads back with that destinationArn and format.
Emulator: the patch is accepted with HTTP 200 and the stage is returned with accessLogSettings = {'format': ..., 'destinationArn': 'arn:aws:firehose:<region>:<account>:deliverystream/<name-without-the-prefix>'}, so a stage AWS refuses to configure is configured.
Why: a client is told its access logging is wired to a stream AWS would never accept; the misconfiguration is discovered only when no access logs ever appear, and the negative test for the prefix rule passes against the emulator only.
Fix: the API Gateway UpdateStage handler's accessLogSettings validation (the Firehose destination-ARN name rule), applied before the stage is written.
Traces: apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected.

## Evidence
apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected:
AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'stageName': 'logged', 'accessLogSettings': {'format': '$context.requestId $context.status', 'destinationArn': 'arn:aws:firehose:us-west-2:000000000000:deliverystream/sim2real-xsvc-bare-...'}, ...}
Expected: code 'BadRequestException' with a message starting "Kinesis Firehose delivery stream name must begin with the characters 'amazon-apigateway-': " and ending "'deliverystream/<stream-name>'", and GetStage carrying no accessLogSettings afterwards.

## Steps to Reproduce
1. Create two Firehose delivery streams: one named 'amazon-apigateway-<suffix>' and one without that prefix.
2. Create a REST API with a stage, then UpdateStage(restApiId, stageName, patchOperations=[replace /accessLogSettings/destinationArn = <ARN of the unprefixed stream>, replace /accessLogSettings/format = '$context.requestId $context.status']).
3. The emulator answers 200 and GetStage shows accessLogSettings pointing at the unprefixed stream; AWS answers BadRequestException naming the required prefix and leaves the stage without accessLogSettings.
4. Repeat with the amazon-apigateway-* stream: that patch is accepted by both.
