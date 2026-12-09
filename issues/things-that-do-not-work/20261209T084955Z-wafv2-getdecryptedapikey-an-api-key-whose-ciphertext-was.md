Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.apikey-decrypt-altered-ciphertext-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.apikey-decrypt-altered-ciphertext-rejected|run#11|AssertionError|assert (code, status) == ("WAFInvalidParameterException", 400), (
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# wafv2 GetDecryptedAPIKey: an API key whose ciphertext was altered is refused WAFNonexistentItemException instead of WAFInvalidParameterException with WAF's malformed-key sentence

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDecryptedAPIKey

## Description
One net-new cause in the wafv2 emulator: GetDecryptedAPIKey mis-classifies a key value that cannot be decrypted as a key that does not exist, so the two distinct WAF failure classes for this operation collapse into one.

Cause 1 of 1: a well-formed-looking API key whose ciphertext has been altered is refused as a nonexistent item rather than as an invalid parameter.
  AWS: Smithy: GetDecryptedAPIKey(input Scope: Scope required, APIKey: APIKey required, @length min 1 max 2048, @pattern "\\S") models BOTH WAFInvalidParameterException (client, HTTP 400 — "WAF didn't recognize a parameter in the request ... You specified a parameter name or value that isn't valid", carrying optional Field/Parameter/Reason members) and WAFNonexistentItemException (client, HTTP 400 — "WAF couldn\u2019t perform the operation because your resource doesn't exist"), and they are not interchangeable: the first is for a value WAF cannot make sense of, the second for a well-formed reference to something WAF does not hold. The model does not state which one a corrupted ciphertext takes, so for that the requirement is recorded behavior only: WAF refuses an API key whose ciphertext was altered (same length, same alphabet, one character changed) with HTTP 400, error code WAFInvalidParameterException, and the message
    `Error reason: Your request in not valid., field: null, parameter: <APIKey>`
  whose FIXED text is exactly `Error reason: Your request in not valid., field: null, parameter: ` (including AWS's own typo "in not valid" and the literal `null` for the absent field) and whose only VARIABLE part is the rejected APIKey value taken verbatim from the request, appended at the end with nothing following it. The issued (unaltered) key keeps decrypting to its token domains and original CreationTimestamp, and the altered value is never listed by ListAPIKeys — i.e. the refusal is a pure read-side rejection.
  Emulator: the replayed check reports the altered key refused with error code 'WAFNonexistentItemException' at HTTP 400 — the right status and the right family (client), but the wrong error code, and therefore also the wrong message (the generic nonexistent-item sentence from `crate::state::nonexistent_item_exception()` instead of the malformed-key sentence that echoes the rejected value). The handler's own comments state the intended split, but its first guard only tests the APIKey's SHAPE (`crate::state::is_api_key_shaped`, i.e. length/`\S` pattern) before the store lookup, so an altered ciphertext still passes the shape test, misses `crate::state::invalid_key_format_exception`, reaches `state.api_key(&scope, &api_key)`, finds nothing and falls out as the nonexistent item.
  Why: a client branches on the error code. On real WAF, WAFInvalidParameterException tells it the key material it holds is corrupt or was tampered with (stop, re-issue the key, surface the rejected value from the message); WAFNonexistentItemException is a documented "might just need to wait a few minutes ... for changes to propagate" condition, so a client that honours WAF's own guidance retries a key that will never decrypt, and an integration test asserting on the malformed-key class fails against the emulator. Any caller parsing the refusal for the rejected parameter value also finds it absent.
  Fix: the GetDecryptedAPIKey handler's pre-lookup guard in services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/get_decrypted_api_key.rs (lines 191-216) together with the key codec it calls in src/state.rs — the invalid-parameter test must be "the value DECODES/decrypts to a key this service minted" (i.e. run `decrypt_api_key`/authenticity check before the store lookup) rather than only `is_api_key_shaped`, and emit `invalid_key_format_exception(&input.api_key)` for a value that fails it, reserving WAFNonexistentItemException for a value that decrypts cleanly but names no key in that scope. Note this interacts with the already-open issue 20261208T133833Z-wafv2-4-net-new-causes-createapikey-key-payload.md (cause 1 there: CreateAPIKey returns random bytes rather than an encoding of the key record) — a key value that carries no decodable payload leaves nothing for this guard to verify; that issue does not own this check or this refusal class.
  Traces: wafv2.apikey-decrypt-altered-ciphertext-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 231/240 passed; service heading `### wafv2`.

[mismatch] wafv2.apikey-decrypt-altered-ciphertext-rejected
  File check_wafv2_apikey_decrypt_altered_ciphertext_rejected.py, line 86, in run:
    assert (code, status) == ("WAFInvalidParameterException", 400)
  AssertionError: an altered key was refused with 'WAFNonexistentItemException' (HTTP 400), expected WAFInvalidParameterException (HTTP 400)

The check's sequence, all of which precedes the failing assertion and passes: CreateAPIKey(Scope=REGIONAL, TokenDomains=[<a domain>]) returns a key matching `^\S{1,2048}$`; GetDecryptedAPIKey on that key returns TokenDomains == [<that domain>]. It then replaces the key's middle character (same length, same alphabet) and calls GetDecryptedAPIKey on the altered value, expecting a refusal with code WAFInvalidParameterException, HTTP 400 and a message that is the fixed prefix `Error reason: Your request in not valid., field: null, parameter: ` followed by exactly the rejected key and nothing more (the check's constant _ALTERED_KEY_PREFIX, with the message length asserted as len(prefix)+len(key)). The emulator answers code WAFNonexistentItemException at 400, so the message assertion is never reached — it will also fail until the handler emits the malformed-key sentence.

Model evidence used: GetDecryptedAPIKey input {Scope required enum, APIKey required @length 1..2048 @pattern "\\S"}; modeled errors include WAFInvalidParameterException (client, 400, members message/Field/Reason/Parameter) and WAFNonexistentItemException (client, 400, member Message) as distinct error shapes.

Code evidence: services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/get_decrypted_api_key.rs line 191 `if !crate::state::is_api_key_shaped(&input.api_key)` (shape-only test) -> line 211 `let Some(entry) = state.api_key(&input.scope, &input.api_key) else` -> line 212 WAFNonexistentItemException. No decryption/authenticity check runs before the store lookup, although the module docs at lines 10-16 describe exactly that split.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a wafv2 client at it (Scope REGIONAL).
2. CreateAPIKey(Scope='REGIONAL', TokenDomains=['<any>.example.com']) and keep the returned APIKey K.
3. GetDecryptedAPIKey(Scope='REGIONAL', APIKey=K) — succeeds, returning TokenDomains ['<any>.example.com'].
4. Build K' from K by replacing its middle character with a different character of the same alphabet (same length). Call GetDecryptedAPIKey(Scope='REGIONAL', APIKey=K').
   Observed: HTTP 400 with error code WAFNonexistentItemException and the generic nonexistent-item message.
   Expected: HTTP 400 with error code WAFInvalidParameterException and message `Error reason: Your request in not valid., field: null, parameter: ` + K' (fixed prefix exactly as written, including "in not valid" and `null`; the trailing value is the rejected APIKey from the request).
5. Re-run GetDecryptedAPIKey(Scope='REGIONAL', APIKey=K) and ListAPIKeys(Scope='REGIONAL'): the issued key must still decrypt with an unchanged CreationTimestamp and be listed exactly once, and K' must not be listed (these already hold and must keep holding after the fix).
6. Or replay the check id in trace_ids.
