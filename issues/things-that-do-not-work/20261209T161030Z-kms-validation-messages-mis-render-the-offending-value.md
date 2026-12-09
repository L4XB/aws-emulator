Issue-Source: trace-sweep-divergence
Issue-Trace: kms-describe-custom-key-stores-marker-length-bounds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-describe-custom-key-stores-marker-length-bounds kms-list-grants-grant-id-length-bound kms-verify-mac-mac-length-bounds kms-verify-signature-length-bound kms-cancel-key-deletion-key-id-length-bounds kms-create-key-policy-size-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|DescribeCustomKeyStores|4xx->4xx|$.message
Issue-Key: kms|ListGrants|4xx->4xx|$.message
Issue-Key: kms|VerifyMac|4xx->4xx|$.message
Issue-Key: kms|Verify|4xx->4xx|$.message
Issue-Key: kms|CancelKeyDeletion|4xx->4xx|$.message
Issue-Key: kms|CreateKey|4xx->4xx|$.message
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# KMS validation messages mis-render the offending value and mis-order multi-member violations (7 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCustomKeyStores

## Description
Seven net-new root causes in the BODY of KMS's `ValidationException` text. In every one the status (400) and the error code are already right and only $.message diverges. They share one fault area: how the aggregate `<n> validation error(s) detected: ...` text renders the offending value, and in what order it concatenates violations that come from DIFFERENT request members. The aggregate text is a requirement: `<n> validation error(s) detected: ` then, per violation, `Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <bound>` (or `greater than or equal to`, or `Member must have value less/greater than or equal to <bound>` for numerics), joined by `; `. Fixed text is everything outside the angle brackets; the variable parts are the count, the offending value taken from the request, the member name and the bound taken from the model.

Cause 1 of 7: DescribeCustomKeyStores orders the two violations by the wrong member. AWS: Smithy — `Marker` targets `MarkerType` `@length(min:1,max:1024)` and `Limit` targets `LimitType` `@range(min:1,max:1000)`; for a request breaking both, the recorded order is `marker` FIRST, then `limit` (recorded behavior only for the ordering rule; the pattern across the corpus is that the string member precedes the numeric `limit`). Emulator: emits `limit` first, then `marker`. Why: a client that reports "the first validation error" to a user names the wrong request member, and the refusal text matches no AWS response. Fix: the shared aggregate-violation builder — violations from different members must be concatenated in AWS's member order, not in the order the handler happens to check them. Traces: kms-describe-custom-key-stores-marker-length-bounds#task#2 (also #task#3).

Cause 2 of 7: the SAME DescribeCustomKeyStores message truncates the offending value. AWS: the value is embedded VERBATIM and in full, however long it is — the 1025-character marker appears complete between the quotes. Emulator: prints a prefix then `... [1025 bytes]` inside the quotes, i.e. `Value 'mmmm...mmm... [1025 bytes]' at 'marker' ...`. Why: the quoted value is what tells a client WHICH input was rejected; a client that echoes it, logs it or re-submits a corrected value gets a synthetic `... [N bytes]` marker string that was never in its request, and the byte count is emulator-authored text AWS never emits. Fix: the value-rendering helper of the same builder must not elide long string values. Traces: same step as cause 1, kms-describe-custom-key-stores-marker-length-bounds#task#2.

Cause 3 of 7: ListGrants orders the two violations by the wrong member, exactly as cause 1. AWS: Smithy — `GrantId` targets `GrantIdType` `@length(min:1,max:128)`, `Limit` targets `LimitType` `@range(min:1,max:1000)`; the recorded order is `grantId` first, then `limit`. Emulator: `limit` first. Why/Fix: as cause 1 — this is the same cross-cutting ordering rule reached through a second operation, so closing cause 1 without re-replaying this step can leave it diverging. Traces: kms-list-grants-grant-id-length-bound#task#4.

