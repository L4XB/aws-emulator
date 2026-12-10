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
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 3ec76f63adbd75ba60ca5a40ee34169138219cbd

# mgn InitializeService answers 204 with no body instead of the modeled 400 ValidationException

> _Note: this issue was identified against the code base at commit `3ec76f63adbd75ba60ca5a40ee34169138219cbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
Single cause (Cause 1 of 1): the mgn InitializeService handler can only conclude in success. It unconditionally serializes the modeled 204 empty-body success response, so the modeled client-error outcome of account initialization is never produced, and no error framing (status, x-amzn-errortype header, Content-Length for the error body) is emitted.

AWS: Smithy (model services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): InitializeService has http {method: POST, uri: /InitializeService, code: 204} and errors [AccessDeniedException httpError 403, ValidationException httpError 400]. com.amazonaws.mgn#ValidationException is a client error (httpError 400) with members message (LargeBoundedString), code, reason (ValidationExceptionReason) and fieldList. When initialization of the account's service-linked role / instance profiles cannot be completed, AWS answers HTTP 400 with header x-amzn-errortype: ValidationException, a Content-Length matching the serialized error body, and an awsJson1_1-shaped body carrying __type com.amazon.mgn#ValidationException plus reason and message. The error class's message is the operation's own failure text: recorded behavior only for the exact wording - the recording shows the fixed text "Failed to create SLR or instance profiles" with reason OTHER and no variable parts, so for this error class the whole message is fixed text. The requirements are the 400 status, the x-amzn-errortype: ValidationException header, the Content-Length of the error body (the recorded '123' is just that body's byte length, not a constant), and a ValidationException body with __type and reason populated.

Emulator: the same request is answered HTTP 204 with a completely empty body, no x-amzn-errortype header and no content-length header. Replay detail: "status: expected 400, got 204"; "$: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})"; "$headers.content-length: missing (expected '123', got None)"; "$headers.x-amzn-errortype: missing (expected 'ValidationException', got None)".

Why: a client bootstrapping an account is told initialization succeeded when the service-linked role and instance profiles were never created. SDKs key failure handling off the 4xx status and x-amzn-errortype, so no exception is raised, reason is never surfaced, no remediation or retry runs, and every later migration call proceeds against an account that is not initialized - a silent-success divergence, not a cosmetic one.

Fix: the mgn InitializeService handler plus the service's error serializer. The handler must be able to conclude in failure from the initialization state it actually attempts to establish instead of returning the unconditional 204; the error serializer must set HTTP 400, the x-amzn-errortype: ValidationException response header, a Content-Length for the serialized error body, and a body with __type com.amazon.mgn#ValidationException and the reason member taken from ValidationExceptionReason (plus message/code/fieldList when known).

Related open issue that does NOT cover this cluster: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md describes the same 204-instead-of-400 fault and names the same fixture step, but its recorded replay keys cover only $, $headers.x-amzn-errortype and status; the cluster now also diverges on $headers.content-length, so its pointer no longer resolves this cluster and the replay report reports it unowned (owned_by: none, stub_path: none).

Traces: mgn-account-bootstrap#task#1 (the only member of this cluster).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score_pct=48.1, divergence_count=40).

Fixture mgn-account-bootstrap, step task#1, operation InitializeService, service mgn, verdict mismatch, expected 400 / actual 204.
divergence_key: service=mgn|InitializeService|status=400->204|keys=$,$headers.content-length,$headers.x-amzn-errortype,status; owned_by: none; stub_path: none; affected_count 1.

Replay detail verbatim:
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})
  $headers.content-length: missing (expected '123', got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Expected (recorded AWS response): HTTP 400; header x-amzn-errortype: ValidationException; content-length for the error body; body {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}.
Actual (emulator): HTTP 204; no x-amzn-errortype; no content-length; empty body.

Model evidence: InitializeService http code 204, errors AccessDeniedException (403) and ValidationException (400); com.amazonaws.mgn#ValidationException members message/code/reason/fieldList, reason -> ValidationExceptionReason.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay fixture mgn-account-bootstrap alone.
3. Step task#1 issues POST /InitializeService against the mgn endpoint.
4. Observe HTTP 204, empty body, no x-amzn-errortype and no content-length header, where the recorded AWS response is HTTP 400 with x-amzn-errortype: ValidationException and a com.amazon.mgn#ValidationException body (reason OTHER).
5. Re-replay mgn-account-bootstrap#task#1 to confirm the 400 / ValidationException path, its errortype header and its Content-Length are produced.
