Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery amplifygen3__cognito-idp.provider-replacement-with-deleted-pool-issuer-rejected
Issue-Key: amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery|run#49|AssertionError|assert err["Message"] == (
Issue-Key: amplifygen3__cognito-idp.provider-replacement-with-deleted-pool-issuer-rejected|run#40|AssertionError|assert err["Message"] == (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: ca4e20a7003e4d394a227c3be7b35507bf09a971

# amplifygen3 identity-provider-config refusals use emulator-authored sentences: the missing-config not-found and the OIDC-discovery ValidationException messages

> _Note: this issue was identified against the code base at commit `ca4e20a7003e4d394a227c3be7b35507bf09a971`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIdentityProviderConfig

## Description
Two net-new causes on the amplifygen3 identity-provider-config surface. Both carry the correct HTTP status and error code; both carry a sentence AWS does not send.

Cause 1 of 2: GetIdentityProviderConfig's not-found refusal for an app with no identity provider configured uses emulator wording.
AWS: Smithy GetIdentityProviderConfig (GET /apps/{AppName}/identity-provider-config) models ResourceNotFoundException (client, httpError 404). After DeleteIdentityProviderConfig, reading the config back is refused with 404 ResourceNotFoundException and the message "No identity provider configured for app '<AppName>'. Call PutIdentityProviderConfig first." — fixed text apart from <AppName>, which is the app name taken verbatim from the request's AppName path label; the trailing remediation sentence is part of the fixed text.
Emulator: refuses with the right code but the message "Identity provider configuration not found in app '<AppName>'" — different wording and no remediation clause.
Why: a client branching on the refusal text (or surfacing it to an operator) cannot recognise the "never configured / already deleted" state and loses the instruction that names the operation to call, so a provisioning retry loop has nothing to key on.
Fix: GetIdentityProviderConfig's handler in the amplifygen3 service crate — emit AWS's not-found sentence for the no-provider-configured state.
Traces: amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery.

Cause 2 of 2: PutIdentityProviderConfig's OIDC-discovery failure uses emulator wording and describes a different remedy.
AWS: Smithy PutIdentityProviderConfig (PUT /apps/{AppName}/identity-provider-config, IdentityProviderConfig @required) models ValidationException (client, httpError 400). When the Oidc IssuerUrl does not serve its discovery document — here the issuer of a deleted Cognito user pool — the put is refused with 400 ValidationException and the message "OIDC discovery failed for issuer '<IssuerUrl>'. Ensure the issuer URL responds to .well-known/openid-configuration within 3 seconds." — fixed text apart from <IssuerUrl>, the issuer taken verbatim from the request's IdentityProviderConfig.Oidc.IssuerUrl; the discovery path and the 3-second bound are the rule AWS states, not per-run values.
Emulator: refuses 400 ValidationException with "Could not retrieve the OpenID Connect configuration from issuer '<IssuerUrl>'. Verify the issuer URL, or specify AuthorizationEndpoint and TokenEndpoint in the request." — a different sentence that offers a remedy (supplying the endpoints inline) in place of AWS's stated discovery requirement and timeout.
Why: the operator-facing diagnosis is wrong — a caller is told to hand-configure endpoints rather than to make the issuer's .well-known document reachable, and text-matching automation around provider replacement does not recognise the refusal.
Fix: PutIdentityProviderConfig's validation in the amplifygen3 service crate — emit AWS's discovery-failure sentence for an unresolvable issuer.
Traces: amplifygen3__cognito-idp.provider-replacement-with-deleted-pool-issuer-rejected.

Note: the open issue 20261217T133139Z-amplifygen3-app-and-environment-not-found-and-conflict.md covers app/environment not-found and conflict wording, and 20261219T133632Z-amplifygen3-getidentityproviderconfig-stub.md covers that operation as a scaffold stub; neither was reported as owning these checks and neither names the identity-provider-config refusal sentences above. Service note: the suite lists both checks under the combined heading `amplifygen3__cognito-idp`; the defective operations are amplifygen3's.

## Evidence
Replay of suite simparity-behavioral-aws-v1, service heading `### amplifygen3__cognito-idp`:
- [mismatch] amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery — code ResourceNotFoundException matched; AssertionError: deleted provider message was "Identity provider configuration not found in app '<app>'", expected "No identity provider configured for app '<app>'. Call PutIdentityProviderConfig first.".
- [mismatch] amplifygen3__cognito-idp.provider-replacement-with-deleted-pool-issuer-rejected — code ValidationException matched; AssertionError: refusal message was "Could not retrieve the OpenID Connect configuration from issuer '<issuer>'. Verify the issuer URL, or specify AuthorizationEndpoint and TokenEndpoint in the request.", expected "OIDC discovery failed for issuer '<issuer>'. Ensure the issuer URL responds to .well-known/openid-configuration within 3 seconds." (the app name and issuer URL in each recording are per-run generated values that fill the template, not part of it).
Smithy (amplifygen3): GetIdentityProviderConfig GET /apps/{AppName}/identity-provider-config, errors ResourceNotFoundException (404), ValidationException (400), AccessDeniedException (403), ThrottlingException (429); PutIdentityProviderConfig PUT /apps/{AppName}/identity-provider-config with IdentityProviderConfig @required, errors ValidationException (400), ConflictException (409), ResourceNotFoundException (404).

## Steps to Reproduce
1. Create an amplifygen3 app and PutIdentityProviderConfig an Oidc provider pointing at a live Cognito user pool issuer; wait for Status ACTIVE.
2. Cause 2: call PutIdentityProviderConfig again with IdentityProviderConfig.Oidc.IssuerUrl set to the issuer of a DELETED user pool (https://cognito-idp.<region>.amazonaws.com/<deleted-pool-id>). Expect 400 ValidationException with AWS's "OIDC discovery failed for issuer '<issuer>'. Ensure the issuer URL responds to .well-known/openid-configuration within 3 seconds."; the emulator returns its own sentence.
3. Cause 1: DeleteIdentityProviderConfig for the app, then GetIdentityProviderConfig. Expect 404 ResourceNotFoundException with "No identity provider configured for app '<AppName>'. Call PutIdentityProviderConfig first."; the emulator returns "Identity provider configuration not found in app '<AppName>'".
4. Re-replay both checks named in trace_ids.
