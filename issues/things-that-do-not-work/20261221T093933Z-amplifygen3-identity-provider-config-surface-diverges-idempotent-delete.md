Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-environment-update-and-runtime-refusals
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-environment-update-and-runtime-refusals amplifygen3-oidc-identity-provider-put-and-delete amplifygen3-app-subresource-refusals amplifygen3-environment-access-control-disable-and-list
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|DeleteIdentityProviderConfig|2xx->4xx|$
Issue-Key: amplifygen3|DeleteIdentityProviderConfig|2xx->4xx|status
Issue-Key: amplifygen3|GetIdentityProviderConfig|4xx->4xx|$.message
Issue-Key: amplifygen3|GetIdentityProviderConfig|2xx->2xx|$.IdentityProviderConfig.Oidc.AuthorizationEndpoint
Issue-Key: amplifygen3|GetIdentityProviderConfig|2xx->2xx|$.IdentityProviderConfig.Oidc.TokenEndpoint
Issue-Key: amplifygen3|PutIdentityProviderConfig|2xx->2xx|$.Status
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 7ea3b00dab285ac3e1459646dbc0eb7b8a90d86d

# amplifygen3 identity-provider-config surface diverges: idempotent delete refused 404, put Status UPDATING, OIDC endpoints rewritten to the serving authority, not-found wording

> _Note: this issue was identified against the code base at commit `7ea3b00dab285ac3e1459646dbc0eb7b8a90d86d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteIdentityProviderConfig

## Description
Four net-new wire causes on the amplifygen3 identity-provider-config surface (PUT/GET/DELETE /apps/{AppName}/identity-provider-config). They share one root area: the emulator's model of the app's identity-provider configuration — its lifecycle status, its delete semantics, the endpoints it reports, and its not-found sentence — does not match the modelled/recorded service. Fix them together in the identity-provider-config handlers and state of the amplifygen3 service crate.

Cause 1 of 4: DeleteIdentityProviderConfig is not idempotent — a delete with no configuration present is refused 404 instead of answering 200.
AWS: Smithy DeleteIdentityProviderConfig, DELETE /apps/{AppName}/identity-provider-config, trait @idempotent, output shape DeleteIdentityProviderConfigResponse with NO members (http code 200). An @idempotent delete reaches the same end state on repetition, so deleting an app's identity-provider configuration when none is configured (because a previous delete already removed it, or none was ever put) answers 200 with an empty JSON body `{}`; ResourceNotFoundException (client, httpError 404) is modelled for an app that does not exist, not for an already-absent configuration. Recorded response for this step: status 200, body {}.
Emulator: answers 404 with body {"__type": "ResourceNotFoundException", "message": "Identity provider configuration not found in app '<AppName>'"} — a refusal where AWS returns success.
Why: every teardown and every re-run of a provisioning script breaks. A client that deletes the provider config defensively (or retries a delete whose response was lost) gets a hard 404 instead of the no-op success the @idempotent contract promises, so cleanup paths abort and CloudFormation-style delete/rollback sequences fail on a resource that is already in the desired state.
Fix: DeleteIdentityProviderConfig's handler in the amplifygen3 service crate — make the absent-configuration case a 200 with an empty body and keep 404 ResourceNotFoundException for an unknown AppName only.
Traces: amplifygen3-environment-update-and-runtime-refusals#task#14 (also amplifygen3-oidc-identity-provider-put-and-delete#task#8 and #task#13).

Cause 2 of 4: PutIdentityProviderConfig reports Status UPDATING for a put that has already taken effect, where AWS reports ACTIVE.
AWS: Smithy PutIdentityProviderConfig, PUT /apps/{AppName}/identity-provider-config, output member Status @required targeting IdentityProviderStatus, an enum whose value set is [ACTIVE, UPDATING, ROLLED_BACK]. The recorded response for a put whose OIDC configuration is accepted and in force carries Status "ACTIVE" (status 200); UPDATING describes a configuration whose rollout has not yet completed.
Emulator: answers 200 with $.Status = "UPDATING" for the same put.
Why: a client that polls until the provider is ACTIVE before sending traffic through it never observes a terminal state, so it waits out its timeout and reports the provider as never having converged, even though the emulator serves the new configuration immediately on the next read.
Fix: PutIdentityProviderConfig's handler/state in the amplifygen3 service crate — settle the stored provider record to ACTIVE when the put is applied, and reserve UPDATING for a configuration not yet in force.
Traces: amplifygen3-oidc-identity-provider-put-and-delete#task#9.

Cause 3 of 4: GetIdentityProviderConfig reports Oidc AuthorizationEndpoint/TokenEndpoint rewritten onto the emulator's own serving authority instead of the endpoints published by the issuer.
AWS: Smithy OidcConfig members AuthorizationEndpoint and TokenEndpoint (String, @pattern ^https://.*$), optional on the request; when they are not supplied, the service resolves them from the issuer's OIDC discovery document (IssuerUrl + /.well-known/openid-configuration) and reports the resolved values on read. Recorded behavior: for a Cognito user-pool issuer the read reports the provider's own hosted-UI authority with the discovery document's paths — `https://<hosted-ui-domain>.auth.<region>.amazoncognito.com/oauth2/authorize` and `.../oauth2/token`. The host label and region in any one recording are per-run values that fill that template; the requirement is that the authority is the ISSUER's published authority, not the emulator's.
Emulator: reports `https://<emulator-serving-host>:<port>/oauth2/authorize` and `https://<emulator-serving-host>:<port>/oauth2/token` — it keeps the discovery paths but substitutes the authority it is itself reached on for the identity provider's, so the endpoints no longer identify the provider resource at all.
Why: a client that reads the config back to drive a browser authorization redirect or a server-side token exchange is pointed at the emulator's own data listener rather than at the configured identity provider, so the OAuth flow targets the wrong party; and any assertion that the endpoints belong to the configured issuer fails.
Fix: GetIdentityProviderConfig's response projection in the amplifygen3 service crate — carry the endpoints resolved from the issuer's discovery document (or the ones the request supplied verbatim) instead of synthesizing them from the emulator's serving authority.
Traces: amplifygen3-environment-access-control-disable-and-list#task#8 (also amplifygen3-oidc-identity-provider-put-and-delete#task#10).

