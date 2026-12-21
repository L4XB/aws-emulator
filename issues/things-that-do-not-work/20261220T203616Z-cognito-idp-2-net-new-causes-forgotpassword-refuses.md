Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.__type
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.message
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 80e4d6f2a56b66d9e04bd3310752b82eda61a636

# cognito-idp: 2 net-new causes — ForgotPassword refuses an unresolvable client id as a pattern violation, and InitiatePointInTimeRecovery never answers

> _Note: this issue was identified against the code base at commit `80e4d6f2a56b66d9e04bd3310752b82eda61a636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ForgotPassword

## Description
Two net-new wire divergences in cognito-idp, neither of them carried by any open issue's replay key (both clusters came back with an empty owned_by and no stub_path).

Cause 1 of 2: ForgotPassword rejects a client id that cannot be resolved as an input-pattern violation instead of as an unresolvable username/client-id pair. Fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges, step task#7.
  AWS: Smithy: ForgotPassword.ClientId -> ClientIdType, required, @length min 1 max 128, @pattern ^[\w+]+$, sensitive; modeled errors include InvalidParameterException and ResourceNotFoundException. The recording shows that AWS does NOT front-run ForgotPassword with that member pattern for a syntactically odd client id: for a ClientId that no app client in the pool matches, it answers HTTP 400 with __type "ResourceNotFoundException" and message "Username/client id combination not found." — i.e. the request is accepted into the handler, the client/username pair is resolved, and the refusal is the resolution failure. Fixed text of that message is the whole string "Username/client id combination not found." (no variable part; the client id and username are deliberately not echoed, because both members are @sensitive). Recorded behavior only for the precedence of resolution over the member pattern.
  Emulator: HTTP 400 with __type "InvalidParameterException", x-amzn-errortype "InvalidParameterException:", and message "1 validation error detected: Value '<clientId>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+" — the generic constraint-validation refusal, which also echoes the @sensitive client id back to the caller.
  Why: a client that probes a forgot-password flow with a stale or wrong app-client id gets the wrong error class (InvalidParameterException instead of ResourceNotFoundException) and the wrong message, so SDK error-type dispatch (catch ResourceNotFoundException to re-resolve the app client, vs. catch InvalidParameterException to treat the input as malformed) branches the wrong way and the request is never retried against the right client. The emulator additionally leaks a sensitive member's value into an error message AWS keeps out of it.
  Fix: ForgotPassword's input validation / handler ordering — the ClientId member pattern must not be enforced ahead of app-client resolution for this operation; the unresolved client/username pair must produce ResourceNotFoundException with AWS's fixed message text.
  Traces: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#7.

Cause 2 of 2: InitiatePointInTimeRecovery never sends a response; the connection stays open until the fixture's 600 s budget is spent. Fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4.
  AWS: Smithy: InitiatePointInTimeRecovery(UserPoolId required, @pattern ^[\w-]+_[0-9a-zA-Z]+$, @length 1..55; RestoreTimestamp required timestamp) -> InitiatePointInTimeRecoveryResponse{Restoration}; modeled errors ConcurrentModificationException, FeatureUnavailableInTierException, InvalidParameterException, LimitExceededException, NotAuthorizedException, OperationNotEnabledException, ResourceNotFoundException, TooManyRequestsException, InternalErrorException. Every one of those outcomes is a terminated HTTP response; AWS always answers the call, either with the Restoration payload or with one of the modeled errors.
  Emulator: no response at all — the replay step records status None with detail "fixture budget 600s spent", so the request hangs past the recovery scenario's whole budget and the remaining steps of the flow never run.
  Why: any client driving a point-in-time-recovery flow blocks on a request that never completes; there is no status, no error code and no retry signal, so SDK timeouts/retries are the only exit and the cancel-then-restore sequence can never be exercised.
  Fix: the InitiatePointInTimeRecovery handler — it must terminate the request, returning Restoration on success or one of the modeled errors, instead of leaving the connection open.
  Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.
  Related open issues that describe a similar hang but do NOT carry this fixture/step as their replay key, so this cluster is still unowned: 20261216T205159Z-cognito-idp-initiatepointintimerecovery-hangs-and-listuserpoolclients-leaks-refused.md, 20261217T034759Z-cognito-idp-initiatepointintimerecovery-never-answers-the-request-hangs.md, 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md, 20261219T103405Z-cognito-idp-2-net-new-causes-updateprovisionedlimit-refuses.md and 20261219T182429Z-cognito-idp-initiatepointintimerecovery-never-answers-and-hangs-the.md.
  For cause 1, the nearest open issue is 20261210T025848Z-cognito-idp-not-found-refusals-use-the-wrong-error-code.md, which covers other not-found refusals but not ForgotPassword's client/username resolution.

## Evidence
Cause 1 — ForgotPassword, fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges step task#7 (status 400 both sides, body diverges):
  expected $.__type = 'ResourceNotFoundException'; actual 'InvalidParameterException'
  expected $.message = 'Username/client id combination not found.'; actual "1 validation error detected: Value '4fj2n8-p0xw6t3c' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+" (the quoted client id is this run's request value, not part of the requirement)
  expected $headers.x-amzn-errortype shaped-not-asserted; actual 'InvalidParameterException:'

Cause 2 — InitiatePointInTimeRecovery, fixture cognito-idp-point-in-time-recovery-cancel-then-restore step task#4:
  expected: a terminated HTTP response (200 with $.Restoration, or a modeled error)
  actual: status None — "fixture budget 600s spent"; no bytes of a response were returned.

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator (replay_wire_corpus).
2. Cause 1: replay fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges and stop at step task#7 — ForgotPassword against the pool with a ClientId that matches no app client in it (the fixture uses one containing a '-'). Observe HTTP 400 InvalidParameterException with the regex-constraint message instead of HTTP 400 ResourceNotFoundException 'Username/client id combination not found.'
3. Cause 2: replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore and stop at step task#4 — InitiatePointInTimeRecovery with a valid UserPoolId and RestoreTimestamp. Observe that the call never returns; the fixture's 600 s budget is consumed and no status is ever written.