Cause 4 of 7: VerifyMac renders a BLOB value where AWS renders none. AWS: for a blob member over its length bound, the recorded text omits the value entirely and reads `1 validation error detected: Value at 'mac' failed to satisfy constraint: Member must have length less than or equal to 6144` — i.e. for blob members the fixed text is `Value at '<member>' ...` with no quoted value (recorded behavior only; the Smithy model states the bound, not the rendering). Emulator: inserts a size description, `Value '6145 bytes' at 'mac' ...`. Why: the string `'6145 bytes'` is emulator-authored text; a client matching AWS's blob refusal wording, or extracting the quoted value, sees a value where AWS deliberately prints none. Fix: the value-rendering helper — blob members render as `Value at '<member>'`. Traces: kms-verify-mac-mac-length-bounds#task#5 (also #task#6).

Cause 5 of 7: Verify renders the `signature` blob value the same wrong way. AWS: `1 validation error detected: Value at 'signature' failed to satisfy constraint: Member must have length less than or equal to 6144`. Emulator: `Value '6145 bytes' at 'signature' ...`. Why/Fix: as cause 4, reached through a second operation and member. Traces: kms-verify-signature-length-bound#task#5.

Cause 6 of 7: CancelKeyDeletion's over-length `keyId` refusal text diverges. AWS: Smithy — `CancelKeyDeletion.KeyId` targets `KeyIdType` `@length(min:1,max:2048)`; the recorded message embeds the whole over-length key identifier verbatim between the quotes in the standard aggregate form. Emulator: $.message differs from the recorded text at the same 400 status. Hypothesis: the same long-string elision as cause 2 (the recorded value is a multi-kilobyte run of one character, the shape that triggers the `... [N bytes]` rendering). Why/Fix: as cause 2. Traces: kms-cancel-key-deletion-key-id-length-bounds#task#3 (also #task#5).

Cause 7 of 7: CreateKey's over-length `policy` refusal text diverges. AWS: Smithy — `CreateKey.Policy` targets `PolicyType` `@length(min:1,max:131072)` with `@pattern(^[\u0009\u000A\u000D\u0020-\u00FF]+$)`; the recorded message embeds the whole policy document verbatim between the quotes, including its trailing space padding. Emulator: $.message differs from the recorded text at the same 400 status. Hypothesis: the same long-string elision as cause 2. Why/Fix: as cause 2 — and note the rendering must preserve the value's whitespace, since the pattern admits spaces. Traces: kms-create-key-policy-size-bounds#task#3 (also #task#4).

Related but NOT covering: the open issue "kms custom-key-store id validation messages diverge" (20261209T092330Z) covers clause ordering BETWEEN RULES ON ONE MEMBER (pattern before length) and the stripping of pattern anchors. It does not address ordering across different members, long-value elision, or blob value rendering, so none of these seven causes is covered by it.

## Evidence
All seven clusters are verdict=mismatch, expected_status 400, actual_status 400, diverging key $.message.

Causes 1+2 — kms-describe-custom-key-stores-marker-length-bounds#task#2 (marker = 1025 'm' chars, limit = 1001):
  expected: "2 validation errors detected: Value 'mmmm…<1025 chars verbatim>…mmm' at 'marker' failed to satisfy constraint: Member must have length less than or equal to 1024; Value '1001' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 1000"
  actual:   "2 validation errors detected: Value '1001' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 1000; Value 'mmmm…mmm... [1025 bytes]' at 'marker' failed to satisfy constraint: Member must have length less than or equal to 1024"
  Two divergences in one message: the per-member clause ORDER is inverted, and the marker value is elided to a prefix plus the emulator-authored suffix "... [1025 bytes]".

