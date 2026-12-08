Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-cbor-error-encoding-and-serialization-exception
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-cbor-error-encoding-and-serialization-exception
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|PutRecord|4xx->4xx|$.Message
Issue-Key: kinesis|DescribeStreamSummary|4xx->4xx|$.Message
Issue-Commit: ccc86a98d7612e38ef6c84de144f1f7acb584fba

# kinesis: 2 net-new causes — SerializationException coercion messages use Smithy type names and a placeholder instead of the offending value and AWS's runtime type

> _Note: this issue was identified against the code base at commit `ccc86a98d7612e38ef6c84de144f1f7acb584fba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
This issue bundles 2 net-new root causes, both in the request-body deserializer's type-coercion error path for Kinesis (awsJson1_1 / CBOR front door). In both cases the HTTP status (400) and the error code (SerializationException) are correct, but the Message the emulator serializes is not the message AWS emits: the emulator substitutes a fixed placeholder token for the offending value and names the Smithy/model type of the target member instead of the SDK runtime type AWS names in that message class. The message is part of the error contract, so both are fidelity defects.

The shared shape of AWS's message for this error class is:
  '<offending-value>' can not be converted to a <RuntimeType>
where the fixed text is "' can not be converted to a " (leading single quote before the value, no trailing punctuation), the FIRST variable part is the literal scalar the client sent for that member — reproduced verbatim from the request and wrapped in single quotes — and the SECOND variable part is the runtime type AWS maps the modelled member type to (blob -> ByteBuffer, string -> CharSequence). Nothing in the message is per-run: there is no request id, timestamp or generated id in it, so this diverges on content a client can depend on.

Cause 1 of 2: PutRecord — a non-blob scalar supplied for the blob member Data.
  AWS:      Smithy: PutRecord.Data targets the blob shape `Data` (required, @length min 0 max 10485760). The model declares no message text, so the message itself is recorded behavior only: the recorded response is 400 SerializationException with Message "'<value>' can not be converted to a ByteBuffer" — fixed text " can not be converted to a ByteBuffer" with the single-quoted offending scalar taken from the request's Data member (in the recording a string that is not valid base64/bytes). AWS names the deserialized target as ByteBuffer, the runtime type its JSON/CBOR unmarshaller maps a blob member to.
  Emulator: answers 400 SerializationException (status and code correct) but with Message "STRING_VALUE can not be converted to a Blob" — the offending value is replaced by the constant token STRING_VALUE (and the single quotes around it are dropped), and the target type is rendered as the Smithy type name "Blob" rather than "ByteBuffer".
  Why:      A client cannot tell WHICH value was rejected: every bad scalar for every blob member produces the same opaque text, so log triage, user-facing error surfacing and tests that assert on the offending value all break. Harness code that matches AWS's "converted to a ByteBuffer" wording (or that parses the quoted value out of the message) does not match the emulator's, so a Kinesis client is validated against a message AWS never emits.
  Fix:      The request deserializer / body-coercion layer for the Kinesis AWS-JSON(+CBOR) front door — the generic scalar-to-member coercion error constructor, not PutRecord's handler or its validation: it must interpolate the actual scalar from the parsed body and map modelled member types to the AWS runtime type names (blob -> ByteBuffer) instead of emitting a placeholder plus the Smithy type name.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#4 (PutRecord; expected "'notbytes' can not be converted to a ByteBuffer", got "STRING_VALUE can not be converted to a Blob").

Cause 2 of 2: DescribeStreamSummary — a numeric scalar supplied for a string member.
  AWS:      Smithy: DescribeStreamSummary.StreamName targets the string shape `StreamName` (@length 1..128, pattern ^[a-zA-Z0-9_.-]+$). Message text is recorded behavior only: the recorded response is 400 SerializationException with Message "'<value>' can not be converted to a CharSequence" — fixed text " can not be converted to a CharSequence" with the single-quoted offending scalar taken from the request member (in the recording the number the client sent where a string was modelled). AWS names the target of a modelled string member as CharSequence. Note the coercion error precedes @length/@pattern validation, so the refusal is SerializationException, not InvalidArgumentException.
  Emulator: answers 400 SerializationException (status and code correct) but with Message "NUMBER_VALUE can not be converted to a String" — again the constant placeholder NUMBER_VALUE in place of the quoted scalar from the request, and the Smithy type name "String" in place of "CharSequence".
  Why:      Same client impact as cause 1, on the string half of the coercion table: the rejected value is unrecoverable from the error, and the type name does not match AWS's, so clients and tests keyed on AWS's wording diverge. Because the placeholders are per-JSON-kind rather than per-value, two different bad inputs are indistinguishable.
  Fix:      Same component as cause 1 — the shared coercion-error constructor in the request deserializer must carry the offending scalar through and use the AWS runtime type mapping (string -> CharSequence).
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#5 (DescribeStreamSummary; expected "'12' can not be converted to a CharSequence", got "NUMBER_VALUE can not be converted to a String").

Neither cause is covered by an open issue: the existing kinesis issues (e.g. 20261204T054031Z-kinesis-2-net-new-causes-the-over-50, 20261103T071946Z-kinesis-4-net-new-root-causes-listchannels-misclassifies) concern operation-level validation and error-classification faults in handlers, not the protocol-layer SerializationException coercion message. No open issue carries these replay keys.

## Evidence
Replay of fixture kinesis-cbor-error-encoding-and-serialization-exception (trace set simparity-wire-aws-v1), 2 mismatched steps of 317 (315 passed):

Step task#4 — PutRecord, verdict mismatch, expected_status 400 / actual_status 400, divergence key service=kinesis|PutRecord|status=400->400|keys=$.Message:
  expected $.Message = "'notbytes' can not be converted to a ByteBuffer"
  actual   $.Message = "STRING_VALUE can not be converted to a Blob"

Step task#5 — DescribeStreamSummary, verdict mismatch, expected_status 400 / actual_status 400, divergence key service=kinesis|DescribeStreamSummary|status=400->400|keys=$.Message:
  expected $.Message = "'12' can not be converted to a CharSequence"
  actual   $.Message = "NUMBER_VALUE can not be converted to a String"

In both steps the only diverging field is $.Message; the status code and the SerializationException error code match. The divergence is in (a) the interpolated value — AWS quotes the scalar the request carried ('notbytes', '12'), the emulator emits the constant placeholders STRING_VALUE / NUMBER_VALUE — and (b) the target type name — AWS says ByteBuffer for a blob member and CharSequence for a string member, the emulator says Blob and String. 'notbytes' and '12' are this recording's request values, not part of the requirement; the fixed text " can not be converted to a " and the runtime type names ByteBuffer/CharSequence are.

Model evidence: smithy_query operation=PutRecord — Data targets blob shape Data (required, @length 0..10485760); smithy_query operation=DescribeStreamSummary — StreamName targets string shape StreamName (@length 1..128, pattern ^[a-zA-Z0-9_.-]+$). SerializationException is a protocol-level error and is not in either operation's modelled error list, so its message is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: against the Kinesis AWS-JSON/CBOR front door, send PutRecord with a non-blob scalar (e.g. the string "notbytes") in the Data member. Observe 400 SerializationException with Message "STRING_VALUE can not be converted to a Blob"; AWS answers "'notbytes' can not be converted to a ByteBuffer" (single-quoted request value + ByteBuffer).
3. Cause 2: send DescribeStreamSummary with a number (e.g. 12) where the string member StreamName is modelled. Observe 400 SerializationException with Message "NUMBER_VALUE can not be converted to a String"; AWS answers "'12' can not be converted to a CharSequence" (single-quoted request value + CharSequence).
4. Equivalently, replay fixture kinesis-cbor-error-encoding-and-serialization-exception and inspect steps task#4 and task#5: both mismatch on $.Message only.
