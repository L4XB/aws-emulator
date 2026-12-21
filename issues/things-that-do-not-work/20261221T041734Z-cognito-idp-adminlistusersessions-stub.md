Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.session-cap-evicts-session-refresh-rejected cognito-idp.session-limit-evicts-least-recently-used-token-session
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-identity-provider|AdminListUserSessions|NotImplemented
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: ca4e20a7003e4d394a227c3be7b35507bf09a971

# Implement cognito-idp AdminListUserSessions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `ca4e20a7003e4d394a227c3be7b35507bf09a971`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminListUserSessions

## Description
`AdminListUserSessions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/admin_list_user_sessions.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `AdminListUserSessions` call, so each one unblocks only when `AdminListUserSessions` works: `cognito-idp.session-cap-evicts-session-refresh-rejected`, `cognito-idp.session-limit-evicts-least-recently-used-token-session`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/admin_list_user_sessions.rs`. Replaying the corpus, the emulator refused the `AdminListUserSessions` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the AdminListUserSessions operation: operation AdminListUserSessions is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the cognito-idp emulator
Call AdminListUserSessions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
