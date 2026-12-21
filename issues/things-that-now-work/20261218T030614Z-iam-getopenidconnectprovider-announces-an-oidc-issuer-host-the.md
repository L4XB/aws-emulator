Issue-Source: trace-sweep-divergence
Issue-Trace: iam-add-client-id-to-openid-connect-provider
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-add-client-id-to-openid-connect-provider
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetOpenIDConnectProvider|2xx->2xx|$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 961cd14d0f622c06718daf317adc94b66840db15

# iam GetOpenIDConnectProvider announces an OIDC issuer host the emulator does not serve

> _Note: this issue was identified against the code base at commit `961cd14d0f622c06718daf317adc94b66840db15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
Cause 1 of 1: GetOpenIDConnectProvider returns an OIDC provider `Url` whose host is not an address this emulator answers on, so the identity-provider endpoint the emulator advertises is unreachable through the emulator.

AWS: Smithy (com.amazonaws.iam#AWSIdentityManagementV20100508) models GetOpenIDConnectProvider with output member `Url` -> OpenIDConnectProviderUrlType (@length min 1, max 255), and errors InvalidInputException (InvalidInput, 400), NoSuchEntityException (NoSuchEntity, 404), ServiceFailureException (ServiceFailure, 500). The member is the issuer URL registered by CreateOpenIDConnectProvider (`Url`, required, same shape) with the scheme stripped, and it is echoed back verbatim on read; no error is modelled for this path and the recorded response is 200. Beyond the echo the model says nothing about host ownership, so for the reachability requirement this is recorded behavior only: the recording was taken against an environment in which the announced issuer host resolves to the service that serves the OIDC discovery document, so a client that takes `Url`, prefixes `https://` and fetches `<Url>/.well-known/openid-configuration` reaches the provider named in the response. An emulator must therefore announce an issuer host it is itself reached on, exactly as it must for any other address it hands a client.

Emulator: replay of iam-add-client-id-to-openid-connect-provider step task#4 answers 200 and the body matches the recording field-for-field, but the replay classifies `$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url` as `host_not_own`: the host component of the returned issuer URL is a public AWS Cognito identity-provider host (the `cognito-idp.<region>.amazonaws.com` form, with the user-pool id as the path), which is not an address the emulator serves. The emulator stores and echoes the issuer string without ever mapping that host onto a listener of its own or rewriting it to one.

Why: a client that trusts the response does what AWS clients do with it — it treats the returned `Url` as the issuer and performs OIDC discovery and JWKS retrieval against it. Because the emulator announced a host it does not answer on, that fetch leaves the emulator entirely: it either escapes to the real internet or fails name resolution, and in neither case is it served by the provider the emulator claims to be holding. Every federation flow that is bootstrapped from GetOpenIDConnectProvider (discovery, key fetch, token validation against the advertised issuer) therefore cannot be completed against the emulator, even though the control-plane read itself looks correct. The same class of defect is already filed for a different surface in the open issue `20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md` (the hosted-UI/OAuth2 prefix domain is not an address the emulator serves) and in `20261121T200646Z-cloudformation-eks-nothing-serves-the-oidc-discovery-document.md`; neither of those covers the IAM OIDC provider read, so this is filed separately and named here.

Fix: the GetOpenIDConnectProvider handler and the OIDC-provider state that backs it (the IAM service crate's openid-connect-provider read path and its serializer for the `Url` member) must announce an issuer host the emulator is reached on — either by resolving/serving the registered issuer host inside the emulator, or by mapping the registered issuer onto the emulator's own data listener when the response is serialized — and the same host must then serve `/.well-known/openid-configuration` and the JWKS it names. The `Url` value's general shape (host plus path, scheme stripped, as registered by CreateOpenIDConnectProvider / unchanged by AddClientIDToOpenIDConnectProvider) is unchanged; only the host's ownership is at issue. The specific region, user-pool id and generated provider name in the recording are per-run values, not requirements.

Traces: iam-add-client-id-to-openid-connect-provider#task#4 (the only member of this cluster).

## Evidence
Replay cluster divergence_key `service=iam|GetOpenIDConnectProvider|status=200->200|keys=$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url`, verdict `mismatch`, affected_count 1, stub_path empty, owned_by empty (net-new, not covered by any open issue).

Expected (recording, HTTP 200): `$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url` is the registered issuer URL, and that host is served by the provider the response names, so OIDC discovery against it succeeds.

Actual (emulator, HTTP 200): the same issuer string is echoed, but the replay flags it `host_not_own` — the announced host (`cognito-idp.us-west-2.amazonaws.com/us-west-2_c237448ce` in this run; region, pool id and name are per-run values) is not an address the emulator serves. Emulator health: `/__admin/health answered 200 and the :45133 data listener accepts`, i.e. the emulator answers only on its own data listener, not on the host it advertises in this member.

Status and error code do not diverge (200 expected, 200 actual, no modelled error involved); the divergence is confined to the reachability of the host named in the `Url` member.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture `iam-add-client-id-to-openid-connect-provider` from trace set `simparity-wire-aws-v1` and stop at step `task#4` (the GetOpenIDConnectProvider read that follows CreateOpenIDConnectProvider and AddClientIDToOpenIDConnectProvider).
3. Read `$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url` from the 200 response.
4. Take that value, prefix it with `https://`, and fetch `<Url>/.well-known/openid-configuration`.
5. Observe the fetch is not served by the emulator: the announced host is not one the emulator is reached on (`host_not_own`), so discovery leaves the emulator instead of resolving to the provider the response claims to hold. The emulator serves only its own data listener.
