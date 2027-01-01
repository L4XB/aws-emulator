Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso__sso-oidc.portal-refuses-application-access-token sso__sso-oidc.portal-logout-refuses-application-token-session-survives
Issue-Key: sso__sso-oidc.portal-refuses-application-access-token|_refusal#45|AssertionError|raise AssertionError(f"expected the portal to refuse the call, but it answered {sorted(result)!r}")
Issue-Key: sso__sso-oidc.portal-logout-refuses-application-token-session-survives|_refusal#41|AssertionError|raise AssertionError(f"expected the portal to refuse the call, but it answered {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Trace-Services: com.amazonaws.sso#SWBPortalService com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: db3807ec3bb3e53475b050bf86ccaf2817864f99

# sso__sso-oidc: the access portal accepts an application access token minted by CreateTokenWithIAM — Logout, ListAccounts, ListAccountRoles and GetRoleCredentials all succeed where AWS answers 401 UnauthorizedException

> _Note: this issue was identified against the code base at commit `db3807ec3bb3e53475b050bf86ccaf2817864f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccounts

## Description
Cause 1 of 1: the sso access-portal data plane does not distinguish a portal session token from an OIDC application access token, so it honours a bearer token that AWS refuses.
Failing checks: sso__sso-oidc.portal-refuses-application-access-token, sso__sso-oidc.portal-logout-refuses-application-token-session-survives

AWS: Smithy (sso / swbportalservice): Logout, ListAccounts, ListAccountRoles and GetRoleCredentials each take accessToken as the required, sensitive header member x-amz-sso_bearer_token, and each models UnauthorizedException with httpError 401. Recorded behavior only for the discrimination itself: an accessToken obtained from sso-oidc CreateTokenWithIAM (the jwt-bearer grant against an Identity Center application, and equally the access token its refresh_token grant renews) is NOT a portal session token — every portal operation above refuses it with HTTP 401, Error Code UnauthorizedException and Error Message "Session token not found or invalid". That message is wholly fixed text; it embeds no token, id or timestamp. Portal sessions are minted only by an interactive sign-in, so the refusal is about the token's provenance, not its validity or expiry.

Emulator: the portal accepts the application token outright. Logout(accessToken=<application token>) returns HTTP 200 with an empty body (the check saw only ['ResponseMetadata'] in the reply, i.e. no error at all). ListAccounts(accessToken=<application token>) returns HTTP 200 carrying accountList (the check saw ['ResponseMetadata', 'accountList']). The same acceptance is reached for ListAccountRoles and GetRoleCredentials, and for the access token the application's refresh_token grant renews. No 401 and no UnauthorizedException is produced on any of these paths.

Why: the portal's authorization boundary is absent. A caller holding only an application token — which any principal allowed to call sso-oauth:CreateTokenWithIAM on that application can mint, without ever signing in to the portal — is served the account assignment listing and can walk on to role credentials, so the emulator grants a strictly wider surface than AWS. Conversely a client that branches on 401 UnauthorizedException to drive its users through an interactive sign-in never takes that branch, and Logout's 200 falsely reports that a session was ended when none existed.

Fix: the sso portal handlers' bearer-token resolution (shared by Logout, ListAccounts, ListAccountRoles and GetRoleCredentials) and the state it reads — the x-amz-sso_bearer_token value must resolve only against portal session tokens, and a token that resolves to an sso-oidc application token (or to nothing) must be refused 401 UnauthorizedException "Session token not found or invalid" before any account/role state is read or any session is revoked.

Traces: sso__sso-oidc.portal-refuses-application-access-token (ListAccounts returned accountList; ListAccountRoles and GetRoleCredentials are asserted in the same loop, and the renewed token is re-asserted against ListAccounts), sso__sso-oidc.portal-logout-refuses-application-token-session-survives (Logout returned success for both the original and the renewed application token).

## Evidence
check sso__sso-oidc.portal-refuses-application-access-token — portal.list_accounts(accessToken=<accessToken from CreateTokenWithIAM jwt-bearer grant>):
  expected: ClientError with (401, 'UnauthorizedException', 'Session token not found or invalid')
  actual:   HTTP 200, reply keys ['ResponseMetadata', 'accountList']
  AssertionError: expected the portal to refuse the call, but it answered ['ResponseMetadata', 'accountList']
  (the same expectation applies to portal.list_account_roles(accessToken=..., accountId=...) and portal.get_role_credentials(accessToken=..., accountId=..., roleName=...) in the same loop, and to list_accounts with the access token renewed by the application's refresh_token grant)

check sso__sso-oidc.portal-logout-refuses-application-token-session-survives — portal.logout(accessToken=<same application access token>):
  expected: ClientError with (401, 'UnauthorizedException', 'Session token not found or invalid')
  actual:   HTTP 200, reply keys ['ResponseMetadata']
  AssertionError: expected the portal to refuse the call, but it answered ['ResponseMetadata']
  (the refreshed application token is asserted to be refused the same way)

Both checks reached this point having successfully created the Identity Center instance, its identity store, the Cognito user pool and user, the trusted token issuer, the custom application with jwt-bearer + refresh_token grants and the IAM authentication method, and having exchanged the Cognito ID token for an application access/refresh/ID token pair whose ID token 'sub' resolved to the identity-store user — so the divergence is isolated to the portal's acceptance of that token.

## Steps to Reproduce
1. sso-admin CreateInstance; wait for DescribeInstance to report ACTIVE and note its IdentityStoreId.
2. cognito-idp: create a user pool and an app client with ALLOW_ADMIN_USER_PASSWORD_AUTH and ALLOW_REFRESH_TOKEN_AUTH; admin_create_user + admin_set_user_password for a test login with a verified email.
3. identitystore CreateUser in the instance's store with the same email.
4. sso-admin CreateTrustedTokenIssuer (OIDC_JWT, IssuerUrl = https://cognito-idp.<region>.amazonaws.com/<poolId>, ClaimAttributePath email, IdentityStoreAttributePath emails.value).
5. sso-admin CreateApplication with the custom application provider; PutApplicationAssignmentConfiguration(AssignmentRequired=false); PutApplicationGrant for urn:ietf:params:oauth:grant-type:jwt-bearer (authorized issuer + audience = the app client id) and for refresh_token; PutApplicationAuthenticationMethod IAM allowing sso-oauth:CreateTokenWithIAM.
6. admin_initiate_auth ADMIN_USER_PASSWORD_AUTH to get the Cognito IdToken, then sso-oidc CreateTokenWithIAM(clientId=<application ARN>, grantType=urn:ietf:params:oauth:grant-type:jwt-bearer, assertion=<IdToken>) to obtain accessToken/refreshToken/idToken.
7. Call sso (portal) ListAccounts / ListAccountRoles / GetRoleCredentials and Logout with accessToken=<that application access token>.
8. Observe HTTP 200 (accountList served, Logout accepted) instead of 401 UnauthorizedException 'Session token not found or invalid'.
9. Renew with CreateTokenWithIAM(grantType='refresh_token', refreshToken=...) and repeat step 7 with the renewed accessToken — same acceptance.
