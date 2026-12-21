Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected cognito-identity__cognito-idp.id-token-from-an-app-client-the-identity-pool-does-not-list-rejected
Issue-Key: cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected|_code_and_message#18|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cognito-identity__cognito-idp.id-token-from-an-app-client-the-identity-pool-does-not-list-rejected|_refused#22|AssertionError|raise AssertionError(f"expected the call to be refused; it returned {out!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-identity__cognito-idp: GetId accepts logins it must refuse — a user-pool ACCESS token, and an ID token from an app client the identity pool does not list (2 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetId

## Description
Two net-new root causes in the validation of the Logins map of GetId for a cognito-idp provider.

Cause 1 of 2: an access token is accepted as a login.
AWS: the Logins value for a `cognito-idp.<region>.amazonaws.com/<poolId>` provider must be the pool's ID token. An ACCESS token presented there is refused (NotAuthorizedException, HTTP 400, naming the invalid login/token), and no identity is created.
Emulator: GetId answers 200 and mints an IdentityId (e.g. {'IdentityId': 'us-west-2:01440094-...'}) for an access token.
Why: a caller may obtain a federated identity — and from it credentials — with a token class AWS does not accept, so the emulator hides a client bug and the authorization difference between the two token classes disappears.
Fix: the GetId handler's login validation for cognito-idp providers — it must require token_use == 'id' and refuse otherwise.
Traces: cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected.

Cause 2 of 2: an ID token from an app client the identity pool does not list is accepted.
AWS: an identity pool's CognitoIdentityProviders entries name both the pool and the ClientId(s) admitted. An ID token minted by another app client of the same user pool is refused (NotAuthorizedException, HTTP 400) and no identity is created.
Emulator: GetId answers 200 and mints an IdentityId (e.g. {'IdentityId': 'us-west-2:ec3066df-...'}) for the unlisted client's ID token.
Why: the per-client restriction of an identity pool is unenforced, so any app client of the pool can federate — a client testing least-privilege wiring sees it pass when it would fail on AWS.
Fix: the GetId handler's provider match — it must compare the token's aud/client_id against the identity pool's configured ClientId list.
Traces: cognito-identity__cognito-idp.id-token-from-an-app-client-the-identity-pool-does-not-list-rejected.

## Evidence
Cause 1 — expected: the call is refused. Actual: {'IdentityId': 'us-west-2:01440094-8b56-4d01-9837-67264ab61372', 'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}.
Cause 2 — expected: the call is refused. Actual: {'IdentityId': 'us-west-2:ec3066df-d273-413a-adc5-6254d8eb8950', 'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}.

## Steps to Reproduce
1. Create a user pool with two app clients and an identity pool whose CognitoIdentityProviders names the pool and only the FIRST client. 2. Sign a user in on the first client. 3. Call GetId with Logins={'cognito-idp.<region>.amazonaws.com/<poolId>': <AccessToken>} — observe 200 with an IdentityId instead of a refusal. 4. Call GetId with the ID token minted by the SECOND (unlisted) client — observe 200 with an IdentityId instead of a refusal.