Cause 4 of 4: GetIdentityProviderConfig's no-provider-configured refusal carries emulator wording instead of AWS's sentence.
AWS: Smithy GetIdentityProviderConfig, GET /apps/{AppName}/identity-provider-config, models ResourceNotFoundException (client, httpError 404). Recorded refusal for an app with no identity provider configured: status 404, message "No identity provider configured for app '<AppName>'. Call PutIdentityProviderConfig first." — fixed text apart from <AppName>, which is the app name taken verbatim from the request's AppName path label; the remediation sentence naming PutIdentityProviderConfig is part of the fixed text.
Emulator: refuses 404 with the right error class but the message "Identity provider configuration not found in app '<AppName>'" — different wording and no remediation clause.
Why: a client or operator branching on the refusal text cannot recognise the never-configured/already-deleted state and loses the instruction naming the operation to call, so a provisioning retry loop has nothing to key on.
Fix: GetIdentityProviderConfig's handler in the amplifygen3 service crate — emit AWS's not-found sentence for the no-provider-configured state.
Traces: amplifygen3-app-subresource-refusals#task#16 (also amplifygen3-environment-update-and-runtime-refusals#task#15, amplifygen3-oidc-identity-provider-put-and-delete#task#7/#task#12/#task#14).

Related open issues, none of which the replay reported as owning these fixture steps: 20261221T041734Z-amplifygen3-cognito-idp-amplifygen3-identity-provider-config-refusals-use-emulator-authored.md describes the same Get not-found wording as a BEHAVIORAL finding (and a separate PutIdentityProviderConfig discovery-failure sentence), but it carries behavioral check ids, not these wire replay keys, so Cause 4 is filed here with its fixture binding; 20261219T133632Z-amplifygen3-getidentityproviderconfig-stub.md covers that operation as a scaffold stub (the operation now answers, wrongly); 20261216T210043Z-amplifygen3-validationexception-for-a-pattern-violation-echoes-the-regex.md covers a @pattern message on PutIdentityProviderConfig OidcConfig.IssuerUrl. None of them covers Causes 1, 2 or 3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 579 steps, 328 passed, score 56.6%). Four net-new divergence clusters, all service=amplifygen3, none carrying stub_path or owned_by:

