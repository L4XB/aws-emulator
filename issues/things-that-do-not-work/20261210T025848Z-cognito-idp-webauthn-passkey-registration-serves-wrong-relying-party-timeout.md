Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-passkey-registration-list-and-removal
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-passkey-registration-list-and-removal passkey-registration-options-after-relying-party-set start-webauthn-registration-access-token-pattern
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|StartWebAuthnRegistration|2xx->2xx|$.CredentialCreationOptions.rp.name
Issue-Key: cognito-idp|StartWebAuthnRegistration|2xx->2xx|$.CredentialCreationOptions.timeout
Issue-Key: cognito-idp|ListWebAuthnCredentials|2xx->2xx|$.Credentials[*].FriendlyCredentialName
Issue-Key: cognito-idp|CompleteWebAuthnRegistration|2xx->4xx|$
Issue-Key: cognito-idp|CompleteWebAuthnRegistration|2xx->4xx|status
Issue-Key: cognito-idp|StartWebAuthnRegistration|4xx->4xx|$.message
Issue-Key: cognito-idp|SetUserPoolMfaConfig|2xx->2xx|$.WebAuthnConfiguration.FactorConfiguration
Issue-Key: cognito-idp|GetUserPoolMfaConfig|2xx->2xx|$.WebAuthnConfiguration.FactorConfiguration
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# WebAuthn passkey registration serves wrong relying-party, timeout and challenge state

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartWebAuthnRegistration

## Description
SHARED FAULT (6 causes). The emulator's passkey/WebAuthn surface mis-models the relying party: it uses the user POOL NAME where AWS uses the pool's authentication DOMAIN, drops the WebAuthn factor configuration from the pool's MFA config, serves the wrong challenge timeout, and does not keep a registration challenge alive long enough for the matching CompleteWebAuthnRegistration call to find it.

