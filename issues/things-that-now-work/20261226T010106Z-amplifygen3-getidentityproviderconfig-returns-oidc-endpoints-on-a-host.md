Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-environment-access-control-disable-and-list
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-environment-access-control-disable-and-list amplifygen3-oidc-identity-provider-put-and-delete
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetIdentityProviderConfig|2xx->2xx|$.IdentityProviderConfig.Oidc.AuthorizationEndpoint
Issue-Key: amplifygen3|GetIdentityProviderConfig|2xx->2xx|$.IdentityProviderConfig.Oidc.TokenEndpoint
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1

# amplifygen3 GetIdentityProviderConfig returns OIDC endpoints on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdentityProviderConfig

## Description
Cause 1 of 1: GetIdentityProviderConfig serves IdentityProviderConfig.Oidc.AuthorizationEndpoint and IdentityProviderConfig.Oidc.TokenEndpoint as absolute https URLs whose host is NOT an address the emulator is reachable on, so the replay harness classifies both members as `host_not_own`.

AWS: recorded behavior only for the host itself. Smithy (com.amazonaws.amplifygen3): GetIdentityProviderConfig GET /apps/{AppName}/identity-provider-config -> GetIdentityProviderConfigResponse with required member IdentityProviderConfig, a union whose `Oidc` member targets OidcConfigOutput; OidcConfigOutput.AuthorizationEndpoint and OidcConfigOutput.TokenEndpoint are plain `String` with no constraints, and the corresponding request shape OidcConfig constrains both to pattern `^https://.*$`. The model therefore states only that these are absolute https URLs for the configured OIDC provider; it says nothing about which host they name. In the recording they are the provider's real authorization and token endpoints (an `*.auth.<region>.amazoncognito.com` domain with the `/oauth2/authorize` and `/oauth2/token` paths), which on real AWS is a host that genuinely answers.

Emulator: the emulator reproduces those endpoint URLs verbatim, i.e. it announces an absolute https endpoint on a third-party host rather than on the address it is itself reached on. The status (200) and the rest of the payload match; the only diverging members are the two endpoint URLs, both reported as `host_not_own` for the AuthorizationEndpoint/TokenEndpoint values of the OIDC union arm.

Why: a client that trusts these fields drives its OIDC authorization-code and token exchange at the announced host. Against the emulator that host is outside the emulated environment, so the client egresses to an address the emulator does not serve: the redirect or token POST either fails to resolve/connect or reaches something unrelated, and the access-control flow the emulator is supposed to simulate can never complete. An emulator must announce endpoints that resolve back to its own listener, with the provider-shaped path components preserved, so the fixed parts of the URL (scheme `https`, the `/oauth2/authorize` and `/oauth2/token` paths) and the variable parts (the app/provider-derived subdomain label and region, taken from the request and from stored state) stay recognisable while the host is one the emulator answers on.

Fix: the GetIdentityProviderConfig handler's response serializer for the OidcConfigOutput arm of the IdentityProviderConfig union (and the state it reads the stored OidcConfig endpoints back from) must map the stored/derived provider endpoints onto the emulator's own advertised endpoint before emitting AuthorizationEndpoint and TokenEndpoint, instead of echoing an external host. Note this is distinct from the open issue 20261218T191135Z-amplifygen3-getenvironment-omits-environment-configuration-sub-structures-and.md, which covers GetEnvironment's missing sub-structures and stale role settings, not the identity-provider endpoint host.

Traces: amplifygen3-environment-access-control-disable-and-list#task#8 (representative) and amplifygen3-oidc-identity-provider-put-and-delete#task#10, the same cluster, both GetIdentityProviderConfig, both 200->200 with keys $.IdentityProviderConfig.Oidc.AuthorizationEndpoint and $.IdentityProviderConfig.Oidc.TokenEndpoint.

## Evidence
Divergence cluster service=amplifygen3|GetIdentityProviderConfig|status=200->200|keys=$.IdentityProviderConfig.Oidc.AuthorizationEndpoint,$.IdentityProviderConfig.Oidc.TokenEndpoint

expected_status 200, actual_status 200 (status matches).

detail:
  $.IdentityProviderConfig.Oidc.AuthorizationEndpoint: host_not_own
  $.IdentityProviderConfig.Oidc.TokenEndpoint: host_not_own

Both members are emitted as absolute https URLs on an `*.auth.<region>.amazoncognito.com` host with the `/oauth2/authorize` and `/oauth2/token` paths. The harness verdict `host_not_own` states the announced host is not the address the emulator is reached on; the host and the subdomain label in the recording are environment values, the requirement is the scheme and the `/oauth2/authorize` / `/oauth2/token` paths plus a host the emulator actually serves.

affected_count 1 besides the representative: amplifygen3-oidc-identity-provider-put-and-delete#task#10.

Smithy consulted: GetIdentityProviderConfig (GET /apps/{AppName}/identity-provider-config, output member IdentityProviderConfig required, union with Oidc -> OidcConfigOutput); OidcConfigOutput.AuthorizationEndpoint/TokenEndpoint = String, unconstrained; OidcConfig.AuthorizationEndpoint/TokenEndpoint pattern ^https://.*$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture amplifygen3-environment-access-control-disable-and-list up to step task#8 (or amplifygen3-oidc-identity-provider-put-and-delete step task#10): an app is created and PutIdentityProviderConfig stores an OIDC provider config carrying IssuerUrl, ClientId, AuthorizationEndpoint and TokenEndpoint.
3. Call GetIdentityProviderConfig GET /apps/{AppName}/identity-provider-config for that app.
4. Inspect IdentityProviderConfig.Oidc.AuthorizationEndpoint and IdentityProviderConfig.Oidc.TokenEndpoint in the 200 response: both name an external https host rather than the emulator's own reachable endpoint, which the replay reports as host_not_own for those two JSON paths.
5. Attempt to follow either URL from the client side; it leaves the emulated environment instead of reaching the emulator.
