Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__pipes__sns.kinesis-source-sns-target-batch-size-above-ten-rejected
Issue-Key: kinesis__pipes__sns.kinesis-source-sns-target-batch-size-above-ten-rejected|_refused#26|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.pipes#Pipes com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# kinesis__pipes__sns: CreatePipe accepts a BatchSize above the SNS target's maximum of 10 instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Cause 1 of 1 — the per-target batch-size ceiling is not enforced.
AWS: an SNS topic target takes at most 10 records per batch. CreatePipe with a Kinesis source whose KinesisStreamParameters.BatchSize is 11 and an SNS target is refused with ValidationException whose message is the JSON document {"ValidationErrorFields":[{"Name":"BatchSize","Message":"The configured batch size 11 is greater than the max supported batch size 10 for target sns."}]} — the field name, the sentence template and the target token are fixed text; the configured size, the maximum and the target type come from the request — and no pipe is created. BatchSize 10 is accepted.
Emulator: the 11-record pipe is created — HTTP 200 with an Arn, Name, DesiredState RUNNING and CurrentState CREATING — so a pipe that cannot exist in AWS exists and starts.
Why: a client validating its batching configuration gets no refusal, deploys the same template to AWS and fails there; worse, the emulator runs a pipe whose batch size the real target cannot accept, so throughput behaviour observed in test is unreachable in production.
Fix: the source/target batch-size cross-check in the EventBridge Pipes CreatePipe handler's validation.
Traces: kinesis__pipes__sns.kinesis-source-sns-target-batch-size-above-ten-rejected.

## Evidence
"expected the request to be refused, but it succeeded: {'HTTPStatusCode': 200, ... 'Arn': 'arn:aws:pipes:us-west-2:000000000000:pipe/<name>', 'DesiredState': 'RUNNING', 'CurrentState': 'CREATING'}" — expected ('ValidationException', '{"ValidationErrorFields":[{"Name":"BatchSize","Message":"The configured batch size 11 is greater than the max supported batch size 10 for target sns."}]}') and no pipe.

## Steps to Reproduce
1. Create a Kinesis stream, an SNS topic and a pipe role.
2. CreatePipe(Source=<stream>, SourceParameters={'KinesisStreamParameters': {'StartingPosition': 'TRIM_HORIZON', 'BatchSize': 11}}, Target=<topic arn>).
3. AWS refuses ValidationException and creates nothing; the emulator creates the pipe.
