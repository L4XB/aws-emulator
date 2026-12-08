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
Issue-Commit: 7e39961641580c7f4efe216e6f061000279512be

# mgn InitializeService unconditional 204 masks the recorded ValidationException error response

> _Note: this issue was identified against the code base at commit `7e39961641580c7f4efe216e6f061000279512be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
Single cause (Cause 1 of 1): the mgn InitializeService handler has exactly one outcome - the modeled 204 success - so the operation's modeled client-error path can never be produced, and the account-initialization failure the corpus records is reported to the caller as a success.

AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice, com.amazonaws.mgn#ApplicationMigrationService) models InitializeService with http {method: POST, uri: /InitializeService, code: 204} and errors [AccessDeniedException httpError 403, ValidationException httpError 400]. Smithy: ValidationException is a client error (httpError 400) with members message (LargeBoundedString, @length 0..65536), code (LargeBoundedString), reason (ValidationExceptionReason, values unknownOperation|cannotParse|fieldValidationFailed|other) and fieldList (ValidationExceptionFieldList). The protocol is awsJson-style, so the failure is carried as HTTP 400 + response header x-amzn-errortype: ValidationException + a body whose __type names the exception shape. For the error class exercised here the recorded response is: status 400, errortype header ValidationException, body __type com.amazon.mgn#ValidationException, reason OTHER, message "Failed to create SLR or instance profiles". The status, the error code (ValidationException) and the message are requirements. Message anatomy: "Failed to create SLR or instance profiles" is entirely FIXED text for this error class - it names the service-linked-role / instance-profile setup step that failed and takes no values from the request or from emulator state; `reason` is the modeled enum member for the class (recorded as OTHER), not a per-run value. Nothing in this response is a per-run value, so there is no request id, clock time or generated id to exclude. Content-Length is simply the byte length of that serialized error body (recorded as 123 for the recorded body) - the header must be present and consistent with the body the emulator actually emits, never the recorded number.

Emulator: the step is answered HTTP 204 with an empty body, no x-amzn-errortype header and no content-length header. Replay detail verbatim: "status: expected 400, got 204"; "$: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})"; "$headers.content-length: missing (expected '123', got None)"; "$headers.x-amzn-errortype: missing (expected 'ValidationException', got None)". The 204 is the operation's modeled success code, i.e. the handler short-circuits to success and never evaluates whether initialization actually completed.

Why: a client bootstrapping an account through InitializeService is told initialization succeeded when the service-linked role / instance profiles were not created. AWS SDKs decide success/failure from the HTTP status and the x-amzn-errortype header, so no MgnException is raised, ValidationException.reason is never surfaced, no retry or remediation branch runs, and every subsequent migration call (source-server registration, launch configuration, replication) proceeds against an account that was never initialized - the failure surfaces much later as an unrelated error, or not at all. The missing content-length makes the empty 204 additionally unframed for clients that size the body from headers.

Fix: the mgn InitializeService handler plus its error serializer. The handler needs a failure outcome driven by the initialization state it attempts to establish (SLR / instance-profile creation) instead of returning the modeled 204 unconditionally; the error serializer must then emit HTTP 400, the response header x-amzn-errortype: ValidationException, a JSON body carrying __type com.amazon.mgn#ValidationException with reason drawn from ValidationExceptionReason and message set to the fixed wording for the failing initialization step (plus code/fieldList where the model's members apply), and a content-length matching the serialized body.

Traces: fixture mgn-account-bootstrap, step task#1 (the only member of this cluster; affected_count 1).

Related already-open issues, which the replay did NOT report as owning this step (owned_by was empty, so this divergence is still live and unowned): "mgn InitializeService returns 204 success instead of modeled ValidationException failure" (20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md) describes the same handler but its recorded Issue-Key entries use a 4xx->2xx key form that does not join this cluster's divergence_key and it does not cover the missing content-length header; and "mgn empty-body 204 tag responses omit the Content-Length header" (20261104T100723Z-mgn-empty-body-204-tag-responses-omit-the.md) covers the tag operations' 204s, not InitializeService. Neither resolves this step.

## Evidence
Fixture mgn-account-bootstrap, step task#1, service mgn, operation InitializeService, verdict mismatch, affected ["mgn-account-bootstrap#task#1"] (affected_count 1).
divergence_key: service=mgn|InitializeService|status=400->204|keys=$,$headers.content-length,$headers.x-amzn-errortype,status

Expected (recorded AWS response):
  HTTP 400
  header x-amzn-errortype: ValidationException
  header content-length: length of the serialized error body (123 for the recorded body)
  body: {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}
    - fixed text: "Failed to create SLR or instance profiles" (whole message; no request- or state-derived parts)
    - modeled enum value: reason = OTHER (member ValidationExceptionReason)

Actual (emulator):
  HTTP 204 (the operation's modeled success code)
  no x-amzn-errortype header
  no content-length header
  empty body ({})

Replay detail verbatim:
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})
  $headers.content-length: missing (expected '123', got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Model support (smithy_query on services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  InitializeService: http {POST /InitializeService, code 204}; errors [AccessDeniedException httpError 403, ValidationException httpError 400]
  ValidationException: client error, httpError 400, members message/code (LargeBoundedString @length 0..65536), reason (ValidationExceptionReason: unknownOperation|cannotParse|fieldValidationFailed|other), fieldList (ValidationExceptionFieldList)

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay fixture mgn-account-bootstrap alone.
3. Observe step task#1: POST /InitializeService against the mgn endpoint.
4. The emulator answers HTTP 204, empty body, with neither x-amzn-errortype nor content-length; the recorded AWS response for the same step is HTTP 400 with x-amzn-errortype: ValidationException, a content-length matching the body, and a com.amazon.mgn#ValidationException body (reason OTHER, message "Failed to create SLR or instance profiles").
5. After the fix, re-replay mgn-account-bootstrap#task#1 and confirm the 400 / ValidationException path - status, errortype header, __type, reason and message - is produced, with content-length matching the emitted body.

## Resolution (Cause 1 of 1 declined for the replayed instance; what an attempt counts as established is tightened)

The handler defect this report describes is not in the tree: `InitializeService` attempts the creation
of the IAM resources an initialized account holds — this service's service-linked role and the two
server instance profiles — in the IAM service that OWNS them, records the account only once IAM
reports every one of them, and answers an attempt that could not establish them with the modelled
`ValidationException`: HTTP 400, `x-amzn-errortype: ValidationException`, a body carrying the `__type`
discriminator and the modelled `reason`, and the sentence whose variable part names WHICH kind could
not be created, framed with that body's own `content-length`.

Cause 1 is DECLINED for the REPLAYED instance. The recorded 400 is a fact about the recorded account
and identity — theirs could not create those resources — while on this emulator the same call presents
the account's own published credential against an IAM store holding no obstruction, so IAM reports the
service-linked role and both instance profiles afterwards and the model's own success code for that is
204. Reporting a failure for work that succeeded would be a refusal fitted to one recording. Every
state that DOES make the attempt fail is served as the modelled refusal with the recorded wording: a
caller whose policies do not allow the IAM writes, an account at IAM's role or instance-profile quota,
and — new here — an account that already holds an instance profile under one of those names bound to a
role of its own.

What this change tightens is what the attempt counts as ESTABLISHED. The read concluded "established"
from a profile of that name holding ANY role, so an account whose profile was bound to a role of its
own was answered 204 for a resource the initialization had not established and whose role this
service's servers do not run under. It now requires the profile to hold the role an instance assumes
through it — the role of the profile's own name, matched the way IAM names an entity, without regard to
ASCII case — so the account's own binding is left untouched and the attempt is the modelled refusal
naming the instance profiles. The service-linked-role read is unchanged: IAM reserves that path for a
service's own linked role, and AWS lets such a role carry a custom suffix, so any role filed there is
the resource.

Tests added: `tests/all/initialization_establishes_each_profiles_own_role.rs`, a table over what the
account already holds under that name (the profile's own role, a role of the account's own, no role at
all), driving the shared harness end to end over HTTP and reading the result back through IAM's own
API.