1. DeleteIdentityProviderConfig — fixture amplifygen3-environment-update-and-runtime-refusals step task#14 (affected 3: + amplifygen3-oidc-identity-provider-put-and-delete#task#8, #task#13): "status: expected 200, got 404; $: value_mismatch (expected {}, got {'__type': 'ResourceNotFoundException', 'message': \"Identity provider configuration not found in app 'sim2real-probe-ag3-261e215e'\"})". Smithy: DeleteIdentityProviderConfig @idempotent, DELETE /apps/{AppName}/identity-provider-config, output DeleteIdentityProviderConfigResponse = {} (code 200). The app name is the per-run generated value filling <AppName>.

2. PutIdentityProviderConfig — fixture amplifygen3-oidc-identity-provider-put-and-delete step task#9: "$.Status: value_mismatch (expected 'ACTIVE', got 'UPDATING')", both at status 200. Smithy: PutIdentityProviderConfigResponse.Status @required -> IdentityProviderStatus enum [ACTIVE, UPDATING, ROLLED_BACK].

3. GetIdentityProviderConfig — fixture amplifygen3-environment-access-control-disable-and-list step task#8 (affected 2: + amplifygen3-oidc-identity-provider-put-and-delete#task#10), status 200 on both sides: "$.IdentityProviderConfig.Oidc.AuthorizationEndpoint: resource_not_identified (expected 'https://sim2real-probe-ag3-11ae032b.auth.us-west-2.amazoncognito.com/oauth2/authorize', got 'https://127.0.0.1:33159/oauth2/authorize'); $.IdentityProviderConfig.Oidc.TokenEndpoint: resource_not_identified (expected '.../oauth2/token', got 'https://127.0.0.1:33159/oauth2/token')". The hosted-UI label, region, loopback host and port are per-run values; the divergence is that the authority reported is the emulator's own serving authority rather than the issuer's published one. Smithy: OidcConfig.AuthorizationEndpoint/TokenEndpoint, @pattern ^https://.*$, optional on input.

4. GetIdentityProviderConfig — fixture amplifygen3-app-subresource-refusals step task#16 (affected 5: + amplifygen3-environment-update-and-runtime-refusals#task#15, amplifygen3-oidc-identity-provider-put-and-delete#task#7, #task#12, #task#14), status 404 on both sides: "$.message: value_mismatch (expected \"No identity provider configured for app 'sim2real-probe-ag3-073f4667'. Call PutIdentityProviderConfig first.\", got \"Identity provider configuration not found in app 'sim2real-probe-ag3-073f4667'\")". Smithy: ResourceNotFoundException (client, httpError 404) on GetIdentityProviderConfig.

## Steps to Reproduce
1. Create an amplifygen3 app (CreateApp) and PutIdentityProviderConfig an Oidc provider for it, supplying IssuerUrl/ClientId/ClientSecret and omitting AuthorizationEndpoint/TokenEndpoint.
2. Cause 2: inspect the PutIdentityProviderConfig response — expect $.Status = "ACTIVE"; the emulator answers 200 with "UPDATING".
3. Cause 3: call GetIdentityProviderConfig for the app — expect IdentityProviderConfig.Oidc.AuthorizationEndpoint/TokenEndpoint on the ISSUER's published authority (for a Cognito user-pool issuer, https://<hosted-ui-domain>.auth.<region>.amazoncognito.com/oauth2/authorize and .../oauth2/token); the emulator answers both on its own serving host:port.
4. Cause 1: call DeleteIdentityProviderConfig, then call it again (or call it for an app that never had a provider put). Expect 200 with body {} both times (DELETE is @idempotent); the emulator answers 404 ResourceNotFoundException on the second call.
5. Cause 4: with no provider configured, call GetIdentityProviderConfig — expect 404 ResourceNotFoundException with "No identity provider configured for app '<AppName>'. Call PutIdentityProviderConfig first."; the emulator answers "Identity provider configuration not found in app '<AppName>'".
6. Re-replay fixture amplifygen3-environment-update-and-runtime-refusals#task#14 plus every binding listed in trace_ids to confirm all four causes are closed.
