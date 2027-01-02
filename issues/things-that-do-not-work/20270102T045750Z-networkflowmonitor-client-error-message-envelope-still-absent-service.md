Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-error-paths
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-error-paths
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|GetMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|DeleteMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|GetScope|4xx->4xx|$.message
Issue-Key: networkflowmonitor|CreateMonitor|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 5035167102e3ad5e3b936a7a6ca143b8dc403f1a

# networkflowmonitor client-error message envelope still absent: service/status/request-id suffix dropped on every modelled refusal (4 causes)

> _Note: this issue was identified against the code base at commit `5035167102e3ad5e3b936a7a6ca143b8dc403f1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMonitor

## Description
Four net-new wire divergences in the networkflowmonitor emulator, all from fixture networkflowmonitor-error-paths, sharing ONE fault: on every modelled client-error path the emulator serves the bare refusal sentence as the error structure's `message` member and stops, where NetworkFlowMonitor's recorded `message` continues with the exception envelope naming the service, the refusal's status code and the id of the request being refused. HTTP status and error shape are correct in all four; only the `message` text diverges. A fixer must close all FOUR causes below before submitting.

NOT covered by any open issue. The identical fault was filed as 20261104T054923Z-networkflowmonitor-error-messages-omit-aws-s-service-status.md and that issue now sits in the RESOLVED folder, yet replay of the same four steps against the emulator built from this checkout still shows the envelope missing in full — so the fault is either unfixed or regressed, and a resolved issue covers nothing. The open issue 20261229T124555Z-networkflowmonitor-query-and-scope-handles-are-resolved-against.md explicitly defers this envelope ('plus the SDK envelope filed separately') and carries none of these four replay keys; 20261229T015029Z-networkflowmonitor-getmonitor-error-response.md is a code-census finding about the monitor not-found helper and also carries none of them.

The envelope's SHAPE, the requirement shared by all four causes:
  Fixed text, reproduced literally: one space after the refusal sentence, then '(Service: ', then ', Status Code: ', then ', Request ID: ', then ')', a space, then '(SDK Attempt Count: ' and ')'.
  Variable parts, taken from the request/response being served and NEVER copied from a recording: the service name as this API reports it (NetworkFlowMonitor), the numeric HTTP status of the refusal actually being served, the id of the request being refused (one per request), and the attempt count.
  Template: "<refusal sentence> (Service: NetworkFlowMonitor, Status Code: <this response's status>, Request ID: <this request's id>) (SDK Attempt Count: <n>)". The recorded request ids (a730f233-aee7-404a-b5e4-72633ce93312, 9380bb0a-4f46-4977-89fc-6ca6bad8d628, e3eb05d4-6c80-47ce-b279-93ffed116e9e, 896402a1-214b-4ee8-8f5a-9c2b8b006834) and the recorded monitor/scope names merely FILL that template; they are not part of it. The gap is not a per-run value difference: the emulator emits none of the envelope's fixed literals at all.

Cause 1 of 4: GetMonitor on an unknown monitor returns only the bare not-found sentence.
  AWS: Smithy: GetMonitor = GET /monitors/{monitorName}, monitorName @httpLabel @required (ResourceName, @length 1..255, @pattern ^[a-zA-Z0-9_.-]+$); declares com.amazonaws.networkflowmonitor#ResourceNotFoundException, errorKind client, @httpError 404, doc 'The request specifies a resource that doesn't exist.', sole member `message` -> String. Recorded behavior only for the wording: HTTP 404, message = fixed text 'Monitor [' + the monitor ARN built from the requested monitorName + "] doesn't exist", then the envelope above with status 404 and this request's id.
  Emulator: HTTP 404 and ResourceNotFoundException are correct, but message ends at "doesn't exist" - the envelope is absent entirely.
  Why: a client that matches AWS's full message text finds no match, and a client that reads the message to recover a correlation id for a support case gets none.
  Fix: this service's shared client-error response construction, where the ResourceNotFoundException `message` is assembled for the GetMonitor not-found path. The envelope carries the id of the request being served, so it cannot be a compile-time constant and must be appended where the error response is built.
  Traces: networkflowmonitor-error-paths#task#1.

Cause 2 of 4: DeleteMonitor on an unknown monitor returns only the bare not-found sentence.
  AWS: Smithy: DeleteMonitor = DELETE /monitors/{monitorName}, @idempotent, same monitorName constraints; declares the same ResourceNotFoundException (@httpError 404, member `message`). Recorded behavior only: HTTP 404, message = 'Monitor [' + the monitor ARN for the requested name + "] doesn't exist" + envelope, the envelope's status being 404 and its id this request's own.
  Emulator: HTTP 404 and the error shape are correct; message stops at "doesn't exist" with no envelope.
  Why: same as cause 1, on the path most likely to be retried or escalated, so the refusal a caller logs carries no correlatable request id.
  Fix: the DeleteMonitor not-found refusal path, through the same shared error-message assembly as cause 1 - fixing that assembly should close both monitor causes at once.
  Traces: networkflowmonitor-error-paths#task#2.

Cause 3 of 4: GetScope with a malformed scope identifier returns only the bare invalid-ARN sentence.
  AWS: Smithy: GetScope = GET /scopes/{scopeId}, scopeId @httpLabel @required @length(min 1); declares com.amazonaws.networkflowmonitor#ValidationException, errorKind client, @httpError 400, doc 'Invalid request.', sole member `message`. Recorded behavior only for the wording: HTTP 400, message = the wholly fixed sentence 'The provided Scope ARN is not valid' followed by the envelope with status 400 and this request's id.
  Emulator: HTTP 400 and ValidationException are correct; message is exactly 'The provided Scope ARN is not valid' with no envelope. The refusal sentence here has no variable part, so the missing envelope is the only divergence.
  Why: a validation refusal is what a client surfaces to a user or writes to a log; without the service/status/request-id envelope that log line cannot be joined back to the request, and a text assertion against AWS's message fails.
  Fix: the GetScope scope-identifier validation refusal path and the same ValidationException message assembly.
  Traces: networkflowmonitor-error-paths#task#3.

Cause 4 of 4: CreateMonitor against a scopeArn that resolves to no scope returns only the bare access-denied sentence.
  AWS: Smithy: CreateMonitor = POST /monitors, @idempotent, scopeArn @required (Arn, @length 20..2048, @pattern ^arn:.*$); declares com.amazonaws.networkflowmonitor#AccessDeniedException, errorKind client, @httpError 403, doc "You don't have sufficient permission to perform this action.", sole member `message`. Recorded behavior only: HTTP 403 with message = the wholly fixed sentence "scope supplied doesn't exist" followed by the envelope with status 403 and this request's id. (AWS reports an unresolvable scopeArn as 403 AccessDeniedException, not 404; the emulator already matches that part.)
  Emulator: HTTP 403 and AccessDeniedException are correct; message is exactly "scope supplied doesn't exist", no envelope. As in cause 3 the whole sentence is fixed text, so the envelope is the sole delta.
  Why: same as above - the only machine-readable correlation AWS offers on this refusal lives in the message, and the emulator drops it.
  Fix: the CreateMonitor scope-resolution refusal path and the same AccessDeniedException message assembly. Because all four causes are one missing suffix across three different error shapes, the correct fix is one place in the service's error-response construction covering every modelled client error, not four independent string edits.
  Traces: networkflowmonitor-error-paths#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, not_implemented=0, 94 steps, 84 passed, 10 mismatched (score 89.4%). Four of the mismatches are net-new and all four are in fixture networkflowmonitor-error-paths, each keyed on $.message alone (keys=$.message in every divergence_key), with expected_status == actual_status in every one.

Cause 1 - networkflowmonitor-error-paths#task#1, GetMonitor, status 404 -> 404, divergence_key "service=networkflowmonitor|GetMonitor|status=404->404|keys=$.message".
  Expected $.message: "Monitor [arn:aws:networkflowmonitor:us-west-2:000000000000:monitor/sim2real-probe-networkflowmonitor-missing-monitor-d303928e] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: a730f233-aee7-404a-b5e4-72633ce93312) (SDK Attempt Count: 1)"
  Actual   $.message: "Monitor [arn:aws:networkflowmonitor:us-west-2:000000000000:monitor/sim2real-probe-networkflowmonitor-missing-monitor-d303928e] doesn't exist"

Cause 2 - networkflowmonitor-error-paths#task#2, DeleteMonitor, status 404 -> 404, divergence_key "service=networkflowmonitor|DeleteMonitor|status=404->404|keys=$.message".
  Expected $.message: "Monitor [arn:aws:networkflowmonitor:us-west-2:000000000000:monitor/sim2real-probe-networkflowmonitor-missing-monitor-d303928e] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: 9380bb0a-4f46-4977-89fc-6ca6bad8d628) (SDK Attempt Count: 1)"
  Actual   $.message: "Monitor [arn:aws:networkflowmonitor:us-west-2:000000000000:monitor/sim2real-probe-networkflowmonitor-missing-monitor-d303928e] doesn't exist"

Cause 3 - networkflowmonitor-error-paths#task#3, GetScope, status 400 -> 400, divergence_key "service=networkflowmonitor|GetScope|status=400->400|keys=$.message".
  Expected $.message: 'The provided Scope ARN is not valid (Service: NetworkFlowMonitor, Status Code: 400, Request ID: e3eb05d4-6c80-47ce-b279-93ffed116e9e) (SDK Attempt Count: 1)'
  Actual   $.message: 'The provided Scope ARN is not valid'

Cause 4 - networkflowmonitor-error-paths#task#4, CreateMonitor, status 403 -> 403, divergence_key "service=networkflowmonitor|CreateMonitor|status=403->403|keys=$.message".
  Expected $.message: "scope supplied doesn't exist (Service: NetworkFlowMonitor, Status Code: 403, Request ID: 896402a1-214b-4ee8-8f5a-9c2b8b006834) (SDK Attempt Count: 1)"
  Actual   $.message: "scope supplied doesn't exist"

In all four the expected value is exactly the emulator's string plus the envelope " (Service: NetworkFlowMonitor, Status Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)". None of the envelope's fixed literals ('(Service: ', ', Status Code: ', ', Request ID: ', '(SDK Attempt Count: ') nor the service name appear anywhere in the emulator's output, so this is not merely a differing per-run request id - the emulator emits no envelope at all. The ARNs, monitor/scope names and request ids quoted above are this run's fill-ins for the template; the requirement is the template's fixed literals plus the per-request status and id.

## Steps to Reproduce
1. Clone this repo and boot the emulator built from it (/__admin/health answered 200; the data listener accepts).
2. Replay trace set simparity-wire-aws-v1, fixture networkflowmonitor-error-paths (steps task#1..task#4). Equivalently, by hand against the emulator's networkflowmonitor endpoint:
   a. GET /monitors/<a monitorName that was never created> -> HTTP 404 ResourceNotFoundException. Observe $.message ends at "doesn't exist" instead of continuing " (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <this request's id>) (SDK Attempt Count: 1)". [step task#1]
   b. DELETE /monitors/<that same unknown monitorName> -> HTTP 404 ResourceNotFoundException, same truncated message. [step task#2]
   c. GET /scopes/<a malformed scope identifier> -> HTTP 400 ValidationException with $.message exactly 'The provided Scope ARN is not valid', no envelope. [step task#3]
   d. POST /monitors with a valid monitorName and localResources and a scopeArn that resolves to no scope -> HTTP 403 AccessDeniedException with $.message exactly "scope supplied doesn't exist", no envelope. [step task#4]
3. In each case assert the HTTP status and error shape (which already match) and the full message text. Re-replay networkflowmonitor-error-paths steps task#1, task#2, task#3 and task#4 to confirm a fix - all four must pass.
