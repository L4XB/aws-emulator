Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__kinesis.realtime-log-endpoint-stream-type-other-than-kinesis-rejected
Issue-Key: cloudfront__kinesis.realtime-log-endpoint-stream-type-other-than-kinesis-rejected|run#13|AssertionError|assert got == want, (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# cloudfront__kinesis: the real-time-log EndPoint StreamType refusal is emulator-authored prose instead of AWS's 'The parameter EndPoint <value> is not a supported stream type.'

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRealtimeLogConfig

## Description
Cause 1 of 1: CreateRealtimeLogConfig rejects a non-Kinesis EndPoint.StreamType with the right error code but the wrong message.
AWS: Smithy cloudfront#EndPoint.StreamType is a required string whose doc reads "The type of data stream where you are sending real-time log data. The only valid value is Kinesis." A configuration whose EndPoint.StreamType is anything else is refused with error code InvalidArgument and the message "The parameter EndPoint <value> is not a supported stream type.", where "The parameter EndPoint " and " is not a supported stream type." are fixed text and <value> is the StreamType string copied verbatim from the request.
Emulator: the same request is refused InvalidArgument with "An argument is invalid: the only valid EndPoint StreamType is Kinesis but the request submits <value>" — a generic invalid-argument preamble plus emulator-authored prose, with the member named in a different form and the valid value spelled out, which AWS's message does not do.
Why: the error code matches, so a client branching on the code is unaffected, but anything matching, logging or surfacing the message text (CLI output, a CDK/Terraform diagnostic, a test asserting the AWS sentence) sees a message that is not AWS's. It also makes the refusal indistinguishable in form from the emulator's other generic argument refusals, so a caller cannot tell which parameter AWS blamed.
Fix: the StreamType validation in the CreateRealtimeLogConfig handler — emit AWS's sentence with the request's StreamType interpolated, rather than the generic "An argument is invalid: …" template.
Traces: cloudfront__kinesis.realtime-log-endpoint-stream-type-other-than-kinesis-rejected.

## Evidence
CreateRealtimeLogConfig with EndPoint.StreamType = 'Firehose' (and a valid KinesisStreamConfig, Fields ['timestamp','sc-status']):
expected ('InvalidArgument', 'The parameter EndPoint Firehose is not a supported stream type.')
got      ('InvalidArgument', 'An argument is invalid: the only valid EndPoint StreamType is Kinesis but the request submits Firehose')
'Firehose' here is the value taken from the request; the rest of each message is the fixed text of its error class.

## Steps to Reproduce
1. Create a Kinesis stream and an IAM role CloudFront can assume to write to it.
2. Call cloudfront.CreateRealtimeLogConfig(Name=<name>, SamplingRate=100, Fields=['timestamp','sc-status'], EndPoints=[{'StreamType': 'Firehose', 'KinesisStreamConfig': {'RoleARN': <role>, 'StreamARN': <stream>}}]).
3. Read the ClientError's Error.Code and Error.Message: expected InvalidArgument / 'The parameter EndPoint Firehose is not a supported stream type.'; observed InvalidArgument / 'An argument is invalid: the only valid EndPoint StreamType is Kinesis but the request submits Firehose'.
