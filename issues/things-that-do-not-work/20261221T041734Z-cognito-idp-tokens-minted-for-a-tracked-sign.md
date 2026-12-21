Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-list-user-sessions-names-each-sign-in-by-its-sid-claim cognito-idp.admin-revoke-user-session-ends-only-that-session cognito-idp.admin-revoke-user-session-ends-only-the-targeted-session cognito-idp.admin-revoke-user-session-of-another-users-session-rejected cognito-idp.admin-revoked-session-tokens-rejected-while-its-sibling-session-refreshes cognito-idp.global-sign-out-ends-every-tracked-token-session cognito-idp.max-sessions-per-user-evicts-the-least-recently-used-session cognito-idp.revoke-user-session-by-id-ends-only-that-token-session cognito-idp.revoke-user-session-of-the-calling-session-rejected cognito-idp.revoke-user-session-of-the-calling-token-rejected cognito-idp.token-session-cap-evicts-the-least-recently-used-session cognito-idp.token-session-cap-evicts-the-least-recently-used-session-on-sign-in
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-list-user-sessions-names-each-sign-in-by-its-sid-claim|run#17|AssertionError|assert sid_a and sid_b and sid_a != sid_b, (
Issue-Key: cognito-idp.admin-revoke-user-session-ends-only-that-session|run#15|AssertionError|assert SESSION_ID.match(sid_a) and SESSION_ID.match(sid_b), (
Issue-Key: cognito-idp.admin-revoke-user-session-ends-only-the-targeted-session|run#12|AssertionError|assert TOKEN_SID.fullmatch(keep_sid) and TOKEN_SID.fullmatch(target_sid), (
Issue-Key: cognito-idp.admin-revoke-user-session-of-another-users-session-rejected|run#15|AssertionError|assert TKN.match(target) and TKN.match(other_sid), (
Issue-Key: cognito-idp.admin-revoked-session-tokens-rejected-while-its-sibling-session-refreshes|_sid#12|KeyError|return json.loads(base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4)))["sid"]
Issue-Key: cognito-idp.global-sign-out-ends-every-tracked-token-session|run#14|AssertionError|assert len(sids) == 2 and all(TOKEN_SID.fullmatch(s) for s in sids), (
Issue-Key: cognito-idp.max-sessions-per-user-evicts-the-least-recently-used-session|_session_of#15|AssertionError|assert SID.match(sid), f"the {which} access token's sid claim is {len(sid)} chars, not tkn + 25"
Issue-Key: cognito-idp.revoke-user-session-by-id-ends-only-that-token-session|run#23|AssertionError|assert isinstance(sid_first, str) and _SESSION_ID.match(sid_first), (
Issue-Key: cognito-idp.revoke-user-session-of-the-calling-session-rejected|run#13|AssertionError|assert TOKEN_SESSION.match(mine) and TOKEN_SESSION.match(other) and mine != other, (
Issue-Key: cognito-idp.revoke-user-session-of-the-calling-token-rejected|run#19|AssertionError|assert isinstance(value, str) and _SID.match(value), (
Issue-Key: cognito-idp.token-session-cap-evicts-the-least-recently-used-session|run#17|AssertionError|assert SID_FORM.match(sid), f"a tracked sign-in carries sid {sid!r}, not a token session id"
Issue-Key: cognito-idp.token-session-cap-evicts-the-least-recently-used-session-on-sign-in|_session_of#12|KeyError|return json.loads(base64.urlsafe_b64decode(body + "=" * (-len(body) % 4)))["sid"]
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: ca4e20a7003e4d394a227c3be7b35507bf09a971

# cognito-idp: tokens minted for a tracked sign-in carry no sid claim, so no token session id exists for the session surface

> _Note: this issue was identified against the code base at commit `ca4e20a7003e4d394a227c3be7b35507bf09a971`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
One root cause, grounded in 12 failing behavioral checks of the session-management/user-sessions groups.

Cause 1 of 1: the access token (and ID token) a sign-in returns carries no `sid` claim, so a client can never learn the token session id of the session it just opened.

AWS: a sign-in on a user pool with user session tracking enabled opens a token session and stamps its identifier into the issued tokens as the JWT `sid` claim. The identifier's form is the one the Smithy model fixes for every session-id member of this service: cognito-idp `SessionIdType` — string, @length min 28 / max 28, @pattern `^(tkn|sso)[a-z0-9]{25}$` — the exact shape taken by AdminRevokeUserSession.SessionId (@required), RevokeUserSession.SessionId (@required) and reported back in AdminListUserSessions/ListUserSessions Sessions (SessionsListType of SessionDescriptionType). A token-session sign-in therefore yields a `tkn`-prefixed 28-character id, and two concurrent sign-ins yield two distinct ones. Beyond the model this is recorded behavior only for the claim name: the recordings read `sid` out of the unverified JWT payload of the AccessToken returned by InitiateAuth/AdminInitiateAuth and expect a value matching that pattern.

Emulator: the JWT payload of the returned AccessToken has no `sid` member at all. Decoding it yields `KeyError: 'sid'` (checks admin-revoked-session-tokens-rejected-while-its-sibling-session-refreshes, token-session-cap-evicts-the-least-recently-used-session-on-sign-in) or, where the check defaults the missing claim, an empty/None value — reported as "sid claims were 0 and 0 chars, not tkn + 25", "a tracked sign-in carries sid '', not a token session id", "first access token's sid claim has an unexpected shape: None", and "two sign-ins carried sid claims of shapes False/False, equal=True" (two sign-ins are therefore also indistinguishable, since both resolve to the same empty value).

