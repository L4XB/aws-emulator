Issue-Source: trace-sweep-divergence
Issue-Trace: connectscheduling-create-time-off-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectscheduling-create-time-off-refusals connectscheduling-time-off-by-id-and-balance-refusals
Issue-Shape-Id: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Key: connectscheduling|CreateTimeOff|4xx->2xx|$.Message
Issue-Key: connectscheduling|CreateTimeOff|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|CreateTimeOff|4xx->2xx|status
Issue-Key: connectscheduling|CreateTimeOff|4xx->4xx|$.Message
Issue-Key: connectscheduling|CreateTimeOff|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|CreateTimeOff|4xx->4xx|status
Issue-Key: connectscheduling|GetTimeOff|4xx->4xx|$.Message
Issue-Key: connectscheduling|GetTimeOff|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|GetTimeOff|4xx->4xx|status
Issue-Key: connectscheduling|ApproveTimeOff|4xx->4xx|$.Message
Issue-Key: connectscheduling|ApproveTimeOff|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|ApproveTimeOff|4xx->4xx|status
Issue-Key: connectscheduling|RejectTimeOff|4xx->4xx|$.Message
Issue-Key: connectscheduling|RejectTimeOff|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|RejectTimeOff|4xx->4xx|status
Issue-Key: connectscheduling|CancelTimeOff|4xx->4xx|$.Message
Issue-Key: connectscheduling|CancelTimeOff|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|CancelTimeOff|4xx->4xx|status
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->2xx|$
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->2xx|status
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->4xx|$.Message
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Trace-Services: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# AccessDeniedException is never raised: unauthorized instance callers get success or the wrong refusal (8 causes)

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTimeOff

