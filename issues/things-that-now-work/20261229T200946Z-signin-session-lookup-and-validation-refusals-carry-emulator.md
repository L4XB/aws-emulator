Issue-Source: trace-sweep-divergence
Issue-Trace: signin-batch-revoke-sessions-principal-arn-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: signin-batch-revoke-sessions-principal-arn-length-bounds signin-get-session-unknown-and-overlong-session-refused
Issue-Shape-Id: com.amazonaws.signin#Signin
Issue-Key: signin|BatchRevokeSessions|2xx->2xx|$.errors[*].code
Issue-Key: signin|BatchRevokeSessions|2xx->2xx|$.errors[*].message
Issue-Key: signin|BatchRevokeSessions|4xx->4xx|$.message
Issue-Key: signin|GetSession|4xx->4xx|$.error
Issue-Key: signin|GetSession|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.signin#Signin
Issue-Trace-Services: com.amazonaws.signin#Signin
Issue-Commit: 3119b0e502c1f3fa91087f7ede50cd70e136862f

# signin session-lookup and validation refusals carry emulator-authored codes and messages

> _Note: this issue was identified against the code base at commit `3119b0e502c1f3fa91087f7ede50cd70e136862f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchRevokeSessions

## Description
Four net-new causes in the signin session surface. Every HTTP status the emulator chose is right; what diverges is the identity and the wording of the refusal payload it serves, in all four cases because the emulator authors its own sentence (or reuses the OAuth2 enum) instead of the sentence AWS words for that error class. A fixer must close all FOUR before submitting.

Cause 1 of 4 — BatchRevokeSessions reports a missing session with the OAuth2 enum instead of the exception name (fixture signin-batch-revoke-sessions-principal-arn-length-bounds, step task#2).
AWS: BatchRevokeSessions is a partial-failure batch — a sessionArn that names no session is not a top-level error but an entry in the 200 response's required `errors` list (Smithy: BatchRevokeSessions.output.errors -> BatchRevokeSessionErrorList of BatchRevokeSessionError{sessionArn, code, message}, all required; http 200). Per the recording, that entry's `code` is the exception NAME, the fixed string "ResourceNotFoundException", and its `message` is the fixed sentence "No session found for the given sessionArn" — both are fixed text with no variable parts; only the sibling `sessionArn` member is taken from the request.
Emulator: answers 200 with errors[0].code = "RESOURCE_NOT_FOUND" and errors[0].message = "Requested resource not found".
Why: RESOURCE_NOT_FOUND is the OAuth2ErrorCode enum value that belongs on the top-level ResourceNotFoundException.error member, not in a batch error entry. A client that branches on errors[].code == "ResourceNotFoundException" to tell a vanished session apart from a denied or throttled one matches nothing, so the whole batch reads as an unclassifiable failure, and a client that surfaces errors[].message shows a generic sentence instead of the one naming sessionArn as the offending input.
Fix: the BatchRevokeSessions handler's per-session error construction — it must emit the exception name and the per-member sentence rather than reusing the OAuth2 error enum and its generic text.

Cause 2 of 4 — the principalArn pattern clause renders the model's partition-pinned regex instead of AWS's partition-aware one (fixture signin-batch-revoke-sessions-principal-arn-length-bounds, step task#3).
AWS: a principalArn that is both under the minimum length and off-pattern produces the standard aggregate validation sentence with two clauses: "<N> validation errors detected: Value '<value>' at 'principalArn' failed to satisfy constraint: Member must have length greater than or equal to <min>; Value '<value>' at 'principalArn' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text is the framing ("validation errors detected", "Value", "at", "failed to satisfy constraint: Member must have length greater than or equal to", "Member must satisfy regular expression pattern:"); the variable parts are the error count, the rejected value and the member name, both from the request, and the bound and pattern, both from the member's constraints. Smithy: BatchRevokeSessions.principalArn -> PrincipalArnFilter @length(min 20, max 2048) supplies the bound 20. The pattern AWS reports in that clause is the partition-aware, unanchored form "arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root)|(iam::[0-9]{12}:[*]))" — recorded behavior: the on-disk model carries the narrower "^arn:aws:(...)$", so the recording, not the model, is the requirement here.
Emulator: 400, same two clauses, but the pattern clause reads "arn:aws:((iam::...))" — the "aws" partition literal with no "(-[a-z]+)*" partition-suffix group, i.e. the raw model trait text.
Why: the message is the only place AWS publishes the accepted ARN grammar, so a caller (or an SDK/CLI user reading the refusal) is told that only the aws partition is accepted and that aws-cn/aws-us-gov principal ARNs are structurally invalid, which is not what the service accepts. Hypothesis: the validator formats the clause straight from the @pattern trait rather than from the service's own published grammar.
Fix: the shared constraint-message renderer for signin's principalArn/ARN members (the validation layer that formats the pattern clause), which must publish the partition-aware grammar.

Cause 3 of 4 — GetSession's 404 body adds an `error` member AWS omits and replaces the session-specific sentence (fixture signin-get-session-unknown-and-overlong-session-refused, step task#2).
AWS: a well-formed sessionArn naming no active session is refused 404 with a body carrying ONLY `message`, the fixed sentence "No active session found for the given sessionArn" — no `error` member is present. Smithy models ResourceNotFoundException{error: OAuth2ErrorCode (required), message (required)} with httpError 404, but the recording shows the GetSession 404 serving no `error`, so the recording is the requirement. The message is entirely fixed text; it names the offending member (sessionArn) rather than echoing its value.
Emulator: answers 404 with $.error = "RESOURCE_NOT_FOUND" (a member the recorded response does not have at all) and $.message = "Requested resource not found".
Why: a client deserializing the 404 sees a member AWS never sends, and a client that distinguishes "no such session" from "session expired/revoked" by the message text gets a generic sentence that names neither the session nor the member, so the not-found cause is unrecoverable from the response.
Fix: GetSession's not-found path and its error serializer — the 404 must be serialized without the OAuth2 `error` member and with the operation's own sentence.

Cause 4 of 4 — the length-constraint message truncates the offending value instead of echoing it (fixture signin-get-session-unknown-and-overlong-session-refused, step task#3).
AWS: a sessionArn longer than its maximum is refused 400 with "1 validation error detected: Value '<value>' at 'sessionArn' failed to satisfy constraint: Member must have length less than or equal to <max>". Smithy: GetSession.sessionArn -> SessionArn @length(min 1, max 256) supplies the bound 256. Fixed text is the framing sentence; the variable parts are the count, the member name, the bound, and the rejected value — which is reproduced IN FULL, exactly as submitted, however long it is.
Emulator: 400 with the same framing, but the rejected value is cut short and a size annotation is appended, so the clause reads "Value '<first ~245 characters of the value>... [257 bytes]' at 'sessionArn' failed to satisfy constraint: Member must have length less than or equal to 256".
Why: "... [N bytes]" is emulator-authored text that appears in no AWS validation message, and the elision destroys the echo a caller uses to identify which of several submitted ARNs was rejected — precisely for the over-long inputs this clause exists to report. Any client asserting on the refusal text, or logging it to find the bad value, sees a sentence AWS never produces.
Fix: the validation-message renderer's value-echo step (the same constraint-message formatter as Cause 2) — it must not truncate or annotate the offending value.

Note: the open signin issues 20261029T191246Z / 20261102T032217Z (resource-policy and console-authorization unreachable) and 20261220T041935Z (ListSessions unreachable) concern routing/addressing of other signin operations and do not cover any of the four causes above: BatchRevokeSessions and GetSession are reached and answered here, just with the wrong payloads.

## Evidence
Replay of trace_set simparity-wire-aws-v1 (35 steps, 30 passed, 5 mismatched, score 85.7%); all four clusters report verdict=mismatch, stub_path="" and owned_by=[] (net-new).

Cause 1 — signin-batch-revoke-sessions-principal-arn-length-bounds#task#2, BatchRevokeSessions, status 200 expected / 200 actual:
  $.errors[0].code: expected 'ResourceNotFoundException', got 'RESOURCE_NOT_FOUND'
  $.errors[0].message: expected 'No session found for the given sessionArn', got 'Requested resource not found'

Cause 2 — signin-batch-revoke-sessions-principal-arn-length-bounds#task#3 (cluster also covers task#4), BatchRevokeSessions, status 400 expected / 400 actual:
  $.message expected: "2 validation errors detected: Value 'arn:aws:iam::123456' at 'principalArn' failed to satisfy constraint: Member must have length greater than or equal to 20; Value 'arn:aws:iam::123456' at 'principalArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root)|(iam::[0-9]{12}:[*]))"
  $.message actual:   same sentence but the pattern clause reads "arn:aws:((iam::[0-9]{12}:role/...)|...)" — the "(-[a-z]+)*" partition group is absent.
  (The ARN value shown is this recording's filler; the requirement is the clause grammar, not that value.)

Cause 3 — signin-get-session-unknown-and-overlong-session-refused#task#2, GetSession, status 404 expected / 404 actual:
  $.error: expected absent (None), got 'RESOURCE_NOT_FOUND'
  $.message: expected 'No active session found for the given sessionArn', got 'Requested resource not found'

Cause 4 — signin-get-session-unknown-and-overlong-session-refused#task#3, GetSession, status 400 expected / 400 actual:
  $.message expected: "1 validation error detected: Value '<the full 257-character sessionArn as submitted>' at 'sessionArn' failed to satisfy constraint: Member must have length less than or equal to 256"
  $.message actual:   "1 validation error detected: Value '<value cut off after ~245 characters>... [257 bytes]' at 'sessionArn' failed to satisfy constraint: Member must have length less than or equal to 256"

Model references used: Smithy BatchRevokeSessions (POST /batch-revoke-sessions, http 200; output.errors -> BatchRevokeSessionErrorList; principalArn -> PrincipalArnFilter @length(min 20, max 2048) + @pattern), GetSession (POST /get-session; sessionArn -> SessionArn @length(min 1, max 256)), BatchRevokeSessionError{sessionArn, code, message} all required, ResourceNotFoundException{error: OAuth2ErrorCode, message} httpError 404, ValidationException httpError 400.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture signin-batch-revoke-sessions-principal-arn-length-bounds.
   - Step task#2: BatchRevokeSessions with a sessionArns entry naming a session that does not exist -> 200; inspect errors[0].code and errors[0].message. Expect code "ResourceNotFoundException" and message "No session found for the given sessionArn"; the emulator serves "RESOURCE_NOT_FOUND" / "Requested resource not found".
   - Step task#3 (and task#4): BatchRevokeSessions with principalArn = "arn:aws:iam::123456" (under the 20-character minimum and off-pattern) -> 400; inspect message. The pattern clause must publish the partition-aware grammar "arn:aws(-[a-z]+)*:(...)"; the emulator publishes "arn:aws:(...)".
3. Replay fixture signin-get-session-unknown-and-overlong-session-refused.
   - Step task#2: GetSession with a well-formed sessionArn naming no active session -> 404; the body must carry message "No active session found for the given sessionArn" and NO error member; the emulator adds error "RESOURCE_NOT_FOUND" and serves "Requested resource not found".
   - Step task#3: GetSession with a sessionArn of 257 characters -> 400; the validation message must echo the submitted value in full; the emulator truncates it and appends "... [257 bytes]".
4. Re-replay both fixtures after the fix; all five steps (task#2/#3/#4 of the first, task#2/#3 of the second) must pass.