Cause 3 — kms-list-grants-grant-id-length-bound#task#4 (grantId = 129 chars, limit = 0):
  expected: "2 validation errors detected: Value '0f0f…0f0' at 'grantId' failed to satisfy constraint: Member must have length less than or equal to 128; Value '0' at 'limit' failed to satisfy constraint: Member must have value greater than or equal to 1"
  actual:   "2 validation errors detected: Value '0' at 'limit' failed to satisfy constraint: Member must have value greater than or equal to 1; Value '0f0f…0f0' at 'grantId' failed to satisfy constraint: Member must have length less than or equal to 128"
  (Here the 129-char value IS printed in full by both sides — only the ordering diverges.)

Cause 4 — kms-verify-mac-mac-length-bounds#task#5 (mac = 6145 bytes):
  expected: "1 validation error detected: Value at 'mac' failed to satisfy constraint: Member must have length less than or equal to 6144"
  actual:   "1 validation error detected: Value '6145 bytes' at 'mac' failed to satisfy constraint: Member must have length less than or equal to 6144"

Cause 5 — kms-verify-signature-length-bound#task#5 (signature = 6145 bytes):
  expected: "1 validation error detected: Value at 'signature' failed to satisfy constraint: Member must have length less than or equal to 6144"
  actual:   "1 validation error detected: Value '6145 bytes' at 'signature' failed to satisfy constraint: Member must have length less than or equal to 6144"

Cause 6 — kms-cancel-key-deletion-key-id-length-bounds#task#3: replay verdict mismatch on $.message only; expected text begins "1 validation error detected: Value 'ffffffff…" with the full over-length keyId embedded verbatim (the recorded expectation runs past the replay report's detail cap). The emulator's body differs at the same 400 status.

Cause 7 — kms-create-key-policy-size-bounds#task#3 (also #task#4): replay verdict mismatch on $.message only; expected text begins "1 validation error detected: Value '{\"Version\":\"2012-10-17\",\"Statement\":[{\"Sid\":\"AccountRootAdministers\",…}]<space padding>" with the whole policy document embedded verbatim (likewise past the detail cap). The emulator's body differs at the same 400 status.

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): MarkerType {length 1..1024}; LimitType {range 1..1000}; GrantIdType {length 1..128}; PolicyType {length 1..131072, pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$}; KeyIdType {length 1..2048}; VerifyMac.Mac and Verify.Signature are blobs bounded at 6144.

## Steps to Reproduce
With client-side parameter validation disabled so the oversized values reach the wire:
1. kms:DescribeCustomKeyStores(Marker="m"*1025, Limit=1001) — read Error.Message: the limit clause comes first (AWS puts marker first) and the marker value is printed as a prefix plus "... [1025 bytes]" instead of verbatim. Fixture kms-describe-custom-key-stores-marker-length-bounds#task#2.
2. kms:ListGrants(KeyId=<any key>, GrantId="0f"*64+"0", Limit=0) — the limit clause precedes the grantId clause. Fixture kms-list-grants-grant-id-length-bound#task#4.
3. kms:VerifyMac(KeyId=<any HMAC key>, Message=<any>, MacAlgorithm="HMAC_SHA_256", Mac=<6145 bytes>) — the message quotes "'6145 bytes'" where AWS prints no value. Fixture kms-verify-mac-mac-length-bounds#task#5.
4. kms:Verify(KeyId=<any signing key>, Message=<any>, SigningAlgorithm=<any>, Signature=<6145 bytes>) — same rendering defect on 'signature'. Fixture kms-verify-signature-length-bound#task#5.
5. kms:CancelKeyDeletion(KeyId="f"*2049) — compare Error.Message against the recorded body. Fixture kms-cancel-key-deletion-key-id-length-bounds#task#3.
6. kms:CreateKey(Policy=<a valid key policy space-padded past 131072 chars>, Description=<any>) — compare Error.Message against the recorded body. Fixture kms-create-key-policy-size-bounds#task#3.
Re-replay the whole bundle: kms-describe-custom-key-stores-marker-length-bounds#task#2 plus the five fixture#step tokens in Issue-Trace-Ids.