Why: the whole user-session surface is keyed on that id. Without a `sid` claim a client cannot name a session to AdminRevokeUserSession/RevokeUserSession (whose SessionId is @required and @pattern-constrained), cannot tell its own session from another's when deciding whether a revoke is allowed, cannot correlate a sign-in with the entries AdminListUserSessions/ListUserSessions report, and cannot observe LRU eviction when a pool's session cap is reached. Every targeted sign-out, "sign out my other devices" flow and session inventory built on Cognito session tracking is unimplementable against this emulator, even though the revoke/list operations themselves accept calls.

Fix: the cognito-idp token minting path — the issuer that builds access/ID token claims for InitiateAuth, AdminInitiateAuth and the challenge-completing RespondToAuthChallenge/AdminRespondToAuthChallenge responses — must allocate a token session in state at sign-in and stamp its id into the `sid` claim, generating ids that satisfy SessionIdType (`tkn` + 25 lowercase alphanumerics, 28 chars total), unique per sign-in, and must carry the same id through a refresh of that session.

Note: the open issues 20261216T191428Z-cognito-idp-admin-and-self-service-session-state.md and 20261216T191428Z-cognito-idp-user-pool-domain-managed-login-and.md touch session state and session tracking but neither covers the missing `sid` claim; neither was reported as owning any of these checks. The unimplemented-stub issues filed for ListUserSessions and AdminListUserSessions cover those operations, not the claim — all 12 checks here fail before any list call, on the token the sign-in returned.

Traces: the 12 failing checks listed in trace_ids.

## Evidence
Replay of suite simparity-behavioral-aws-v1, service heading `### cognito-idp`:
- [error] cognito-idp.admin-revoked-session-tokens-rejected-while-its-sibling-session-refreshes — `json.loads(...)["sid"]` on the AccessToken payload raises `KeyError: 'sid'`.
- [error] cognito-idp.token-session-cap-evicts-the-least-recently-used-session-on-sign-in — same `KeyError: 'sid'` on the AccessToken payload.
- [mismatch] cognito-idp.admin-revoke-user-session-ends-only-that-session — AssertionError: "access-token sid claims have shapes 0/0 chars, not tkn + 25".
- [mismatch] cognito-idp.admin-revoke-user-session-of-another-users-session-rejected — AssertionError: "sid claims were 0 and 0 chars, not tkn + 25".
- [mismatch] cognito-idp.revoke-user-session-of-the-calling-session-rejected — AssertionError: "sid claims were 0 and 0 chars, distinct=False".
- [mismatch] cognito-idp.admin-revoke-user-session-ends-only-the-targeted-session — AssertionError: "tracked sign-ins did not carry tkn-form token session ids".
- [mismatch] cognito-idp.global-sign-out-ends-every-tracked-token-session — AssertionError: "sign-ins on two app clients did not open two token sessions with tkn-form ids".
- [mismatch] cognito-idp.max-sessions-per-user-evicts-the-least-recently-used-session — AssertionError: "the first sign-in access token's sid claim is 0 chars, not tkn + 25".
- [mismatch] cognito-idp.token-session-cap-evicts-the-least-recently-used-session — AssertionError: "a tracked sign-in carries sid '', not a token session id".
- [mismatch] cognito-idp.revoke-user-session-by-id-ends-only-that-token-session — AssertionError: "first access token's sid claim has an unexpected shape: None".
- [mismatch] cognito-idp.revoke-user-session-of-the-calling-token-rejected — AssertionError: "caller access token's sid claim has an unexpected shape: None".
- [mismatch] cognito-idp.admin-list-user-sessions-names-each-sign-in-by-its-sid-claim — AssertionError: "two sign-ins carried sid claims of shapes False/False, equal=True".
Expected shape (every check): `^(tkn|sso)[a-z0-9]{25}$`, i.e. a 28-character token session id, distinct per sign-in. Actual: claim absent from the JWT payload.
Smithy (cognito-idp): SessionIdType @length 28/28 @pattern ^(tkn|sso)[a-z0-9]{25}$; AdminRevokeUserSession.SessionId @required (errors InvalidParameterException 400, NotAuthorizedException 403, OperationNotEnabledException 400, ResourceNotFoundException 404, UserNotFoundException 404); RevokeUserSession.SessionId @required; AdminListUserSessions/ListUserSessions output Sessions: SessionsListType (@length 0..125).

## Steps to Reproduce
1. Create a user pool with user session tracking enabled and an app client permitting a password sign-in flow; create and confirm a user.
2. Sign in twice (InitiateAuth or AdminInitiateAuth) to open two token sessions.
3. Base64url-decode the payload segment of each returned AccessToken (no signature verification needed) and read the `sid` claim: AWS returns a 28-character id matching ^(tkn|sso)[a-z0-9]{25}$, distinct for the two sign-ins; the emulator's payload has no `sid` member.
4. Re-replay the 12 checks in trace_ids — each asserts on that claim before exercising revoke/list/eviction behaviour.
