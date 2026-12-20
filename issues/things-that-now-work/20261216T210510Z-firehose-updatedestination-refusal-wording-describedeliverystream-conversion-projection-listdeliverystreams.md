Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.update-destination-s3-and-extended-s3-updates-together-rejected firehose.update-destination-splunk-backup-mode-all-events-to-failed-only-rejected firehose.format-conversion-enabled-omitted-writes-parquet-objects firehose.list-delivery-streams-resource-tag-condition-denied firehose.delimited-de-aggregation-splits-one-record-across-jq-partitions firehose.dynamic-partitioning-unparseable-record-lands-under-error-prefix
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.update-destination-s3-and-extended-s3-updates-together-rejected|run#10|AssertionError|assert (code, message) == (
Issue-Key: firehose.update-destination-splunk-backup-mode-all-events-to-failed-only-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: firehose.format-conversion-enabled-omitted-writes-parquet-objects|run#19|KeyError|assert on_conv["Enabled"] is True, (
Issue-Key: firehose.list-delivery-streams-resource-tag-condition-denied|_denied#21|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: firehose.delimited-de-aggregation-splits-one-record-across-jq-partitions|run#22|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: firehose.dynamic-partitioning-unparseable-record-lands-under-error-prefix|run#31|AssertionError|assert sorted(routed.split(b"\n")) == sorted(good), (
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose: UpdateDestination refusal wording, DescribeDeliveryStream conversion projection, ListDeliveryStreams authorization and delivered-object record framing diverge (5 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDestination

## Description
Five further net-new root causes in the Firehose emulator, independent of the request-validation gaps filed alongside this issue. Each must be closed before submitting.

Cause 1 of 5: the both-S3-update-forms refusal is worded with wire-cased member names.
AWS: UpdateDestination naming both S3DestinationUpdate and ExtendedS3DestinationUpdate is refused InvalidArgumentException (400) with message "Exactly one of s3DestinationUpdate or extendedS3DestinationUpdate must be specified." — fixed text, and AWS spells the two member names in their lower-camel wire form (s3DestinationUpdate, extendedS3DestinationUpdate).
Emulator: same code and status, but the message is "Exactly one of S3DestinationUpdate or ExtendedS3DestinationUpdate must be specified." (both names upper-cased).
Why: a client or test that matches AWS's message text does not match, and the message is a requirement of the error class, not cosmetic.
Fix: the UpdateDestination handler's exclusivity refusal message template.
Traces: firehose.update-destination-s3-and-extended-s3-updates-together-rejected.

Cause 2 of 5: narrowing a Splunk destination's S3BackupMode is refused with the emulator's own sentence.
AWS: moving SplunkDestinationUpdate.S3BackupMode from AllEvents back to FailedEventsOnly is refused InvalidArgumentException (400) with message "Disabling S3 backup is not currently supported." (fixed text; no variable part), leaving S3BackupMode AllEvents and VersionId unchanged.
Emulator: refuses with InvalidArgumentException but the message "Changing S3BackupMode from AllEvents to FailedEventsOnly is not currently supported." — emulator-authored wording that interpolates the two modes AWS does not name.
Why: the client cannot match AWS's refusal text, and the message states a narrower rule than AWS's.
Fix: the UpdateDestination handler's Splunk S3BackupMode transition refusal message.
Traces: firehose.update-destination-splunk-backup-mode-all-events-to-failed-only-rejected.

Cause 3 of 5: DescribeDeliveryStream omits DataFormatConversionConfiguration.Enabled when the create request omitted it.
AWS: Smithy com.amazonaws.firehose#DataFormatConversionConfiguration.Enabled — "Defaults to true. Set it to false if you want to disable format conversion while preserving the configuration details." A stream created with SchemaConfiguration/InputFormatConfiguration/OutputFormatConfiguration but no Enabled therefore describes ExtendedS3DestinationDescription.DataFormatConversionConfiguration.Enabled = true, and conversion runs.
Emulator: the described DataFormatConversionConfiguration has no "Enabled" key at all (the replay raises KeyError: 'Enabled' reading it), so the default is neither applied nor projected.
Why: a client reading back its stream cannot tell whether conversion is on, and code that keys on Enabled crashes.
Fix: the CreateDeliveryStream state write / DescribeDeliveryStream serializer for DataFormatConversionConfiguration — materialize the documented default of true.
Traces: firehose.format-conversion-enabled-omitted-writes-parquet-objects.

Cause 4 of 5: ListDeliveryStreams is served to a principal no identity-based policy allows.
AWS: with an IAM user whose only firehose allow is resource-tag conditioned (so it matches DescribeDeliveryStream on the tagged stream but cannot match the non-resource-scoped ListDeliveryStreams), ListDeliveryStreams is refused AccessDeniedException with message "User: <caller-arn> is not authorized to perform: firehose:ListDeliveryStreams because no identity-based policy allows the firehose:ListDeliveryStreams action" — fixed text around two variable parts taken from the request: the caller's ARN and the action name.
Emulator: answers HTTP 200 with {'DeliveryStreamNames': [...], 'HasMoreDeliveryStreams': False}, so the unauthorized caller reads every stream name in the Region.
Why: authorization checks written against AWS silently pass here; a least-privilege policy appears to grant list access it does not.
Fix: the ListDeliveryStreams handler's authorization gate (the non-resource-scoped action must consult the caller's identity-based policy).
Traces: firehose.list-delivery-streams-resource-tag-condition-denied.

