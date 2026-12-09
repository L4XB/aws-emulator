Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-log-group-read-and-patch
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-log-group-read-and-patch
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|UpdateResource|4xx->4xx|$.message
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# cloudcontrolapi: a failing test patch operation is refused with emulator wording instead of AWS's [TEST Operation] value mismatch

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
One net-new cause in the UpdateResource patch-refusal wording.

Cause 1 of 1: an RFC 6902 `test` operation whose asserted value does not hold is refused with the right status but the wrong message.

AWS: recorded behavior only — the cloudcontrol Smithy model constrains PatchDocument (required, len 1..262144) and models the client errors (InvalidRequestException @ 400, among others) but states no message text. The recording shows AWS refusing the call with HTTP 400 and the message "[TEST Operation] value mismatch" — the whole message, with no "Invalid PatchDocument:" prefix. That wording belongs to the family Cloud Control API already uses for patch-reader verdicts, "[<OPERATION> Operation] <reason>" (the emulator itself implements the sibling form "[ADD Operation] noSuchPath in source, path provided : /<path>"). For this error class the entire text is fixed: "[TEST Operation] value mismatch" has no variable part — it names neither the path nor the values, so nothing is taken from the request.

Emulator: HTTP 400 (status matches) with $.message = "Invalid PatchDocument: the test operation at path '/RetentionInDays' could not be applied to the resource model" — emulator-authored wording, lower-case operation name, the "Invalid PatchDocument: " prefix AWS does not use for this verdict, and a path interpolated into a message whose AWS form carries no variables.

Why: the message is the only thing distinguishing a failed optimistic-concurrency `test` from the other reasons a patch is refused, since the status and error shape are the same. A client that gates a read-modify-write retry on AWS's "[TEST Operation] value mismatch" text (the normal way to detect that the resource moved under it) never matches, so it reports an opaque bad-request instead of retrying, and log/alarm rules keyed on AWS's wording never fire.

Fix: the patch-refusal message rendering in the Cloud Control crate's state module — PatchRefusal::NotApplicable's text and the document_message path that wraps it in invalid_patch_document_message. A `test` step that did not hold must render AWS's own "[TEST Operation] value mismatch" (unprefixed), exactly as the neighbouring NoSuchPath verdict already renders "[<OP> Operation] noSuchPath in source, path provided : /<path>"; the other NotApplicable reasons must keep AWS's wording for their own class rather than sharing one emulator-authored sentence.

Traces: cloudcontrol-log-group-read-and-patch#task#7 (single-step cluster).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up). Cluster divergence_key service=cloudcontrolapi|UpdateResource|status=400->400|keys=$.message; fixture cloudcontrol-log-group-read-and-patch, step task#7, verdict mismatch, expected_status 400, actual_status 400, affected_count 1.

Detail verbatim: "$.message: value_mismatch (expected '[TEST Operation] value mismatch', got \"Invalid PatchDocument: the test operation at path '/RetentionInDays' could not be applied to the resource model\")".

Expected message: "[TEST Operation] value mismatch" — entirely fixed text for this error class (no request- or state-derived part). Actual message: "Invalid PatchDocument: the test operation at path '/RetentionInDays' could not be applied to the resource model", where '/RetentionInDays' is interpolated from the request's patch document — a variable AWS's message for this class does not carry. HTTP status (400) and the error shape are not in divergence.

Smithy evidence (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): UpdateResource input PatchDocument required, target PatchDocument, length 1..262144, pattern ^[\s\S]*$, @sensitive; modeled client errors include InvalidRequestException (httpError 400), NotUpdatableException (400), GeneralServiceException (400). No message text is modeled, hence "recorded behavior only".

Code citations: services/service-com-amazonaws-cloudcontrol-cloudapiservice/src/state.rs:1447-1450 (PatchRefusal::NotApplicable detail "the {operation} operation at path '{path}' could not be applied to the resource model"), :1483 (NotApplicable wrapped by invalid_patch_document_message), :2539-2541 (`Invalid PatchDocument: {detail}`), :2550-2553 (`no_such_path_message` — the "[<OP> Operation] ..." family AWS uses, already implemented for the sibling verdict); src/ops/update_resource.rs:611-627 (where the refusal is chosen).

## Steps to Reproduce
1. cloudcontrolapi:CreateResource TypeName=AWS::Logs::LogGroup with RetentionInDays=7 and wait for SUCCESS.
2. cloudcontrolapi:UpdateResource TypeName=AWS::Logs::LogGroup Identifier=<that group> with a PatchDocument whose first step asserts a value the resource does not hold, e.g. [{"op":"test","path":"/RetentionInDays","value":1},{"op":"replace","path":"/RetentionInDays","value":90}].
   Expected: HTTP 400 with message "[TEST Operation] value mismatch".
   Emulator: HTTP 400 with message "Invalid PatchDocument: the test operation at path '/RetentionInDays' could not be applied to the resource model".
3. Replay fixture cloudcontrol-log-group-read-and-patch step task#7 and confirm $.message matches.
