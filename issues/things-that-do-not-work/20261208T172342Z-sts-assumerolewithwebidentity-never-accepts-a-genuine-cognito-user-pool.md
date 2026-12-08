Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-with-web-identity-expired-token-rejected
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-with-web-identity-expired-token-rejected|_retry_until_success#25|Timeout|time.sleep(interval_s)
Issue-Commit: d016baf6a4e2e8934b70d7ae325406b5c154122d

# AssumeRoleWithWebIdentity never accepts a genuine Cognito user-pool ID token: the positive control is refused for the whole retry window

> _Note: this issue was identified against the code base at commit `d016baf6a4e2e8934b70d7ae325406b5c154122d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRoleWithWebIdentity

## Description
Cause 1 of 1: `AssumeRoleWithWebIdentity` refuses an UNTAMPERED OpenID Connect ID token that an Amazon Cognito user pool served by this same emulator issued, even when the account has registered an IAM OpenID Connect provider for that token's issuer and the target role's trust policy admits that `Federated` principal for `sts:AssumeRoleWithWebIdentity` under a matching `<issuer-host>[:<port>]/<path>:aud` condition. Failing check: sts.assume-role-with-web-identity-expired-token-rejected.

AWS: `AssumeRoleWithWebIdentity` is the anonymous token-exchange operation (Smithy: AssumeRoleWithWebIdentity, `auth: []` + `optionalAuth`; required members `RoleArn` (arnType, length 20..2048) and `WebIdentityToken` (clientTokenType, length 4..20000, sensitive)). For a token whose `iss` is a registered OIDC provider of the account, whose signature verifies against the key set that issuer publishes, whose `aud` satisfies the trust policy's condition and which has not expired, AWS SERVES the exchange: HTTP 200 with `Credentials`, `AssumedRoleUser` (an `arn:aws:sts::<account>:assumed-role/<role-name>/<session-name>` ARN), `SubjectFromWebIdentityToken`, `Provider` and `Audience`. Only a token AWS cannot validate is refused, and the modelled refusals are narrow: `InvalidIdentityToken` / HTTP 400 ("The web identity token that was passed could not be validated by Amazon Web Services. Get a new identity token from the identity provider and then retry the request."), `ExpiredTokenException` / HTTP 400, `IDPCommunicationError` / HTTP 400, `IDPRejectedClaim` / HTTP 403. A freshly minted, correctly signed pool ID token is none of those classes.

Emulator: the exchange of the genuine token is never served. The check obtains an ID token from `AdminInitiateAuth` on an emulator-served user pool, registers the pool's issuer URL as an IAM OIDC provider with the pool client in `ClientIDList`, creates a role trusting that `Federated` principal with `StringEquals` on `<issuer-host>[:<port>]/<pool-id>:aud`, and then calls `AssumeRoleWithWebIdentity` in a retry loop that tolerates OIDC-trust propagation for up to 90s at 5s intervals. Every attempt is refused for the entire window the harness allows, so the check never reaches its negative assertion and is reported as `Check timed out after 60.0s`. Because the positive control is the first assertion, no successful exchange is observable at all; the refusal class the emulator returns is whatever `crate::state::web_identity::resolve` reports and `refuse_token` maps (all non-expiry classes collapse to `InvalidIdentityToken` / HTTP 400).

Hypothesis (not stated by the model or by the recording): the token's `iss` claim as the emulated Cognito user pool writes it does not compare equal to the issuer the IAM OpenID Connect provider was registered under, so provider resolution fails and verification never reaches the pool's in-process key set; the same mismatch would also make the trust policy's `Federated` principal and its `:aud` condition key (both spelled from `crate::state::web_identity_provider_name`, the scheme-dropped `<host>[:<port>]/<path>`) fail to match. This is a hypothesis about WHICH step refuses; the divergence itself is that a genuine token is refused rather than exchanged.

Why: web-identity federation is unusable end to end. A client that authenticates a user against a Cognito user pool and exchanges the resulting ID token for role credentials — the standard mobile/web federation flow, and the only way `AssumeRoleWithWebIdentity` is reached without long-lived credentials — gets a `400 InvalidIdentityToken` for a token that is valid, so it can obtain no session at all. Worse, a client cannot distinguish a genuinely bad token from this: the emulator answers the valid and the tampered token with the same code, so any negative test that asserts tampering is rejected passes vacuously while the positive path is broken.

Fix: the web-identity verification and issuer resolution in the STS service's state — `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/state/web_identity` (`resolve`, the provider lookup keyed by the token's issuer, and the signature check against an in-process Cognito user pool's key set) together with the issuer spelling in `crate::state::web_identity_provider_name` used by the trust-policy principal and condition keys; the handler `src/ops/assume_role_with_web_identity.rs` only maps the class onto the modelled error and needs no change if resolution accepts the token. The issuer the emulated Cognito user pool stamps into `iss` and the issuer an IAM OIDC provider is registered and keyed under must be the same value for a pool this emulator serves.

Traces: sts.assume-role-with-web-identity-expired-token-rejected (the timeout is the consequence of the positive control never being accepted, not a runner defect: the refusal comes from the emulator on every attempt).

## Evidence
Expected (AWS): the first, untampered `AssumeRoleWithWebIdentity` call succeeds — HTTP 200, `AssumedRoleUser.Arn` of the form `arn:aws:sts::<account>:assumed-role/<role-name>/<role-session-name>` (the check only asserts the `arn:aws:sts::` prefix), plus `Credentials`, `SubjectFromWebIdentityToken`, `Provider` and `Audience`. Only the token with one signature byte flipped is refused, with code `InvalidIdentityToken` and message "The web identity token provided could not be validated. See the AssumeRoleWithWebIdentity documentation for requirements." (fixed text in full; no variable parts).

Actual (emulator): the untampered token is refused on every attempt of a 90s/5s retry loop, so no exchange is ever served and the check ends as `Error: Check timed out after 60.0s`. No `AssumedRoleUser` is ever returned for a valid token. Since all non-expiry classes in `refuse_token` collapse to `InvalidIdentityTokenException` / HTTP 400, the valid token is answered with the refusal reserved for an unvalidatable one.

## Steps to Reproduce
1. `cognito-idp CreateUserPool`, then `CreateUserPoolClient` (GenerateSecret=false, ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]).
2. `AdminCreateUser` + `AdminSetUserPassword` (Permanent=true), then `AdminInitiateAuth` with AuthFlow=ADMIN_USER_PASSWORD_AUTH and keep `AuthenticationResult.IdToken`.
3. `iam CreateOpenIDConnectProvider` with Url = the pool's issuer URL (`<cognito-idp endpoint>/<pool-id>`) and ClientIDList = [client id].
4. `iam CreateRole` with a trust policy: Effect Allow, Principal.Federated = the OIDC provider ARN, Action `sts:AssumeRoleWithWebIdentity`, Condition StringEquals on `<issuer without scheme>:aud` = the client id.
5. Call `sts AssumeRoleWithWebIdentity` with that role ARN, RoleSessionName="cognito-session" and the UNMODIFIED IdToken, retrying for up to 90s to allow for trust propagation.
   Expected: a 200 with an `arn:aws:sts::...:assumed-role/...` AssumedRoleUser ARN. Observed: refused on every attempt for the whole window.
6. Only then flip the last byte of the token's signature segment and call again; expected `InvalidIdentityToken` with the "could not be validated" message. Step 5 never completes, so this assertion is unreachable.
