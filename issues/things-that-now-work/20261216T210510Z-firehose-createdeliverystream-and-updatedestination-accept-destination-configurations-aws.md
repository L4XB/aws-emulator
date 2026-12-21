Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.cloudwatch-logging-enabled-without-log-group-name-rejected firehose.s3-cloudwatch-logging-enabled-without-log-stream-name-rejected firehose.update-destination-enabling-cloudwatch-logging-without-log-stream-name-rejected firehose.format-conversion-enabled-without-input-format-rejected firehose.format-conversion-enabled-without-output-format-rejected firehose.update-destination-lambda-processor-retries-above-300-rejected firehose.create-stream-database-source-engine-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.cloudwatch-logging-enabled-without-log-group-name-rejected|_refusal#25|AssertionError|raise AssertionError(f"the request was expected to be refused, but it succeeded: {result!r}")
Issue-Key: firehose.s3-cloudwatch-logging-enabled-without-log-stream-name-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: firehose.update-destination-enabling-cloudwatch-logging-without-log-stream-name-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: firehose.format-conversion-enabled-without-input-format-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the request to be refused, but it was accepted: {answer!r}")
Issue-Key: firehose.format-conversion-enabled-without-output-format-rejected|_refusal#30|AssertionError|raise AssertionError(f"the request was expected to be refused, but it succeeded: {result!r}")
Issue-Key: firehose.update-destination-lambda-processor-retries-above-300-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: firehose.create-stream-database-source-engine-type-outside-enum-rejected|run#9|AssertionError|assert neighbours == {"MySQL": past_type, "PostgreSQL": past_type}, (
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose: CreateDeliveryStream and UpdateDestination accept destination configurations AWS refuses (6 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Six net-new root causes, all in Firehose control-plane request validation: a request AWS refuses with InvalidArgumentException (HTTP 400) is accepted with HTTP 200 and a stream/version is created or updated. Each cause is independent and must be closed before submitting.

Cause 1 of 6: CloudWatchLoggingOptions.Enabled=true with no LogGroupName is accepted.
AWS: Smithy com.amazonaws.firehose#CloudWatchLoggingOptions.LogGroupName — "This value is required if CloudWatch logging is enabled"; the refusal is InvalidArgumentException (errorKind client, httpError 400) with message "CloudWatch Log Group Name is required if CloudWatch Logging is enabled" (fixed text; no variable part).
Emulator: CreateDeliveryStream with ExtendedS3DestinationConfiguration.CloudWatchLoggingOptions = {Enabled: true, LogStreamName: <name>} answers HTTP 200 with a DeliveryStreamARN, and the stream then appears in ListDeliveryStreams.
Why: a client that relies on the refusal to catch a half-configured logging block gets a stream that AWS would never have created, and its own negative test passes against the emulator and fails against AWS.
Fix: the CreateDeliveryStream handler's destination validation (the CloudWatchLoggingOptions requiredness rule), applied before any state is written.
Traces: firehose.cloudwatch-logging-enabled-without-log-group-name-rejected.

Cause 2 of 6: CloudWatchLoggingOptions.Enabled=true with no LogStreamName is accepted, on both the create and the update path.
AWS: Smithy CloudWatchLoggingOptions.LogStreamName — "This value is required if CloudWatch logging is enabled"; refusal is InvalidArgumentException 400 with message "CloudWatch Log Stream Name is required if CloudWatch Logging is enabled" (fixed text; no variable part). The refused create leaves no stream (DescribeDeliveryStream/ListDeliveryStreams must not show it) and the refused update leaves VersionId unchanged.
Emulator: CreateDeliveryStream with S3DestinationConfiguration.CloudWatchLoggingOptions = {Enabled: true, LogGroupName: <group>} answers 200 with a DeliveryStreamARN; UpdateDestination with ExtendedS3DestinationUpdate.CloudWatchLoggingOptions = {Enabled: true, LogGroupName: <group>} answers 200 with an empty body.
Why: logging is silently enabled with no stream to write to, and the version bump the client sees on update does not correspond to anything AWS would have accepted.
Fix: the same CloudWatchLoggingOptions requiredness rule, shared by the CreateDeliveryStream and UpdateDestination handlers' validation.
Traces: firehose.s3-cloudwatch-logging-enabled-without-log-stream-name-rejected, firehose.update-destination-enabling-cloudwatch-logging-without-log-stream-name-rejected.

Cause 3 of 6: DataFormatConversionConfiguration.Enabled=true with no InputFormatConfiguration is accepted.
AWS: Smithy DataFormatConversionConfiguration.InputFormatConfiguration — "This parameter is required if Enabled is set to true"; the refusal is InvalidArgumentException 400 with message "InputFormatConfiguration must not be null" (fixed text naming the absent member).
Emulator: CreateDeliveryStream with ExtendedS3DestinationConfiguration.DataFormatConversionConfiguration = {Enabled: true, SchemaConfiguration: ..., OutputFormatConfiguration: ...} answers 200 with a DeliveryStreamARN.
Why: a stream is created that has no deserializer, so conversion can never run; the client learns of the misconfiguration only from missing data.
Fix: the CreateDeliveryStream handler's DataFormatConversionConfiguration validation.
Traces: firehose.format-conversion-enabled-without-input-format-rejected.

Cause 4 of 6: DataFormatConversionConfiguration.Enabled=true with no OutputFormatConfiguration is accepted.
AWS: Smithy DataFormatConversionConfiguration.OutputFormatConfiguration — "This parameter is required if Enabled is set to true"; refusal is InvalidArgumentException 400 with message "OutputFormatConfiguration must not be null" (fixed text naming the absent member).
Emulator: the same request shape with the serializer left out answers 200 with a DeliveryStreamARN and the stream is listed.
Why: same as cause 3, for the serializer half of the pair.
Fix: the CreateDeliveryStream handler's DataFormatConversionConfiguration validation.
Traces: firehose.format-conversion-enabled-without-output-format-rejected.

Cause 5 of 6: a Lambda processor's NumberOfRetries above the documented maximum of 300 is accepted by UpdateDestination.
AWS: ProcessingConfiguration's Lambda processor parameter NumberOfRetries is bounded 0..300; a value of 301 is refused InvalidArgumentException 400 with message "Number of retries for lambda must be between 0 and 300." (fixed text; the bounds are the rule, not a recorded value). The refused update leaves VersionId and the stored NumberOfRetries at their previous values.
Emulator: UpdateDestination with ExtendedS3DestinationUpdate.ProcessingConfiguration naming NumberOfRetries="301" answers 200 with an empty body.
Why: a client that validates its retry configuration through the API is told 301 is legal and stores a processor AWS rejects.
Fix: the UpdateDestination handler's ProcessingConfiguration parameter validation (the processor-parameter range table).
Traces: firehose.update-destination-lambda-processor-retries-above-300-rejected.

Cause 6 of 6: a database-source stream created with no IcebergDestinationConfiguration is refused with the wrong rule.
AWS: Smithy DatabaseSourceConfiguration documents Type as MySQL or PostgreSQL; for Database as a source the only supported sink is Iceberg, and a create naming a valid engine with another destination is refused InvalidArgumentException 400 with message "IcebergDestinationConfiguration must be specified for Database as Source." (fixed text; no variable part).
Emulator: for both documented engine values (Type MySQL and Type PostgreSQL) the create is refused InvalidArgumentException with "Exactly one destination configuration is supported for a Firehose" — the wrong rule, so the check cannot tell a valid engine from an engine outside the enum.
Why: the client is pointed at its destination count rather than at the missing Iceberg sink, and an engine value outside the enum becomes indistinguishable from a valid one.
Fix: the CreateDeliveryStream handler's DatabaseSourceConfiguration validation — order the Iceberg-sink requirement ahead of the destination-count rule.
Traces: firehose.create-stream-database-source-engine-type-outside-enum-rejected.

## Evidence
Replayed against the emulator (all five refusals expected 400 InvalidArgumentException):
- cloudwatch-logging-enabled-without-log-group-name-rejected: AssertionError: the request was expected to be refused, but it succeeded: {'DeliveryStreamARN': 'arn:aws:firehose:...:deliverystream/<name>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected ('InvalidArgumentException', 'CloudWatch Log Group Name is required if CloudWatch Logging is enabled').
- s3-cloudwatch-logging-enabled-without-log-stream-name-rejected: HTTP 200 with DeliveryStreamARN; expected ('InvalidArgumentException', 'CloudWatch Log Stream Name is required if CloudWatch Logging is enabled').
- update-destination-enabling-cloudwatch-logging-without-log-stream-name-rejected: HTTP 200, empty body ('content-length': '2'); expected the same refusal and VersionId unchanged.
- format-conversion-enabled-without-input-format-rejected: HTTP 200 with DeliveryStreamARN; expected ('InvalidArgumentException', 'InputFormatConfiguration must not be null').
- format-conversion-enabled-without-output-format-rejected: HTTP 200 with DeliveryStreamARN; expected ('InvalidArgumentException', 'OutputFormatConfiguration must not be null').
- update-destination-lambda-processor-retries-above-300-rejected: HTTP 200, empty body; expected ('InvalidArgumentException', 'Number of retries for lambda must be between 0 and 300.').
- create-stream-database-source-engine-type-outside-enum-rejected: documented engines were answered {'MySQL': ('InvalidArgumentException', 'Exactly one destination configuration is supported for a Firehose'), 'PostgreSQL': (same)}, expected each to reach ('InvalidArgumentException', 'IcebergDestinationConfiguration must be specified for Database as Source.').

## Steps to Reproduce
1. Create an S3 bucket and a delivery role Firehose can assume.
2. CreateDeliveryStream(DeliveryStreamType='DirectPut', ExtendedS3DestinationConfiguration={RoleARN, BucketARN, CloudWatchLoggingOptions:{Enabled:true, LogStreamName:'S3Delivery'}}) -> emulator 200, AWS 400 InvalidArgumentException 'CloudWatch Log Group Name is required if CloudWatch Logging is enabled'.
3. CreateDeliveryStream(..., S3DestinationConfiguration={..., CloudWatchLoggingOptions:{Enabled:true, LogGroupName:<group>}}) -> emulator 200, AWS 400 '...Log Stream Name is required...'. Repeat the same block through UpdateDestination(ExtendedS3DestinationUpdate={CloudWatchLoggingOptions:{Enabled:true, LogGroupName:<group>}}).
4. CreateDeliveryStream with DataFormatConversionConfiguration={Enabled:true, SchemaConfiguration, OutputFormatConfiguration} (no InputFormatConfiguration), then the mirror with no OutputFormatConfiguration -> emulator 200 both times.
5. Create a stream whose Lambda processor sets NumberOfRetries='300', then UpdateDestination with NumberOfRetries='301' -> emulator 200.
6. CreateDeliveryStream with DatabaseSourceConfiguration(Type='MySQL'/'PostgreSQL') and a non-Iceberg destination -> emulator answers the destination-count message instead of the Iceberg-sink message.