Cause 5 of 5: delivered S3 objects carry a trailing record delimiter, so each object reads back with one extra empty record.
AWS (recorded behavior only — the model says nothing about object framing): with an AppendDelimiterToRecord processor and dynamic partitioning, each partition's object holds exactly its records separated by the newline delimiter, with no trailing delimiter: splitting the object body on the delimiter yields exactly the records sent and no empty element. The de-aggregated sub-records likewise appear once each, with the aggregate delimiter stripped.
Emulator: the delivered body ends with a newline, so splitting yields an extra empty record (b''): the de-aggregation partitions read {'routed/team=green/': [b'', <record>], 'routed/team=red/': [b'', <record>, <record>]} where only the records are expected, and the dynamic-partitioning object reads b'<record-0>\n<record-1>\n' where '<record-0>\n<record-1>' is expected.
Why: every consumer that splits a Firehose object on the delimiter sees a phantom empty record, and record counts taken from delivered objects are off by one per object.
Fix: the delivery/flush path that concatenates buffered records into an S3 object (the AppendDelimiterToRecord framing), shared by the dynamic-partitioning and RecordDeAggregation paths.
Traces: firehose.delimited-de-aggregation-splits-one-record-across-jq-partitions, firehose.dynamic-partitioning-unparseable-record-lands-under-error-prefix.

## Evidence
- update-destination-s3-and-extended-s3-updates-together-rejected: AssertionError: both S3 update forms in one request answered ('InvalidArgumentException', 'Exactly one of S3DestinationUpdate or ExtendedS3DestinationUpdate must be specified.'); expected ('InvalidArgumentException', 'Exactly one of s3DestinationUpdate or extendedS3DestinationUpdate must be specified.').
- update-destination-splunk-backup-mode-all-events-to-failed-only-rejected: AssertionError: narrowing the backup mode answered ('InvalidArgumentException', 'Changing S3BackupMode from AllEvents to FailedEventsOnly is not currently supported.'); expected ('InvalidArgumentException', 'Disabling S3 backup is not currently supported.').
- format-conversion-enabled-omitted-writes-parquet-objects: KeyError: 'Enabled' at `assert on_conv["Enabled"] is True` — the described DataFormatConversionConfiguration carries no Enabled member.
- list-delivery-streams-resource-tag-condition-denied: AssertionError: expected the call to be refused, but it succeeded: {'DeliveryStreamNames': ['<stream>'], 'HasMoreDeliveryStreams': False, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected ('AccessDeniedException', 'User: <user-arn> is not authorized to perform: firehose:ListDeliveryStreams because no identity-based policy allows the firehose:ListDeliveryStreams action').
- delimited-de-aggregation-splits-one-record-across-jq-partitions: partitions read {'routed/team=green/': [b'', b'{...}'], 'routed/team=red/': [b'', b'{...}', b'{...}']} — the b'' element is the trailing delimiter.
- dynamic-partitioning-unparseable-record-lands-under-error-prefix: AssertionError: the partition should hold exactly the two JSON records, newline-separated: b'{...seq 0...}\n{...seq 1...}\n' (trailing newline).

## Steps to Reproduce
1. Create an ExtendedS3 stream, then UpdateDestination naming both S3DestinationUpdate and ExtendedS3DestinationUpdate -> compare the refusal message's member casing.
2. Create a Splunk stream with S3BackupMode FailedEventsOnly, update it to AllEvents, then update back to FailedEventsOnly -> compare the refusal message.
3. CreateDeliveryStream with DataFormatConversionConfiguration carrying SchemaConfiguration/Input/OutputFormatConfiguration and no Enabled, then DescribeDeliveryStream and read Destinations[0].ExtendedS3DestinationDescription.DataFormatConversionConfiguration['Enabled'].
4. Create an IAM user whose only firehose allow is conditioned on a resource tag, tag a stream to match, then call ListDeliveryStreams as that user.
5. Create a DirectPut stream with DynamicPartitioningConfiguration enabled, a MetadataExtraction processor and AppendDelimiterToRecord; PutRecordBatch a few JSON records; read the delivered object and split its body on b'\n'.
