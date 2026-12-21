Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-api-key-lifecycle
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-api-key-lifecycle wafv2-delete-apikey-nonexistent-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateAPIKey|2xx->2xx|$.APIKey
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e180db0f6c983ad3cb56e8817ee578318d3c838a

# wafv2 CreateAPIKey mints an APIKey value whose published form is not the one WAF hands out

> _Note: this issue was identified against the code base at commit `e180db0f6c983ad3cb56e8817ee578318d3c838a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAPIKey

## Description
Cause 1 of 1.

AWS: Smithy: CreateAPIKey takes Scope (required) and TokenDomains (required, @length min 1) and answers APIKey (@length 1..2048, @pattern \\S); the key is documented as "the generated, encrypted API key" a client "can copy for use in its JavaScript CAPTCHA integration", and GetDecryptedAPIKey "returns your API key in decrypted form". The model states nothing further about the token's rendering, so recorded behavior only: the recording does not assert the key's literal bytes (it is minted per call) — it asserts the key's SHAPE, and the emulator's value fails that assertion. Hypothesis: AWS's key is a KMS-encrypted blob, which is what the sibling recorded refusal in this corpus names when a definition is too large — WAFLimitsExceededException, 400, "AWS WAF couldn’t perform the operation because you exceeded your resource limit API_KEY_KMS_DATA_BYTES_LENGTH" (fixture wafv2-create-api-key-token-domain-length-bound#task#1, already owned by 20261217T011258Z-wafv2-omits-two-modelled-refusals-and-words-two.md) — so a WAF key is far wider than the sealed definition itself and does not track the token domain's own length character for character.

Emulator: CreateAPIKey answers 200 with a key the service renders itself: a 12-byte nonce, an AES-GCM ciphertext over a compact record (generation, scope byte, version, creation millis, 16-byte id, then the token domains' own bytes) and a 16-byte tag, rendered as UNPADDED standard base64 (alphabet A-Za-z0-9+/, no '=' padding). For the recorded single-domain request that is a 92-character value such as '/dW7iGVV+mP/H8EcEIM/41mGW3Fq42ci6jpTCHah9e6mlPBwisArY0D32qMndK9g+qmeanPcfAmFahzvjUGPhL/iVbSu' — a width that is a direct function of the token domain's length plus 58 bytes of fixed overhead. It satisfies APIKey's @length and @pattern but not the shape the recording asserts for a WAF-published key.

Why: the key is a token a client copies verbatim into its JavaScript CAPTCHA integration and hands to other tooling. A client, SDK or test that recognises, validates or sizes a WAF API key by its published form (its width band, its padding, its alphabet) rejects or mis-handles the emulator's token even though the emulator itself accepts it back on DeleteAPIKey and GetDecryptedAPIKey, so the failure only shows up outside the emulator.

Fix: the APIKey minting and rendering in the wafv2 crate's api-keys state — new_api_key and the base64 coder it renders the envelope with — together with the matching reader (api_key_envelope / is_api_key_shaped) and the width constants, so the form a key is accepted in stays the form it is handed out in.

Traces: wafv2-api-key-lifecycle#task#1 and wafv2-delete-apikey-nonexistent-rejected#task#4 (the same cluster). Rendering: services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs lines 216-234 (api_key_coder, STANDARD_NO_PAD) and 332-358 (new_api_key).

## Evidence
Replay of wafv2-api-key-lifecycle#task#1 (CreateAPIKey): expected status 200, got 200, but $.APIKey diverges — expected '<shaped-not-asserted>' (the recording asserts the key by shape, not by literal value, because the value is minted per call), got '/dW7iGVV+mP/H8EcEIM/41mGW3Fq42ci6jpTCHah9e6mlPBwisArY0D32qMndK9g+qmeanPcfAmFahzvjUGPhL/iVbSu' (92 characters, unpadded standard base64, leading '/'). The same cluster also covers wafv2-delete-apikey-nonexistent-rejected#task#4. The emulator's own source confirms the rendering is deliberate: state/api_keys.rs api_key_coder() returns base64 STANDARD_NO_PAD and new_api_key() seals a record whose width is 28 bytes of envelope overhead + 30 bytes of fixed record fields + the token domains' own bytes, so the published width is a function of the request's token domain length.

## Steps to Reproduce
1. Boot the emulator and call wafv2 CreateAPIKey with Scope=REGIONAL and a single token domain (replay fixture wafv2-api-key-lifecycle, step task#1).
2. Read APIKey from the 200 response: it is an unpadded standard-base64 string of 92 characters for an 11-character token domain, and its width grows by exactly four characters per three further bytes of token domain.
3. Compare with the recorded response's asserted key shape; the fixture step reports $.APIKey as diverging.