## Description
The emulator implements no instance-level authorization for Amazon Connect Scheduling. Every one of the six bound operations models AccessDeniedException (Smithy: com.amazonaws.connectscheduling#AccessDeniedException, errorKind client, @httpError 403, required member Message; it is also a service common error bound to every operation), and the corpus records AWS refusing a caller that is not authorized for the requested Connect instance with HTTP 403, header x-amzn-errortype naming AccessDeniedException, and body {"Message": "Caller is not authorized to access the requested instance."}.

That message is wholly FIXED text for this error class — it names no request value, no instance id, no user and no resource id — so the emulator must reproduce it verbatim. The only variable part of the response is the per-run request id in the headers, which is not asserted.

The emulator never produces that refusal for any operation. Instead the request falls through to the normal handler, so the caller sees whatever the handler would have returned had it been authorized: a 2xx success when the request is otherwise well-formed, a 400 ValidationException when some field also fails validation, or a 404 ResourceNotFoundException when the (unauthorized) resource does not exist in state. In every case AWS answers 403 before any of those checks run: the authorization decision precedes both input validation and resource lookup.

AWS (all eight causes): 403, x-amzn-errortype: AccessDeniedException, {"Message": "Caller is not authorized to access the requested instance."}.

Cause 1 of 8: CreateTimeOff — unauthorized caller served a success.
  Fixture connectscheduling-create-time-off-refusals, step task#1.
  Emulator: 200 with the CreateTimeOff success body; no Message and no x-amzn-errortype header. A time off request is actually CREATED in state for a caller AWS refuses.

Cause 2 of 8: CreateTimeOff — unauthorized caller served a validation refusal.
  Fixture connectscheduling-create-time-off-refusals, step task#2.
  Emulator: 400 with x-amzn-errortype: ValidationException and no Message member. The emulator validated the input of a request AWS never admits; AWS answers 403 regardless of whether the input is valid.

Cause 3 of 8: GetTimeOff — unauthorized caller served a not-found refusal.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#1.
  Emulator: 404, x-amzn-errortype: ResourceNotFoundException, {"Message": "The specified resource was not found."}.

Cause 4 of 8: ApproveTimeOff — unauthorized caller served a not-found refusal.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#4.
  Emulator: 404, x-amzn-errortype: ResourceNotFoundException, {"Message": "The specified resource was not found."}.

Cause 5 of 8: RejectTimeOff — unauthorized caller served a not-found refusal.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#6.
  Emulator: 404, x-amzn-errortype: ResourceNotFoundException, {"Message": "The specified resource was not found."}.

Cause 6 of 8: CancelTimeOff — unauthorized caller served a not-found refusal.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#8.
  Emulator: 404, x-amzn-errortype: ResourceNotFoundException, {"Message": "The specified resource was not found."}.

Cause 7 of 8: PutTimeOffBalance — unauthorized caller served a success.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#11.
  Emulator: 200 with an empty body {} (PutTimeOffBalanceResponse has no members) and no x-amzn-errortype header. The balance is actually WRITTEN to state for a caller AWS refuses.

Cause 8 of 8: PutTimeOffBalance — unauthorized caller served a validation refusal.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#12.
  Emulator: 400 with x-amzn-errortype: ValidationException and no Message member, instead of 403.

Why this matters to a client: a client that tests permission handling — an SDK retry/credential layer, a least-privilege integration test, or any caller that branches on AccessDeniedException — never sees the refusal. In causes 1 and 7 the emulator additionally MUTATES state (a time off request created, a balance written) on a call AWS rejects outright, so a negative-authorization test both passes the wrong way and leaves the emulator's state inconsistent with what AWS would hold. In causes 2, 3, 4, 5, 6 and 8 the client receives an error of an entirely different class: it will branch into "bad input" or "resource missing" remediation (re-shape the request, create the resource) instead of "fix the caller's permissions", and ResourceNotFoundException/ValidationException are not retried or surfaced the way a 403 is.

Fix: an authorization gate in the Connect Scheduling request pipeline, evaluated for every bound operation BEFORE input validation and before any state lookup, mapping an unauthorized instance caller onto AccessDeniedException. The six operation handlers must not be reached at all for such a request, which is why the correct place is the service's shared request pre-handler rather than each operation's validation or state code. The AccessDeniedException serializer must emit 403, the x-amzn-errortype header, and the fixed Message text above.

Traces (examples of the defect): connectscheduling-create-time-off-refusals#task#1 (representative), connectscheduling-create-time-off-refusals#task#2, connectscheduling-time-off-by-id-and-balance-refusals#task#1, #task#4, #task#6, #task#8, #task#11, #task#12.

## Evidence
Cause 1 — connectscheduling-create-time-off-refusals#task#1 (CreateTimeOff):
  expected 403 / actual 200
  $.Message: missing (expected 'Caller is not authorized to access the requested instance.', got None)
  $headers.x-amzn-errortype: missing (expected AccessDeniedException-shaped, got None)

Cause 2 — connectscheduling-create-time-off-refusals#task#2 (CreateTimeOff):
  expected 403 / actual 400
  $.Message: missing (expected 'Caller is not authorized to access the requested instance.', got None)
  $headers.x-amzn-errortype: shape_mismatch (got 'ValidationException')

Cause 3 — connectscheduling-time-off-by-id-and-balance-refusals#task#1 (GetTimeOff):
  expected 403 / actual 404
  $.Message: value_mismatch (expected 'Caller is not authorized to access the requested instance.', got 'The specified resource was not found.')
  $headers.x-amzn-errortype: shape_mismatch (got 'ResourceNotFoundException')

Cause 4 — connectscheduling-time-off-by-id-and-balance-refusals#task#4 (ApproveTimeOff): identical to cause 3 — expected 403 / actual 404, Message 'The specified resource was not found.', errortype ResourceNotFoundException.

Cause 5 — connectscheduling-time-off-by-id-and-balance-refusals#task#6 (RejectTimeOff): identical to cause 3 — expected 403 / actual 404, Message 'The specified resource was not found.', errortype ResourceNotFoundException.

Cause 6 — connectscheduling-time-off-by-id-and-balance-refusals#task#8 (CancelTimeOff): identical to cause 3 — expected 403 / actual 404, Message 'The specified resource was not found.', errortype ResourceNotFoundException.

Cause 7 — connectscheduling-time-off-by-id-and-balance-refusals#task#11 (PutTimeOffBalance):
  expected 403 / actual 200
  $: empty_body (expected {'Message': 'Caller is not authorized to access the requested instance.'}, got {})
  $headers.x-amzn-errortype: missing (got None)

Cause 8 — connectscheduling-time-off-by-id-and-balance-refusals#task#12 (PutTimeOffBalance):
  expected 403 / actual 400
  $.Message: missing (expected 'Caller is not authorized to access the requested instance.', got None)
  $headers.x-amzn-errortype: shape_mismatch (got 'ValidationException')

Model grounding: Smithy com.amazonaws.connectscheduling#AccessDeniedException — structure, errorKind client, @httpError 403, member Message required; bound to CreateTimeOff, GetTimeOff, ApproveTimeOff, RejectTimeOff, CancelTimeOff and PutTimeOffBalance (service common error). Protocol restJson1, so the error is discriminated by the x-amzn-errortype header.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture connectscheduling-create-time-off-refusals and observe step task#1: issue CreateTimeOff (POST /scheduling/instances/{InstanceId}/users/{UserId}/timeoffs) as the fixture's unauthorized caller against the recorded instance. The emulator answers 200 and creates the time off request; AWS answers 403 AccessDeniedException with Message 'Caller is not authorized to access the requested instance.'
3. Step task#2 of the same fixture: the same unauthorized CreateTimeOff with an additionally invalid field yields 400 ValidationException instead of 403.
4. Replay fixture connectscheduling-time-off-by-id-and-balance-refusals and observe steps task#1 (GetTimeOff), task#4 (ApproveTimeOff), task#6 (RejectTimeOff) and task#8 (CancelTimeOff): each unauthorized call yields 404 ResourceNotFoundException with Message 'The specified resource was not found.' instead of 403 AccessDeniedException.
5. Steps task#11 and task#12 of that fixture: unauthorized PutTimeOffBalance (PUT /scheduling/instances/{InstanceId}/users/{UserId}/timeoff-balances/{ShiftActivityId}) yields 200 with an empty body (balance written) and 400 ValidationException respectively, instead of 403.
6. Confirm in each case that no response carries x-amzn-errortype: AccessDeniedException and no body carries the fixed Message text.
