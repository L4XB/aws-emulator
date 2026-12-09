Issue-Source: trace-sweep-divergence
Issue-Trace: kms-describe-key-malformed-arn-not-found
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-describe-key-malformed-arn-not-found kms-ml-kem-encapsulate-then-decapsulate-recovers-shared-secret kms-create-key-policy-size-bounds kms-generate-data-key-pair-key-pair-spec-values
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|DescribeKey|4xx->4xx|$.__type
Issue-Key: kms|DescribeKey|4xx->4xx|$.message
Issue-Key: kms|DescribeKey|4xx->2xx|$.__type
Issue-Key: kms|DescribeKey|4xx->2xx|$.message
Issue-Key: kms|DescribeKey|4xx->2xx|status
Issue-Key: kms|DescribeKey|2xx->2xx|$.KeyMetadata.CustomerMasterKeySpec
Issue-Key: kms|CreateKey|2xx->4xx|$.KeyMetadata
Issue-Key: kms|CreateKey|2xx->4xx|status
Issue-Key: kms|GenerateDataKeyPair|4xx->2xx|$.__type
Issue-Key: kms|GenerateDataKeyPair|4xx->2xx|$.message
Issue-Key: kms|GenerateDataKeyPair|4xx->2xx|status
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# KMS key-identifier and key-spec handling answers the wrong status, error class and metadata (5 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeKey

## Description
Five net-new root causes where the emulator does not merely word a refusal differently but returns the WRONG HTTP status, the WRONG error class, or omits a modeled response member. Unlike the message-text bundles, a client cannot work around these: it branches on the status and the error code.

Cause 1 of 5: DescribeKey with a syntactically well-formed ARN that is not a KMS key ARN is refused as the wrong error class. AWS: Smithy — `DescribeKey.KeyId` targets `KeyIdType` and DescribeKey models both `NotFoundException` and `InvalidArnException`. For an ARN of another service (an `arn:aws:iam::<account>:role/<name>`), the recording shows KMS answering HTTP 400 with `__type` `NotFoundException` and message `Invalid arn <token>` — fixed text `Invalid arn `, variable part the element of the supplied ARN that makes it unresolvable as a KMS key (the service token, here `iam`). KMS treats a non-KMS ARN as an unresolvable key identifier, not as a malformed ARN. Emulator: HTTP 400 with `__type` `InvalidArnException` and `The specified ARN is not valid: <arn>.` Why: a client that retries or provisions on NotFound, and reports InvalidArn as a caller bug, takes the wrong branch for every cross-service ARN it passes as a key id; the error code is part of the contract. Fix: the key-identifier resolver shared by DescribeKey — ARNs that parse but do not denote a KMS key in this account/partition must fall through to the not-found path rather than the ARN-syntax path. Traces: kms-describe-key-malformed-arn-not-found#task#3.

Cause 2 of 5: DescribeKey ACCEPTS a key ARN from another partition and answers 200. AWS: the same recording shows an `arn:aws-cn:...` key identifier refused with HTTP 400, `__type` `NotFoundException`, message `Invalid arn aws-cn` — same template as cause 1 with the partition as the variable part. A key in another partition cannot exist in this endpoint's partition. Emulator: HTTP 200 with a key-metadata body, i.e. it resolves the foreign-partition ARN to a local key. Why: this is the most damaging of the five — a caller that mistakenly targets another partition is told the key exists, and subsequent crypto operations silently run against the wrong key instead of failing fast. Fix: the key-identifier resolver must compare the ARN's partition (and region/account) with the endpoint's before resolving, and reject a mismatch down the not-found path. Traces: kms-describe-key-malformed-arn-not-found#task#4.

Cause 3 of 5: DescribeKey omits `KeyMetadata.CustomerMasterKeySpec` for an ML-KEM key. AWS: Smithy — `KeyMetadata.CustomerMasterKeySpec` targets `CustomerMasterKeySpec` and is deprecated but still populated: the model states "The KeySpec and CustomerMasterKeySpec fields have the same value ... to avoid breaking changes, KMS supports both fields." The recording carries `CustomerMasterKeySpec: ML_KEM_768` beside `KeySpec`. Emulator: the member is absent from the 200 body (every other asserted KeyMetadata member matches). Hypothesis: the mirror of `KeySpec` into the deprecated member is driven by a list of specs that predates the ML_KEM additions. Why: SDKs and tools still built on the deprecated field read None and conclude the key has no spec, so spec-dependent logic (algorithm selection, policy checks) misbehaves for post-quantum keys only. Fix: the DescribeKey response projection / KeyMetadata serializer must mirror `KeySpec` into `CustomerMasterKeySpec` for every spec unconditionally. Traces: kms-ml-kem-encapsulate-then-decapsulate-recovers-shared-secret#task#2.

Cause 4 of 5: CreateKey REFUSES a key policy whose size is exactly at the limit. AWS: Smithy — `CreateKey.Policy` targets `PolicyType` `@length(min:1,max:131072)` with `@pattern(^[\u0009\u000A\u000D\u0020-\u00FF]+$)`, so a valid policy document padded with spaces up to the maximum is admissible; the recording returns HTTP 200 with full `KeyMetadata` (`KeySpec`/`CustomerMasterKeySpec` SYMMETRIC_DEFAULT, `KeyState` Enabled, `Origin` AWS_KMS, `KeyManager` CUSTOMER). Emulator: HTTP 400 and no `KeyMetadata` at all. Hypothesis: the policy-size check uses a bound below 131072, or rejects the trailing space padding the pattern explicitly admits. Why: an at-limit policy is a legitimate request — large policies are common — and the caller cannot create the key at all. Fix: the CreateKey input validation's policy rule (inclusive bound of 131072, whitespace-admitting pattern). Traces: kms-create-key-policy-size-bounds#task#1.

