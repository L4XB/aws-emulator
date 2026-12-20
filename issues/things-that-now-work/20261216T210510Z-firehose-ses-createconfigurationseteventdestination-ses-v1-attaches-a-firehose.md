Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__ses.v1-firehose-event-destination-for-a-missing-stream-rejected firehose__ses.v1-firehose-event-destination-with-a-role-ses-cannot-assume-rejected firehose__ses.v1-firehose-event-destination-untrusted-role-outranks-missing-stream
Issue-Key: firehose__ses.v1-firehose-event-destination-for-a-missing-stream-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: firehose__ses.v1-firehose-event-destination-with-a-role-ses-cannot-assume-rejected|_refusal#32|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: firehose__ses.v1-firehose-event-destination-untrusted-role-outranks-missing-stream|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.ses#SimpleEmailService
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose__ses: CreateConfigurationSetEventDestination (SES v1) attaches a Firehose event destination without checking the stream or the role

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSetEventDestination

## Description
SES v1 accepts a KinesisFirehoseDestination that AWS refuses, in two independent ways. Each must be closed before submitting.

Cause 1 of 2: a destination naming a delivery stream that does not exist is attached.
AWS: SES resolves DeliveryStreamARN after it assumes the role; when no such stream exists the call is refused with error code InvalidFirehoseDestination and message "Kinesis Firehose Stream <delivery-stream-arn> not found." — fixed text around one variable part taken from the request, the DeliveryStreamARN in angle brackets — and the destination is NOT attached (DescribeConfigurationSet does not list it). Creating the stream afterwards makes the identical call succeed.
Emulator: the call answers HTTP 200 (text/xml, no error) and the event destination is stored, so the configuration set names a stream that does not exist.
Why: a client's mail-event pipeline appears wired up while no stream can ever receive events; the pre-flight check AWS performs is the only signal the client has.
Fix: the SES CreateConfigurationSetEventDestination handler's KinesisFirehoseDestination pre-flight (stream lookup) and its InvalidFirehoseDestination refusal.
Traces: firehose__ses.v1-firehose-event-destination-for-a-missing-stream-rejected.

Cause 2 of 2: a role SES cannot assume is accepted, and the role check does not precede the stream check.
AWS: SES assumes IAMRoleARN before it looks the stream up. A role whose trust policy does not allow ses.amazonaws.com is refused InvalidFirehoseDestination with message "Could not assume IAM role <role-arn>." — fixed text around the request's IAMRoleARN — and that refusal outranks the missing-stream one: with BOTH a bad role and a missing stream, AWS still answers "Could not assume IAM role <role-arn>.", while a trusting role plus a missing stream answers "Kinesis Firehose Stream <stream-arn> not found.". The refused destination is not attached.
Emulator: both calls answer HTTP 200 and attach the destination — neither the trust check nor its precedence over the stream check exists.
Why: a client cannot discover that its event-destination role is untrusted, and code that distinguishes the two failure modes by message gets neither.
Fix: the same handler's role-assumption pre-flight, ordered ahead of the stream lookup.
Traces: firehose__ses.v1-firehose-event-destination-with-a-role-ses-cannot-assume-rejected, firehose__ses.v1-firehose-event-destination-untrusted-role-outranks-missing-stream.

## Evidence
All three replays end with the same shape of failure — AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'RequestId': '...', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '335', ...}}} :
- v1-firehose-event-destination-for-a-missing-stream-rejected expected ('InvalidFirehoseDestination', 'Kinesis Firehose Stream <stream-arn> not found.').
- v1-firehose-event-destination-with-a-role-ses-cannot-assume-rejected expected ('InvalidFirehoseDestination', 'Could not assume IAM role <role-arn>.').
- v1-firehose-event-destination-untrusted-role-outranks-missing-stream expected the trusting role + missing stream to answer ('InvalidFirehoseDestination', 'Kinesis Firehose Stream <stream-arn> not found.') and the untrusting role + missing stream to answer ('InvalidFirehoseDestination', 'Could not assume IAM role <role-arn>.').
In every case the destination is also left attached to the configuration set, which AWS never does for a refused destination.

## Steps to Reproduce
1. Create an SES configuration set and an IAM role that trusts ses.amazonaws.com and may write to Firehose.
2. CreateConfigurationSetEventDestination(ConfigurationSetName=<set>, EventDestination={Name, Enabled, MatchingEventTypes, KinesisFirehoseDestination:{IAMRoleARN:<trusting role>, DeliveryStreamARN:<arn of a stream that does not exist>}}) -> emulator 200; AWS InvalidFirehoseDestination 'Kinesis Firehose Stream <arn> not found.'.
3. Repeat with a role whose trust policy names only firehose.amazonaws.com -> emulator 200; AWS InvalidFirehoseDestination 'Could not assume IAM role <arn>.'.
4. Repeat with BOTH an untrusting role and a missing stream -> AWS still answers the role message; the emulator answers 200.
5. After each refusal, DescribeConfigurationSet must not list the destination.
