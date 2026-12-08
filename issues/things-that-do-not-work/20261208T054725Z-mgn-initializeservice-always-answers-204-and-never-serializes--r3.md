Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-account-bootstrap
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-account-bootstrap
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|InitializeService|4xx->2xx|$headers.content-length
Issue-Related: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md
Issue-Commit: ea360ff4bc018fae36b474c6268fbefa68df3791

# mgn InitializeService always answers 204 and never serializes the modeled ValidationException

> _Note: this issue was identified against the code base at commit `ea360ff4bc018fae36b474c6268fbefa68df3791`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
Single cause (Cause 1 of 1): mgn InitializeService has no failure path in the emulator — it unconditionally returns the modeled success code, so the modeled client-error response (status, error-type header, error body and the Content-Length framing that goes with it) is never produced.

AWS: Smithy (model services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json) binds InitializeService to http {method: POST, uri: /InitializeService, code: 204} with errors AccessDeniedException (httpError 403) and ValidationException (httpError 400). com.amazonaws.mgn#ValidationException is a client error structure with members message (LargeBoundedString, @length 0..65536), code, reason (ValidationExceptionReason, modeled values unknownOperation|cannotParse|fieldValidationFailed|other) and fieldList (ValidationExceptionFieldList). When account initialization cannot complete, AWS answers HTTP 400 with header x-amzn-errortype: ValidationException, a JSON body whose __type is the ValidationException shape id and whose reason member carries the ValidationExceptionReason value, and a Content-Length header framing that body. Recorded behavior only for the message wording and the reason casing: the recording shows reason "OTHER" and the message "Failed to create SLR or instance profiles". That message is entirely fixed text for this error class — it names no request value and no state value — so it is the requirement for the service-linked-role / instance-profile failure case; the recorded Content-Length (123) and request id are per-run values of that body and are NOT requirements, only the presence and correctness of the header is.

Emulator: the same request is answered HTTP 204 with an empty body, no x-amzn-errortype header and no Content-Length header. Replay detail verbatim: "status: expected 400, got 204"; "$: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})"; "$headers.content-length: missing (expected '123', got None)"; "$headers.x-amzn-errortype: missing (expected 'ValidationException', got None)". The handler therefore returns the static 204 success response on every invocation and the error serializer is never reached.

Why: a client bootstrapping an account through InitializeService is told initialization succeeded when service-linked-role and instance-profile setup did not. AWS SDKs decide failure from the 4xx status plus x-amzn-errortype, so no ValidationException is raised, the reason is never surfaced, no retry/remediation runs, and every subsequent mgn call proceeds against an account that was never initialized. The missing Content-Length additionally leaves the error body unframed for clients that length-delimit responses.

Fix: the mgn InitializeService handler plus its error serializer. The handler must be able to conclude in failure from the initialization state it attempts to establish rather than always emitting the 204 success code; the error serializer must then emit HTTP 400, the x-amzn-errortype: ValidationException header, a Content-Length header matching the serialized body, and a body carrying __type com.amazon.mgn#ValidationException with reason populated from ValidationExceptionReason (and message/code/fieldList when known).

Related open issue, which does NOT cover this: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md describes the 204-instead-of-400 status/body/errortype divergence but its recorded keys omit the missing $headers.content-length on the error response, and replay reports this cluster as unowned (owned_by: []). The empty-body Content-Length gap is also discussed for the 204 tag responses in 20261104T100723Z-mgn-empty-body-204-tag-responses-omit-the.md, which is a different operation set and a different (success) response.

Traces: fixture mgn-account-bootstrap, step task#1 (sole member of the cluster, affected_count 1).

## Evidence
Fixture mgn-account-bootstrap, step task#1, operation InitializeService, service mgn, verdict mismatch, affected: [mgn-account-bootstrap#task#1].

Expected (recorded AWS response):
  HTTP 400
  x-amzn-errortype: ValidationException
  content-length: present (123 in the recording — a per-run byte count of the body, not a requirement)
  body: {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}
    - fixed text: the whole message "Failed to create SLR or instance profiles" (no request- or state-derived variable parts)
    - required: status 400, errortype header value ValidationException, __type = the ValidationException shape id, reason member populated

Actual (emulator):
  HTTP 204
  no x-amzn-errortype header
  no content-length header
  empty body ({})

Replay detail verbatim:
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})
  $headers.content-length: missing (expected '123', got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Model support (smithy_query): InitializeService http {POST /InitializeService, code 204}; errors [AccessDeniedException httpError 403, ValidationException httpError 400]; ValidationException members message/code/reason/fieldList with reason -> ValidationExceptionReason {unknownOperation, cannotParse, fieldValidationFailed, other}.

## Steps to Reproduce
1. git_clone the mockforge-aws-emulator repo for this work item and boot the emulator built from that checkout (health at /__admin/health, data listener accepting).
2. Run replay_wire_corpus against trace set simparity-wire-aws-v1.
3. Inspect fixture mgn-account-bootstrap, step task#1: POST /InitializeService to the mgn endpoint.
4. Observe the emulator answering HTTP 204, empty body, no x-amzn-errortype and no content-length, where the recorded AWS response is HTTP 400 with x-amzn-errortype: ValidationException, a content-length header and a com.amazon.mgn#ValidationException body (reason OTHER, message "Failed to create SLR or instance profiles").
5. After the fix, re-replay mgn-account-bootstrap#task#1 and confirm status 400, the errortype header, a framed body with Content-Length, and the ValidationException body with its reason member.
