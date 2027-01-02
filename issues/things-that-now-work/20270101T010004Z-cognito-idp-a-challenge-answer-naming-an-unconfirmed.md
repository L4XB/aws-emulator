Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-select-challenge-answer-naming-unconfirmed-user-rejected
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-select-challenge-answer-naming-unconfirmed-user-rejected cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-requires-domain cognito-idp-ui-customization-round-trip
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|4xx->4xx|$.__type
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: a536f86d47b5d186e376bd5f4ee07a46ee05d9ff

# cognito-idp: a challenge answer naming an unconfirmed user is refused as an invalid session, and hosted-UI CSSUrl is announced on the emulator's own listener (3 causes)

> _Note: this issue was identified against the code base at commit `a536f86d47b5d186e376bd5f4ee07a46ee05d9ff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminRespondToAuthChallenge

## Description
Three net-new root causes in the cognito-idp wire surface, each grounded in a divergence cluster of this replay that no open issue owns. They are numbered; ALL THREE must be closed before this issue is submitted, and each names its own fixture and step.

Cause 1 of 3: AdminRespondToAuthChallenge refuses a challenge answer that names an UNCONFIRMED user with NotAuthorizedException / 'Invalid session for the user.' instead of UserNotConfirmedException / 'User is not confirmed.'
AWS: Smithy models UserNotConfirmedException on AdminRespondToAuthChallenge (errorKind client, httpError 400; doc: 'This exception is thrown when a user isn't confirmed successfully'), alongside NotAuthorizedException (client, httpError 403). When the answer presented to AdminRespondToAuthChallenge names a user whose status is UNCONFIRMED, the user-state check precedes the session/credential check: the call is refused with HTTP 400, error code UserNotConfirmedException and the message 'User is not confirmed.' — that message is entirely fixed text, it has no variable part. The x-amzn-errortype header names the same error code.
Emulator: the same call answers HTTP 400 with __type 'NotAuthorizedException', message 'Invalid session for the user.' and x-amzn-errortype 'NotAuthorizedException:'. The refusal happens, but it is attributed to the session rather than to the user's confirmation status, and the error code returned is one the model types as HTTP 403 while the response carries 400.
Why: UserNotConfirmedException is the one error a client branches on to recover — it triggers ResendConfirmationCode/ConfirmSignUp and tells the end user to finish confirming their address. A client that receives NotAuthorizedException 'Invalid session for the user.' instead restarts the whole sign-in (or reports a credential failure) and the user can never get out of the unconfirmed state. SDK error-type dispatch also sees the wrong exception class, so typed catch blocks for UserNotConfirmedException never fire.
Fix: the user-state precondition in the AdminRespondToAuthChallenge handler — the user named by the answer (ChallengeResponses USERNAME / the user the session names) must be looked up and its UNCONFIRMED status must be reported as UserNotConfirmedException before the session-validity branch is reached.
Traces: cognito-idp-select-challenge-answer-naming-unconfirmed-user-rejected, steps task#7, task#9 and task#12 (one cluster, representative task#7).

Cause 2 of 3: SetUICustomization echoes a CSSUrl built from the emulator's own loopback listener address instead of a host that serves the hosted-UI CSS asset.
AWS: recorded behavior only — the Smithy model's UICustomizationType declares UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate and CreationDate, and no CSSUrl member at all, so the model states nothing about this field; the recording shows AWS returning UICustomization.CSSUrl on SetUICustomization. The recorded value is an https URL whose authority is the Cognito-managed asset-distribution host (a *.cloudfront.net domain) and whose path is /<userPoolId>/<clientId or ALL>/<cssVersion>/assets/CSS/custom-css.css. The distribution hostname and the CSS version segment are per-environment values, NOT requirements; the requirement is that the announced authority is a host that actually serves that CSS asset, so that a GET of CSSUrl returns the customization's stylesheet.
Emulator: the path structure is correct, but the authority is 'https://127.0.0.1:<port>' — the emulator's own loopback address on a port that is not the data listener it is reached on (this run's health/data listener is :42073, while the announced ports were :44181 and :36735 in two different responses of the SAME replay), so the URL is neither a Cognito-style asset host nor a stable address of this emulator. The comparator classifies it resource_not_identified rather than a value difference for exactly that reason.
Why: the hosted UI (and any console or tooling that renders it) fetches CSSUrl to load the customization. An announced authority the emulator does not serve means that fetch fails outright, so the customization that was just stored can never be retrieved by the URL the API handed back, and a client that stores or proxies the URL stores an unreachable one. A port that differs between two responses of one run additionally makes the URL unusable even as a local address.
Fix: the UI-customization URL builder used by the SetUICustomization serializer/handler — CSSUrl must be composed from the emulator's externally announced endpoint for hosted-UI assets (the address the emulator is actually reached on, consistently across responses), not from an ad-hoc per-response loopback host:port.
Traces: cognito-idp-ui-customization-crud step task#4 (representative), with cognito-idp-ui-customization-global-and-client task#4 and task#6, cognito-idp-ui-customization-lifecycle task#5 and task#7, cognito-idp-ui-customization-requires-domain task#6 and cognito-idp-ui-customization-round-trip task#5 in the same cluster.

Cause 3 of 3: GetUICustomization returns the same locally-built CSSUrl on the read path.
AWS: recorded behavior only, as in cause 2 — GetUICustomization returns UICustomization.CSSUrl (a field the Smithy UICustomizationType does not model) pointing at the Cognito-managed asset host, path /<userPoolId>/<clientId or ALL>/<cssVersion>/assets/CSS/custom-css.css, and the URL must resolve to the stored stylesheet.
Emulator: the read path returns 'https://127.0.0.1:<port>/<userPoolId>/ALL/<version>/assets/CSS/custom-css.css' — the emulator's loopback listener address again. Filed as a separate cause because it is a separate operation and a separate divergence cluster: a fix to the write path alone leaves the read path diverging, and this fixture step must be replayed to confirm the fix.
Why: every client that reads a pool's UI customization back (console, IaC drift detection, a hosted-UI renderer) gets a CSS link it cannot fetch, so a pool that has a customization stored behaves as if it has none.
Fix: the same UI-customization URL builder, shared with the GetUICustomization handler/serializer, so both the write echo and the read path announce one externally reachable asset endpoint.
Traces: cognito-idp-ui-customization-lifecycle step task#6 (representative), with cognito-idp-ui-customization-lifecycle task#8 and cognito-idp-ui-customization-requires-domain task#7 in the same cluster.

Related open issues that do NOT cover these: 20261231T201130Z-cognito-idp-a-challenge-session-is-accepted-through.md covers session binding across app clients and single-use sessions (the opposite direction of cause 1 — there the session check is too weak; here a session refusal masks a user-state refusal), and 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md covers the hosted-UI/OAuth2 DOMAIN being announced on a host the emulator does not serve, not the UICustomization CSSUrl field.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (443 fixtures, 4095 steps, 26 diverged; emulator_up true, /__admin/health 200, data listener :42073).

Cause 1 — fixture cognito-idp-select-challenge-answer-naming-unconfirmed-user-rejected, step task#4 family (task#7 representative; task#9, task#12 in cluster), operation AdminRespondToAuthChallenge, status 400 expected and 400 actual:
  $.__type: expected 'UserNotConfirmedException', got 'NotAuthorizedException'
  $.message: expected 'User is not confirmed.', got 'Invalid session for the user.'
  $headers.x-amzn-errortype: expected the shaped error type, got 'NotAuthorizedException:'
Fixed text of the required message: 'User is not confirmed.' in full — no request- or state-derived part.

Cause 2 — fixture cognito-idp-ui-customization-crud, step task#4, operation SetUICustomization, status 200 expected and 200 actual:
  $.UICustomization.CSSUrl: resource_not_identified — expected 'https://<distribution>.cloudfront.net/<userPoolId>/<clientId>/<cssVersion>/assets/CSS/custom-css.css', got 'https://127.0.0.1:44181/<userPoolId>/<clientId>/<cssVersion>/assets/CSS/custom-css.css'
Six further steps in the same cluster (cognito-idp-ui-customization-global-and-client task#4/task#6, cognito-idp-ui-customization-lifecycle task#5/task#7, cognito-idp-ui-customization-requires-domain task#6, cognito-idp-ui-customization-round-trip task#5). Per-environment parts of the value (distribution hostname, pool id, client id, version segment, port) are not asserted as requirements; the announced authority being one the emulator does not serve is.

Cause 3 — fixture cognito-idp-ui-customization-lifecycle, step task#6, operation GetUICustomization, status 200 expected and 200 actual:
  $.UICustomization.CSSUrl: resource_not_identified — expected 'https://<distribution>.cloudfront.net/<userPoolId>/ALL/<cssVersion>/assets/CSS/custom-css.css', got 'https://127.0.0.1:36735/<userPoolId>/ALL/<version>/assets/CSS/custom-css.css'
Two further steps in the same cluster (cognito-idp-ui-customization-lifecycle task#8, cognito-idp-ui-customization-requires-domain task#7). The two clusters announced different ports (44181, 36735) inside one replay, neither of which is the data listener (:42073).

Model citations: AdminRespondToAuthChallenge errors include UserNotConfirmedException (client, httpError 400) and NotAuthorizedException (client, httpError 403); UICustomizationType has no CSSUrl member (UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate, CreationDate only).

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture cognito-idp-select-challenge-answer-naming-unconfirmed-user-rejected and inspect step task#7 (and task#9, task#12). Equivalently: create a user pool and app client, create a user left in UNCONFIRMED status, open a challenge with AdminInitiateAuth, then call AdminRespondToAuthChallenge with an answer naming that unconfirmed user — the response is HTTP 400 __type NotAuthorizedException / 'Invalid session for the user.' instead of HTTP 400 UserNotConfirmedException / 'User is not confirmed.' with a matching x-amzn-errortype.
3. Cause 2: replay fixture cognito-idp-ui-customization-crud step task#4. Equivalently: create a pool (with a hosted-UI domain) and an app client, call SetUICustomization with a CSS body, and read UICustomization.CSSUrl from the response — its authority is https://127.0.0.1:<some port> rather than an endpoint the emulator serves the CSS asset on, and a GET of that URL does not return the stylesheet.
4. Cause 3: replay fixture cognito-idp-ui-customization-lifecycle step task#6. Equivalently: after step 3, call GetUICustomization for the same pool (ClientId omitted, i.e. the ALL customization) and read UICustomization.CSSUrl — the same loopback authority is returned, and across two responses of one run the port differs (44181 vs 36735), neither being the emulator's data listener.
5. After fixing, re-replay all three fixtures/steps listed above: cognito-idp-select-challenge-answer-naming-unconfirmed-user-rejected#task#7, cognito-idp-ui-customization-crud#task#4 and cognito-idp-ui-customization-lifecycle#task#6.
