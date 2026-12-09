Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-trace-header-declared-number-must-cast-to-a-number
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-trace-header-declared-number-must-cast-to-a-number
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SendMessage|4xx->4xx|$.message
Issue-Key: sqs|SendMessageBatch|2xx->2xx|$.Failed[*].Message
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# sqs reports the wrong validation message for a Number-typed AWSTraceHeader system attribute

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
When a send request carries the message system attribute AWSTraceHeader declared with DataType 'Number' and a StringValue that is not a number, the emulator rejects the request with the correct status and error classification but with the WRONG error message: it emits its generic empty/type-mismatch sentence instead of AWS's number-cast sentence. The defect is in the shared validator for MessageSystemAttributes, so it shows up identically on the single-message path (where the text lands in the top-level `message` member) and on the batch path (where it lands in the failed entry's `Message` member). Model evidence (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): SendMessage input member MessageSystemAttributes -> MessageBodySystemAttributeMap keyed by MessageSystemAttributeNameForSends (values: AWSTraceHeader) with value shape MessageSystemAttributeValue, whose required member DataType documents the three logical data types String, Number and Binary and states that for the Number data type you must use StringValue; SendMessageBatch reports per-entry failures as BatchResultErrorEntry {Id, SenderFault, Code, Message}. 2 causes follow; each must be closed before this issue is submitted.

--- Cause 1 of 2: SendMessage with AWSTraceHeader declared DataType Number and a non-numeric StringValue returns the wrong message ---
AWS: Smithy: MessageSystemAttributeValue.DataType is required and the model documents Number as a supported logical data type that must be carried in StringValue; the value is therefore parsed as a number, and the recorded response shows the parse failure reported at 400 with the message "Can't cast the value of message system attribute 'AWSTraceHeader' to a number." Fixed text: "Can't cast the value of message system attribute '" + "' to a number."; the only variable part is the system attribute name taken from the request's MessageSystemAttributes key (AWSTraceHeader is today the only modelled name, but the name must come from the request, not be hard-coded). The status (400) and the error code the emulator already returns match the recording; only the message diverges.
Emulator: answers 400 with the message "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'." — a different error class entirely. It describes a missing/empty value of the String type, when the request supplied a present, non-empty value whose declared type was Number and whose content merely failed to cast.
Why: the declared DataType is dropped on the validation path, so every malformed system-attribute value is reported as the same empty-String fault. A client that branches on the message (or that surfaces it to an operator) is told to supply a non-empty String value for an attribute it already populated, and is given no indication that the failure was a numeric cast of its declared Number type — so the actual bug in the caller is undiagnosable and retrying with the same value loops.
Fix: the SendMessage handler's MessageSystemAttributes validation — it must branch on the entry's declared DataType and, for Number, emit the number-cast message with the request's attribute name interpolated, reserving the non-empty-String message for an actually absent or empty String-typed value.
Traces: sqs-trace-header-declared-number-must-cast-to-a-number#task#2.

--- Cause 2 of 2: SendMessageBatch reports the same wrong message in the failed entry's Message member ---
AWS: Smithy: SendMessageBatch answers 200 with Successful and Failed lists; a per-entry validation failure appears as a BatchResultErrorEntry whose Message member explains why that entry failed. The recorded response carries the same number-cast text as Cause 1, "Can't cast the value of message system attribute 'AWSTraceHeader' to a number.", with the same fixed text and the same single variable part (the system attribute name from that entry's MessageSystemAttributes key). The 200 status, the entry's Id, SenderFault and Code the emulator returns all match; only Message diverges.
Emulator: the failed entry's Message is "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'." — the same wrong empty-String text as Cause 1, confirming both paths share one validator.
Why: a batch sender gets no per-entry diagnosis of the real fault either, and because batch failures are reported inside a 200 response the message is the only signal the caller has about why that entry was rejected. Entry-level retry logic keyed on the explanation will resubmit an entry that can never succeed.
Fix: the same MessageSystemAttributes validation, shared by the SendMessageBatch entry path — the message it produces must be propagated unchanged into BatchResultErrorEntry.Message, so fixing Cause 1 in the shared validator fixes both; verify the batch path does not re-derive its own text.
Traces: sqs-trace-header-declared-number-must-cast-to-a-number#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (51 fixtures, 439 steps, 429 passed, 9 mismatched, 1 blocked, score 97.7%, emulator_up=true, emulator_detail: '/__admin/health answered 200 and the :40239 data listener accepts'). Two mismatch clusters, service=sqs, both in fixture sqs-trace-header-declared-number-must-cast-to-a-number:

Cause 1 — sqs-trace-header-declared-number-must-cast-to-a-number#task#2 (SendMessage), status 400 expected / 400 actual (status and error code agree):
  $.message: value_mismatch
    expected: "Can't cast the value of message system attribute 'AWSTraceHeader' to a number."
    actual:   "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'."
  divergence_key: service=sqs|SendMessage|status=400->400|keys=$.message

Cause 2 — sqs-trace-header-declared-number-must-cast-to-a-number#task#3 (SendMessageBatch), status 200 expected / 200 actual (the failure is reported per entry):
  $.Failed[0].Message: value_mismatch
    expected: "Can't cast the value of message system attribute 'AWSTraceHeader' to a number."
    actual:   "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'."
  divergence_key: service=sqs|SendMessageBatch|status=200->200|keys=$.Failed[0].Message

Message anatomy: the required text is "Can't cast the value of message system attribute '<name>' to a number." — fixed text "Can't cast the value of message system attribute '" and "' to a number.", with <name> taken from the request's MessageSystemAttributes key. No part of the expected message is a per-run value (no ids, timestamps or hosts), so the divergence is purely the emulator's wording/error-class choice.

Model evidence (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): MessageSystemAttributeValue members StringValue, BinaryValue, StringListValues, BinaryListValues, DataType (required; doc: 'Amazon SQS supports the following logical data types: String, Number, and Binary. For the Number data type, you must use StringValue.'); MessageSystemAttributeNameForSends is an enum whose only value is AWSTraceHeader; BatchResultErrorEntry = {Id (required), SenderFault (required), Code (required), Message}. SendMessage models InvalidMessageContents (400) plus the KMS/queue/security errors; SendMessageBatch models the batch-entry errors and reports per-entry faults in Failed rather than as a top-level error — consistent with the recorded 200.

Note: the other six sqs mismatch clusters in this replay are already owned by the open issue 20261127T152653Z-sqs-dispatches-signed-requests-with-origin-or-padded.md (Origin-header admission and header-normalization dispatch); that issue does not cover message system attribute validation, so these two causes are net-new.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1 — re-replay sqs-trace-header-declared-number-must-cast-to-a-number, step task#2: call SendMessage on the fixture's queue with MessageSystemAttributes = { "AWSTraceHeader": { "DataType": "Number", "StringValue": <a non-numeric string> } }. The response must be 400 whose `message` member is exactly "Can't cast the value of message system attribute 'AWSTraceHeader' to a number." (attribute name interpolated from the request key) — not "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'."
4. Cause 2 — same fixture, step task#3: call SendMessageBatch with one entry carrying the same Number-declared, non-numeric AWSTraceHeader system attribute. The response must be 200 with that entry in `Failed`, and Failed[0].Message must be the same number-cast sentence.
5. Regression check: send AWSTraceHeader with DataType 'String' and an absent or empty StringValue; that case must still produce "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'.", so the two error classes stay distinct on both the single and batch paths.