Cause 5 of 5: GenerateDataKeyPair ACCEPTS a `KeyPairSpec` the region does not support. AWS: Smithy — `GenerateDataKeyPair.KeyPairSpec` is a required `DataKeyPairSpec` member that includes `SM2`, and the operation can answer `UnsupportedOperationException` (client error, httpError 400, documented "a specified parameter is not supported or a specified resource is not valid for this operation"). The recording shows HTTP 400, `__type` `UnsupportedOperationException`, message `DataKeyPairSpec SM2 is not supported in this Region` — fixed text `DataKeyPairSpec `, ` is not supported in this Region`, variable part the requested spec. Emulator: HTTP 200, i.e. it generates an SM2 data key pair. Why: a client is handed key-pair material for an algorithm the emulated region does not offer, so a region-portability check that should fail passes, and the regional support surface is misreported. Fix: the GenerateDataKeyPair handler must gate the spec on the region's supported set after enum validation and raise UnsupportedOperationException. Traces: kms-generate-data-key-pair-key-pair-spec-values#task#5.

Note on status: the recorded NotFoundException refusals in causes 1-2 come back as HTTP 400 even though the model declares httpError 404 for `NotFoundException`; the recording is the requirement, so the target is 400 with `__type: NotFoundException`.

## Evidence
Cause 1 — kms-describe-key-malformed-arn-not-found#task#3, expected_status 400, actual_status 400:
  $.__type: expected 'NotFoundException', got 'InvalidArnException'
  $.message: expected 'Invalid arn iam', got 'The specified ARN is not valid: arn:aws:iam::<account>:role/<uuid>.'

Cause 2 — kms-describe-key-malformed-arn-not-found#task#4, expected_status 400, actual_status 200:
  status: expected 400, got 200
  $.__type: expected 'NotFoundException', got None
  $.message: expected 'Invalid arn aws-cn', got None

Cause 3 — kms-ml-kem-encapsulate-then-decapsulate-recovers-shared-secret#task#2, expected_status 200, actual_status 200:
  $.KeyMetadata.CustomerMasterKeySpec: expected 'ML_KEM_768', got None (member missing from the response)

Cause 4 — kms-create-key-policy-size-bounds#task#1, expected_status 200, actual_status 400:
  status: expected 200, got 400
  $.KeyMetadata: expected {AWSAccountId, Arn, CreationDate, CurrentKeyMaterialId, CustomerMasterKeySpec: 'SYMMETRIC_DEFAULT', Description: 'sim2real-probe kms policy at the length limit', Enabled: True, EncryptionAlgorithms: ['SYMMETRIC_DEFAULT'], KeyId, KeyManager: 'CUSTOMER', KeySpec: 'SYMMETRIC_DEFAULT', KeyState: 'Enabled', KeyUsage: 'ENCRYPT_DECRYPT', MultiRegion: False, Origin: 'AWS_KMS'}, got None

Cause 5 — kms-generate-data-key-pair-key-pair-spec-values#task#5, expected_status 400, actual_status 200:
  status: expected 400, got 200
  $.__type: expected 'UnsupportedOperationException', got None
  $.message: expected 'DataKeyPairSpec SM2 is not supported in this Region', got None

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): DescribeKey errors include NotFoundException (client, httpError 404) and InvalidArnException (client, httpError 400); KeyMetadata.CustomerMasterKeySpec is modeled (deprecated, documented to carry the same value as KeySpec); PolicyType {length 1..131072, pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$}; GenerateDataKeyPair.KeyPairSpec required, DataKeyPairSpec includes SM2; UnsupportedOperationException (client, httpError 400).

## Steps to Reproduce
1. kms:DescribeKey(KeyId="arn:aws:iam::<account>:role/<any-name>") — the emulator answers InvalidArnException 'The specified ARN is not valid: <arn>.'; AWS answers 400 NotFoundException with the 'Invalid arn <token>' body. Fixture kms-describe-key-malformed-arn-not-found#task#3.
2. kms:DescribeKey(KeyId="arn:aws-cn:kms:<region>:<account>:key/<any-id>") — the emulator answers 200 with KeyMetadata; AWS answers 400 NotFoundException. Fixture kms-describe-key-malformed-arn-not-found#task#4.
3. kms:CreateKey(KeySpec="ML_KEM_768", KeyUsage="ENCAPSULATE_DECAPSULATE"), then kms:DescribeKey on it — KeyMetadata carries KeySpec but no CustomerMasterKeySpec. Fixture kms-ml-kem-encapsulate-then-decapsulate-recovers-shared-secret#task#2.
4. kms:CreateKey(Description=<any>, Policy=<a valid key policy space-padded to exactly 131072 characters>) — the emulator answers 400 with no KeyMetadata; AWS creates the key and answers 200. Fixture kms-create-key-policy-size-bounds#task#1.
5. kms:GenerateDataKeyPair(KeyId=<any symmetric key>, KeyPairSpec="SM2") — the emulator answers 200 with key-pair material; AWS answers 400 UnsupportedOperationException 'DataKeyPairSpec SM2 is not supported in this Region'. Fixture kms-generate-data-key-pair-key-pair-spec-values#task#5.
Re-replay the whole bundle: kms-describe-key-malformed-arn-not-found#task#3 plus the four fixture#step tokens in Issue-Trace-Ids.
