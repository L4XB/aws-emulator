Issue-Source: trace-sweep-divergence
Issue-Trace: sso-oidc-register-public-client-basic
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-oidc-register-public-client-basic
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: oidc|RegisterClient|2xx->2xx|$.clientSecret
Issue-Commit: b711942395210912eb3039bc24535ce74e9ea82b

# oidc RegisterClient mints a clientSecret that is not a registration secret of the form IAM Identity Center vends

> _Note: this issue was identified against the code base at commit `b711942395210912eb3039bc24535ce74e9ea82b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterClient

## Description
RegisterClient answers 200 with a response whose every other member matches the recorded one — including the generated `clientId`, which the replay accepts — but whose `clientSecret` is not accepted as a registration secret. One cause.

Cause 1 of 1: the `clientSecret` member of RegisterClientResponse is minted in a form the recorded registration secret is not. Fixture `sso-oidc-register-public-client-basic`, step `task#1`.

AWS: the Smithy model constrains the member only loosely — `RegisterClient` output member `clientSecret` targets `com.amazonaws.ssooidc#ClientSecret`, a plain `string` carrying `@sensitive` and NO `@length`, `@pattern` or other constraint (smithy_query query=operation operation=RegisterClient; query=shape shape=ClientSecret, model services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json). The only statement of the value's FORM anywhere in the model is this service's own `CreateToken` `smithy.api#examples`, whose input carries a RegisterClient-issued pair: `clientId` "_yzkThXVzLWVhc3QtMQEXAMPLECLIENTID" and `clientSecret` "VERYLONGSECRET" + "eyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0" — i.e. a long opaque secret whose tail is the base64url of a compact-JWS protected header `{"kid":"key-<epoch-second>","alg":"HS384"}` (RFC 7515 §4), with the secret body itself elided in the docs. Beyond that, recorded behavior only: the recorded step's `clientSecret` is carried in the corpus as the registration-secret token `{{client_secret_basic}}`, and the replay resolved the sibling generated value `clientId` against its own token in the same response without complaint. So the corpus accepts a freshly generated client id of AWS's form and REFUSES this client secret: what it checks is the secret's form, not one run's bytes.

Emulator: `clientSecret` comes back as a 137-character value composed of two concatenated unpadded base64url segments — an 86-character head (the base64url of a 16-byte nonce followed by the full 48-byte HMAC-SHA384 authenticator over that nonce and the client id) and a 51-character tail (the base64url of `{"kid":"key-<epoch second the emulator minted its client-secret key>","alg":"HS384"}`). The replay reports, for fixture `sso-oidc-register-public-client-basic` step `task#1`, status 200 vs expected 200 and `$.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got 'gkJcM9KK…NNg' + 'eyJraWQiOiJrZXktMTc5Njc0MTc4OCIsImFsZyI6IkhTMzg0In0')`. Of that value, only the protected-header tail is AWS's documented structure; the head's width and composition are the emulator's own choice. Hypothesis: it is the head — a fixed 86 characters of base64url, materially shorter and narrower in alphabet than the "VERYLONGSECRET" body AWS's own example stands in for — that the registration-secret form check rejects, since the same replay accepted the emulator's `clientId`, whose form (the `_` prefix, then the base64url of random bytes followed by the Region's own bytes, then a trailing base64url segment) is reproduced from that same example and passes.

Why: `clientSecret` is the half of the pair the client PERSISTS ("This value should come from the persisted result of the RegisterClient API" — `CreateTokenRequest$clientSecret`) and presents back on every `CreateToken`. A client, credential cache or test that validates or round-trips the secret in the shape IAM Identity Center issues — checking its width, splitting its protected-header tail off a body of AWS's size, or storing it in a field sized for AWS's secret — sees a value of a different shape here and rejects or truncates a credential that AWS would have accepted. Code written against the emulator then fails against AWS, and vice versa, even though the emulator's own device-code and refresh-token flows accept the value it minted.

