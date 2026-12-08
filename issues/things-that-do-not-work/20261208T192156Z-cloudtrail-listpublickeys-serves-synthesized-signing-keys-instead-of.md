Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-lookup-events-and-public-keys
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-lookup-events-and-public-keys
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|ListPublicKeys|2xx->2xx|$.PublicKeyList[*]
Issue-Commit: a914dc9d5af40d11f7c7c36293a997bfb5a62af6

# cloudtrail ListPublicKeys serves synthesized signing keys instead of the Region's real digest-signing key set

> _Note: this issue was identified against the code base at commit `a914dc9d5af40d11f7c7c36293a997bfb5a62af6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPublicKeys

## Description
Cause 1 of 1: ListPublicKeys answers 200 with the right shape but with public keys the emulator INVENTS, so not one of the key pairs the real Region reports for the requested window is present in the answer (fixture cloudtrail-lookup-events-and-public-keys, step task#2).

AWS: ListPublicKeys "Returns all public keys whose private keys were used to sign the digest files within the specified time range" for the Region the call is made in. Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json): ListPublicKeys input {StartTime: Date, EndTime: Date, NextToken: String}, output {PublicKeyList: list<PublicKey>, NextToken}; PublicKey = {Value: blob, "The DER encoded public key value in PKCS#1 format"; Fingerprint: String, "The fingerprint of the public key"; ValidityStartTime/ValidityEndTime: Date}; errors InvalidTimeRangeException/InvalidTokenException/OperationNotPermittedException/UnsupportedOperationException (all HTTP 400). The model does not publish the key material, the rotation instants or the validity span, so for those the recording is the only authority (recorded behavior only): the recorded 200 carries four PublicKey entries whose Value is the Region's actual published PKCS#1 key material, whose Fingerprint is the hex digest of that Value (the identifier a digest file records the signing key by), and each of whose ValidityEndTime is exactly its own ValidityStartTime + 2,592,000 s (30 days). In the recording the four concurrently valid pairs are minted within a second of one another (ValidityStartTime 1703797626 and 1703797625 on two of them) — that near-simultaneity is recorded behavior only, not a modelled rule.

Emulator: the handler derives everything instead of serving a key set. Each Value is a synthetic 2048-bit RSA modulus produced by SHA-256 counter mode over "<region>:<mint-instant>:<block>", each Fingerprint is the MD5 of that synthetic DER, and the mint instants come from a synthetic schedule anchored at the API-version date with a fixed cadence (validity span / 4) plus a per-Region SHA-256 offset. The result is that every element of the recorded list is absent: replay reports $.PublicKeyList[0] .. $.PublicKeyList[3] as missing — e.g. expected {Fingerprint b55a1d48a635eaf6fe19e86747f1c8af, ValidityStartTime 1703797626, ValidityEndTime 1706389626, Value MIIBCgKCAQEA2M1Y4jLocveQ...}, got {Fingerprint fb1a5d84512edeeca638592e82574cd7, ValidityStartTime 1702050726, ValidityEndTime 1704642726, Value MIIBCgKCAQEAoQsICne9BcPn...}. The emulator's own four entries are also spread days apart (ValidityStartTime 1702050726 vs 1702158199, ~1.24 days) where the recorded pairs are seconds apart; the 30-day span itself is reproduced correctly. Status and error code are not at issue here: 200 expected, 200 returned, no error message involved. The particular fingerprints, moduli and instants quoted above are one run's values filling the template, not the requirement — the requirement is that the keys reported for a window are the Region's real digest-signing pairs with their real validity windows, so that the same window always answers the same pairs a recording shows.

Why: validating a CloudTrail digest file is exactly this call's purpose — a client (e.g. `aws cloudtrail validate-logs`, or any digest verifier) reads the signing key's fingerprint out of the digest file, looks that fingerprint up in the ListPublicKeys answer for the digest's time range, and verifies the digest signature with the matching DER key. Against the emulator no fingerprint from any recorded digest is ever present and no synthetic modulus verifies a real signature, so digest validation fails to find a key at all and cannot complete; a client that keys a cache or an audit report off (Fingerprint, ValidityStartTime) also sees a key set that changes with the emulator's own clock-derived schedule rather than the Region's.

Fix: the ListPublicKeys handler's key derivation — services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/list_public_keys.rs (keys_in_window / validity_start_millis / rotation_offset_millis / key_of / modulus_of / fingerprint_of). The window selection, the 30-day span and the overlap semantics are already right; what must change is the source of the pairs: report the Region's recorded key set (DER Value, its fingerprint, its recorded validity start/end) for every pair whose validity range overlaps [StartTime, EndTime], instead of synthesizing moduli and mint instants from a hash of the Region and a cadence anchored at the API-version date. Hypothesis: the synthetic schedule was chosen because the model publishes no rotation instants; a Region-keyed table of the recorded pairs, still filtered by the existing overlap test, keeps the derivation-free parts intact.

Traces: cloudtrail-lookup-events-and-public-keys#task#2 (ListPublicKeys, expected 200, actual 200, mismatch on $.PublicKeyList[0..3]).

## Evidence
Fixture cloudtrail-lookup-events-and-public-keys, step task#2, operation ListPublicKeys, verdict mismatch, expected_status 200, actual_status 200.

Expected (recorded AWS answer), first two of four PublicKeyList entries:
  [0] Fingerprint=b55a1d48a635eaf6fe19e86747f1c8af, ValidityStartTime=1703797626, ValidityEndTime=1706389626, Value=MIIBCgKCAQEA2M1Y4jLocveQPbp3tCJbj3qbOUxmmLnYoDrK5QQbSSIwLsiMN8r6T7avsUf0ZCG8upCivSS/x5svHXRcJkvT5Drb3KjN+AzfwD6SJ5NXeR0LGgCKFqF7xi/geTZQv7SyVuxm2sCV28nhe5xxev/5I/AxCwijSVTIK+w6cpuz2s/0...
  [1] Fingerprint=5d6afd740efeabd819d3b0abb1a371ac, ValidityStartTime=1703797625, ValidityEndTime=1706389625, Value=MIIBCgKCAQEAn3c3U8kWbmuyyDez93/DOE+DWGT/L6beafDrBQK6GbSNLQOwuQH2qlIJQxVvDea2s+3QDzvkcN5Y2OuviYZoI+uMXa/OM4QlEHr6LRN+6/vVhtpOQTl87taqbKXx/SN7h/9P91/ujSJrpG94CAY3DOYAFEDtGH//pL6DSgCLN765...

Actual (emulator):
  [0] Fingerprint=fb1a5d84512edeeca638592e82574cd7, ValidityStartTime=1702050726, ValidityEndTime=1704642726, Value=MIIBCgKCAQEAoQsICne9BcPnFdEnDf5h8LV//0aSPXmbg9u29Jyim5baO/lcmWU3A8+hL0PSMPsy+8pZdb2sv40bZgBPGU0sijf2oHDRC1VHFkzWqJXlkcx2j7qvh8G6j+khc4C9PTOsCV2KfVQTsqnAvHOJyEplxA2vku37pN1DX5Z/difGmM+Y...
  [1] Fingerprint=5d6afd... absent; instead ValidityStartTime=1702158199, ValidityEndTime=1704750199, Value=MIIBCgKCAQEA6i2brut8LL4tsWP7GzaWjTCKqmUmlVKLJsJEj+/1uhkqPiJ3mJhsIowN0v2cRVzPsJVNLNkpGjuC06baRCdNQSYY6jsOs0zAjwl9V4UPMA/xLaumcX4iX0vDdX6jwshvMdZ+ne4eZOUPZQTzy8/OExM3VxCqci5d0JqHg6IAx6vn...

Divergence key: service=cloudtrail|ListPublicKeys|status=200->200|keys=$.PublicKeyList[0],$.PublicKeyList[1],$.PublicKeyList[2],$.PublicKeyList[3]

Source of the synthetic values, for orientation only (not a patch): services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/list_public_keys.rs lines 235-259 (KEY_SCHEDULE_START_MILLIS / KEY_VALIDITY_SPAN_MILLIS / KEY_ROTATION_CADENCE_MILLIS), 313-335 (validity_start_millis / rotation_offset_millis) and 406-434 (modulus_of / fingerprint_of).

Shape, status and member set match; the divergence is confined to which key pairs are reported and their validity instants. No per-run value (request id, clock time of the call) is part of this claim.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture cloudtrail-lookup-events-and-public-keys, step task#2 (CloudTrail ListPublicKeys over the fixture's StartTime/EndTime window).
2. Compare $.PublicKeyList against the recorded answer: the recorded four PublicKey entries (Fingerprint/Value/ValidityStartTime/ValidityEndTime) are all absent, and four emulator-derived entries appear in their place.
3. Equivalently, by hand: call ListPublicKeys twice with the same StartTime/EndTime. The emulator answers the same four synthetic keys both times (it is deterministic), but none of their Fingerprint values is any fingerprint a recorded CloudTrail digest file names, and their ValidityStartTime values sit on the emulator's hash-derived rotation schedule (days apart) rather than at the Region's recorded mint instants (seconds apart, 30-day spans).
