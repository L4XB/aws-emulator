Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected cognito-idp.revoke-user-session-of-calling-token-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled|run#15|AssertionError|assert own == UNTRACKED, f"ListUserSessions on an untracked pool answered {own!r}"
Issue-Key: cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected|run#16|AssertionError|assert own == ("OperationNotEnabledException", "Session Tracking is not enabled for this pool"), (
Issue-Key: cognito-identity-provider|ListUserSessions|NotImplemented
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: ca4e20a7003e4d394a227c3be7b35507bf09a971

# Implement cognito-idp ListUserSessions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `ca4e20a7003e4d394a227c3be7b35507bf09a971`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListUserSessions

## Description
`ListUserSessions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/list_user_sessions.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `ListUserSessions` call, so each one unblocks only when `ListUserSessions` works: `cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled`, `cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected`, `cognito-idp.revoke-user-session-of-calling-token-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/list_user_sessions.rs`. Replaying the corpus, the emulator refused the `ListUserSessions` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cognito_idp_list_user_sessions_rejected_until_session_tracking_is_enabled.py", line 89, in run
    assert own == UNTRACKED, f"ListUserSessions on an untracked pool answered {own!r}"
           ^^^^^^^^^^^^^^^^
AssertionError: ListUserSessions on an untracked pool answered ('NotImplemented', 'operation ListUserSessions is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the cognito-idp emulator
Call ListUserSessions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