Fix: this service's credential minting — the registration-secret minter, not the handler's control flow. The handler asks the store for the pair (`store.mint_client_credentials(&region, now)`), so the form lives in the minter and its reader, which must stay in step with each other.

Traces: fixture `sso-oidc-register-public-client-basic`, step `task#1` (operation RegisterClient, service oidc), the only member flagged being `$.clientSecret`. Fix site: services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs — `ClientSecretKey::draw_secret` / `mint_secret` (lines 197-220) and the widths `CLIENT_SECRET_NONCE_BYTES` / `CLIENT_SECRET_AUTHENTICATOR_BYTES` (lines 65, 69) they draw from, with the reader `client_secret_protected_header` (lines 114-121) keyed off the same widths; reached from services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/register_client.rs line 370.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200): 6 steps, 5 passed, 1 mismatched, score 83.3%.

Divergence cluster (verdict mismatch, divergence_key `service=oidc|RegisterClient|status=200->200|keys=$.clientSecret`):
  fixture_id: sso-oidc-register-public-client-basic
  step_key:   task#1
  service:    oidc
  operation:  RegisterClient
  expected_status: 200   actual_status: 200
  detail: $.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got 'gkJcM9KKCXDPNiTyjx8fRFQIiTr7D31L2Wj6-lGgU3Pm6nLj-CzdF8QqY-mAv27e_hul2cW5V2DRC4fd7v2NNgeyJraWQiOiJrZXktMTc5Njc0MTc4OCIsImFsZyI6IkhTMzg0In0')
  affected: [sso-oidc-register-public-client-basic#task#1]  (affected_count 1)
  stub_path: (none)   owned_by: (none)

Expected: a `clientSecret` the corpus accepts as a registration secret of the form IAM Identity Center vends — a long opaque secret whose tail is the base64url of its compact-JWS protected header, as this service's own model example states it (`CreateToken` examples: "VERYLONGSECRET" + "eyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0"). The specific bytes are per-run and are NOT the requirement: the same replay accepted the emulator's freshly generated `clientId` in the same response.

Actual: a 137-character value = base64url(16-byte nonce ‖ 48-byte HMAC-SHA384) [86 chars] ‖ base64url('{"kid":"key-<epoch>","alg":"HS384"}') [51 chars]. Only the 51-char tail is AWS's documented structure; the fixed 86-char base64url head is the emulator's own, and it is the part the recorded form does not match.

Status and error code: none diverge — the step is a 200 on both sides and no error is involved; the divergence is confined to the `$.clientSecret` member of the 200 response body.

Model evidence: smithy_query(query="shape", shape="ClientSecret") -> {"type":"string","sensitive":true} (no length/pattern); smithy_query(query="operation", operation="RegisterClient") -> output member clientSecret target ClientSecret, sensitive. Emulator evidence: services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs lines 52-69 (HS384, key-<epoch> kid prefix, 16-byte nonce, 48-byte authenticator) and lines 197-233 (draw_secret / protected_header).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus: replay_wire_corpus() against trace set simparity-wire-aws-v1.
2. Replay fixture `sso-oidc-register-public-client-basic`, step `task#1` — a POST to the oidc endpoint's /client/register (RegisterClient) for a `clientType` of "public".
3. Read `$.clientSecret` out of the 200 response body. By hand: `aws sso-oidc register-client --client-name <any-name> --client-type public --endpoint-url <emulator>` and inspect `clientSecret`.
4. Observe the value is 137 characters: an 86-character base64url head followed by the 51-character base64url of `{"kid":"key-<epoch second>","alg":"HS384"}`. The step's status (200) and every other response member match the recording; only `$.clientSecret` is reported `value_mismatch` against the corpus's registration-secret token `{{client_secret_basic}}`, while the equally generated `$.clientId` in the same response is accepted.
5. Compare against the form this service's own model states for a RegisterClient-issued pair: smithy_query(query="operation", operation="CreateToken", model_path="services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json") and read its `smithy.api#examples` input pair (clientId "_yzkThXVzLWVhc3QtMQEXAMPLECLIENTID", clientSecret "VERYLONGSECRET" + base64url header).
