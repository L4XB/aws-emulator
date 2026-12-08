Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-data-format-conversion-with-gzip-compression
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-data-format-conversion-with-gzip-compression firehose-kfi-traj-kinesis-source-mistakes
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|CreateDeliveryStream|4xx->4xx|$.message
Issue-Commit: f2df2c9d47a6ed45cf57c106c440c3a82a612144

# firehose: CreateDeliveryStream data-format-conversion compression validation message is truncated to its first sentence

> _Note: this issue was identified against the code base at commit `f2df2c9d47a6ed45cf57c106c440c3a82a612144`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
One cause.

Cause 1 of 1: the InvalidArgumentException raised when an ExtendedS3 destination enables DataFormatConversionConfiguration while the S3 CompressionFormat is something other than UNCOMPRESSED carries only the first sentence of AWS's message; the emulator drops the second, remediation sentence.

AWS: Smithy model (services/service-com-amazonaws-firehose-firehose-20150804) binds CreateDeliveryStream errors InvalidArgumentException | InvalidKMSResourceException | LimitExceededException | ResourceInUseException, all httpError 400 (defaulted); ExtendedS3DestinationConfiguration.DataFormatConversionConfiguration is documented as converting JSON to Parquet/ORC before writing to Amazon S3, and the model itself states no cross-member constraint between it and CompressionFormat — so for the message text this is recorded behavior only. The recording shows AWS rejecting the request with HTTP 400 and the two-sentence message: "The S3 destination's compression format must be set to UNCOMPRESSED when data format conversion is enabled. To enable compression within the converted output format, set the appropriate serialization option in the output format configuration." Both sentences are FIXED text for this error class — the message has no variable parts (no stream name, member name, format value or limit is interpolated), so the whole string is the requirement.

Emulator: returns the correct HTTP 400 for the same request but serializes $.message as only "The S3 destination's compression format must be set to UNCOMPRESSED when data format conversion is enabled.", omitting the trailing sentence "To enable compression within the converted output format, set the appropriate serialization option in the output format configuration." The status and the diverging field are the same in both replayed clusters (a GZIP-compressed data-format-conversion stream, and a Kinesis-sourced mistakes trajectory), so the defect is in the single message constant, not in the detection of the invalid combination.

Why: a client that asserts on, logs or surfaces the service's error message gets a materially different string from the emulator than from AWS. Tests and SDK-level assertions that match the full documented message fail, and operators reading the emulator's error lose the remediation half of AWS's guidance (set the serialization option in the output format configuration rather than the S3 compression format), which is the only part of the message that tells them how to fix the request.

Fix: belongs in the CreateDeliveryStream validation path of the firehose service crate — the constant that builds the InvalidArgumentException message for the DataFormatConversionConfiguration/CompressionFormat cross-member check must carry AWS's complete two-sentence text, not just the first sentence. No change to status (400) or error code (InvalidArgumentException) is needed.

Traces: firehose-data-format-conversion-with-gzip-compression#task#6 (representative) and firehose-kfi-traj-kinesis-source-mistakes#task#10 — same cluster, divergence_key service=firehose|CreateDeliveryStream|status=400->400|keys=$.message.

## Evidence
Replay cluster (verdict=mismatch, expected_status=400, actual_status=400), fixture firehose-data-format-conversion-with-gzip-compression step task#6, affected_count=2:

$.message: value_mismatch
  expected: "The S3 destination's compression format must be set to UNCOMPRESSED when data format conversion is enabled. To enable compression within the converted output format, set the appropriate serialization option in the output format configuration."
  actual:   "The S3 destination's compression format must be set to UNCOMPRESSED when data format conversion is enabled."

Other cluster member: firehose-kfi-traj-kinesis-source-mistakes#task#10.
Model evidence: CreateDeliveryStream -> InvalidArgumentException, errorKind client, httpError 400 (defaulted). Message text is recorded behavior only; it is wholly fixed text with no request- or state-derived parts.

## Steps to Reproduce
1. Replay fixture firehose-data-format-conversion-with-gzip-compression against the emulator and stop at step task#6: CreateDeliveryStream with an ExtendedS3DestinationConfiguration whose DataFormatConversionConfiguration is Enabled and whose S3 CompressionFormat is GZIP (i.e. not UNCOMPRESSED).
2. Observe the response: HTTP 400 InvalidArgumentException, as expected.
3. Compare $.message with the recorded AWS message: the emulator stops after "...when data format conversion is enabled." and omits "To enable compression within the converted output format, set the appropriate serialization option in the output format configuration."
4. The same single-sentence message is returned at firehose-kfi-traj-kinesis-source-mistakes#task#10.
