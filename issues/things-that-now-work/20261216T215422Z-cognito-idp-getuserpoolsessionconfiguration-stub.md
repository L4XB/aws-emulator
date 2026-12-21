Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-identity-provider|GetUserPoolSessionConfiguration|NotImplemented
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# Implement cognito-idp GetUserPoolSessionConfiguration: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUserPoolSessionConfiguration

## Description
`GetUserPoolSessionConfiguration` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/get_user_pool_session_configuration.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `GetUserPoolSessionConfiguration` call, so each one unblocks only when `GetUserPoolSessionConfiguration` works: `cognito-idp.list-user-sessions-rejected-until-session-tracking-is-enabled`, `cognito-idp.list-user-sessions-while-tracking-is-disabled-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/get_user_pool_session_configuration.rs`. Replaying the corpus, the emulator refused the `GetUserPoolSessionConfiguration` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the GetUserPoolSessionConfiguration operation: operation GetUserPoolSessionConfiguration is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the cognito-idp emulator
Call GetUserPoolSessionConfiguration and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