Cause 1 of 6: StartWebAuthnRegistration returns the wrong rp.name and timeout. AWS: Smithy StartWebAuthnRegistration output CredentialCreationOptions is a @document (recorded behavior governs its contents); WebAuthnConfigurationType.RelyingPartyId is documented as "the authentication domain, typically your user pool domain, that passkey providers must use as a relying party (RP)". Recorded response: CredentialCreationOptions.rp.name is the pool's auth domain, i.e. <domain-prefix>.auth.<region>.amazoncognito.com, and CredentialCreationOptions.timeout is 60000. Emulator: rp.name is the user pool's PoolName and timeout is 300000. The requirement is the derivation (rp.name = the pool's configured relying-party id / auth domain; timeout = 60000), not the recording's specific host. Traces: cognito-idp-passkey-registration-list-and-removal#task#12, passkey-registration-options-after-relying-party-set#task#9, start-webauthn-registration-access-token-pattern#task#11.

Cause 2 of 6: ListWebAuthnCredentials fills FriendlyCredentialName with the relying-party id. AWS: Smithy WebAuthnCredentialDescription.FriendlyCredentialName is "an automatically-generated friendly name for the passkey credential", and RelyingPartyId is a separate required member. Recorded response: FriendlyCredentialName is the generated human label for the authenticator class - 'Device-bound Passkey' for a platform/device-bound credential. Emulator: FriendlyCredentialName repeats the relying-party domain instead. Traces: cognito-idp-passkey-registration-list-and-removal#task#15, #task#17.

Cause 3 of 6: CompleteWebAuthnRegistration refuses a challenge it just issued. AWS: Smithy CompleteWebAuthnRegistration output is an empty structure; WebAuthnChallengeNotFoundException is modelled for a challenge that does not exist or has expired. Recorded response: 200 with an empty body for a credential completing the challenge from the immediately preceding StartWebAuthnRegistration. Emulator: 400 __type 'WebAuthnChallengeNotFoundException', message 'The challenge does not exist or has expired' - the challenge the emulator issued is not retrievable by the completing call, so no second passkey can ever be registered in a session. Traces: cognito-idp-passkey-registration-list-and-removal#task#16.

Cause 4 of 6: StartWebAuthnRegistration's unconfigured-relying-party refusal has the wrong message. AWS: Smithy models WebAuthnConfigurationMissingException (400) for this operation. Recorded response: 400 with the fixed text 'No relying party Id or domain configured for the user pool.' (no variable part). Emulator: 400 with 'This user pool does not have a relying party ID or a user pool domain configured.' Traces: passkey-registration-options-after-relying-party-set#task#6, start-webauthn-registration-access-token-pattern#task#8.

Cause 5 of 6: SetUserPoolMfaConfig drops WebAuthnConfiguration.FactorConfiguration from its response. AWS: Smithy WebAuthnConfigurationType.FactorConfiguration -> WebAuthnFactorConfigurationType enum (SINGLE_FACTOR | MULTI_FACTOR_WITH_USER_VERIFICATION), documented as "when set to SINGLE_FACTOR or not set, passkeys are a single authentication factor". Recorded response: the member is echoed back with the value the request set ('SINGLE_FACTOR'). Emulator: the member is absent from the response. Traces: passkey-registration-options-after-relying-party-set#task#7.

Cause 6 of 6: GetUserPoolMfaConfig likewise omits WebAuthnConfiguration.FactorConfiguration. Recorded response: the stored value is returned; emulator returns the WebAuthnConfiguration structure without FactorConfiguration, so the setting does not survive a write/read round trip. Traces: passkey-registration-options-after-relying-party-set#task#8.

Why: a browser/SDK client hands CredentialCreationOptions straight to navigator.credentials.create(). An rp.name that is the pool name rather than the auth domain shows the wrong origin to the user and, with a mismatched relying party, gets the credential rejected by the authenticator; a 300000ms timeout changes the UX contract. Cause 3 makes passkey enrollment unusable past the first credential. Causes 5 and 6 make a client believe passkey MFA was never configured, so it re-writes or disables the setting it just set. Cause 2 puts a domain string in a UI label field. Cause 4 breaks assertions on AWS's exact refusal text.

Fix: the WebAuthn/passkey state and the StartWebAuthnRegistration, CompleteWebAuthnRegistration and ListWebAuthnCredentials handlers (derive rp.name from the pool's relying-party id / auth domain, emit timeout 60000, persist the issued challenge under the key the completing call looks it up by, and generate FriendlyCredentialName from the authenticator attachment); and SetUserPoolMfaConfig / GetUserPoolMfaConfig serialization plus the pool-MFA state for FactorConfiguration round-tripping.

Traces: see each cause; representative cognito-idp-passkey-registration-list-and-removal#task#12.

## Evidence
Representative (StartWebAuthnRegistration, cognito-idp-passkey-registration-list-and-removal#task#12):
Expected: $.CredentialCreationOptions.rp.name = the pool's auth domain (recording: 'sim2real-probe-cip-pk-f82ddf76.auth.us-west-2.amazoncognito.com'); $.CredentialCreationOptions.timeout = 60000.
Actual:   $.CredentialCreationOptions.rp.name = the pool name ('sim2real-probe-cip-pk-pool-cc38c8fa'); $.CredentialCreationOptions.timeout = 300000.

- ListWebAuthnCredentials: expected $.Credentials[0].FriendlyCredentialName = 'Device-bound Passkey'; actual = the relying-party domain.
- CompleteWebAuthnRegistration: expected 200 {}; actual 400 {'__type': 'WebAuthnChallengeNotFoundException', 'message': 'The challenge does not exist or has expired'}.
- StartWebAuthnRegistration (no RP configured): expected 'No relying party Id or domain configured for the user pool.'; actual 'This user pool does not have a relying party ID or a user pool domain configured.'
- SetUserPoolMfaConfig / GetUserPoolMfaConfig: expected $.WebAuthnConfiguration.FactorConfiguration = 'SINGLE_FACTOR'; actual member missing.

The domain and pool names above are the recordings' generated values; the requirement is that rp.name be the pool's configured relying-party domain and that FactorConfiguration round-trip.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus.
2. Representative: fixture cognito-idp-passkey-registration-list-and-removal, step task#12 - create a pool with a domain, sign a user in, call StartWebAuthnRegistration; inspect CredentialCreationOptions.rp.name and .timeout.
3. Same fixture, task#16: complete the challenge issued by the preceding StartWebAuthnRegistration; observe WebAuthnChallengeNotFoundException instead of 200 {}.
4. Same fixture, task#15: ListWebAuthnCredentials and inspect FriendlyCredentialName.
5. Fixture passkey-registration-options-after-relying-party-set: task#6 (refusal text with no RP configured), task#7 (SetUserPoolMfaConfig echo), task#8 (GetUserPoolMfaConfig read-back of WebAuthnConfiguration.FactorConfiguration).
6. Re-replay all 6 bindings after the fix.
