Issue-Source: trace-sweep-divergence
Issue-Trace: iot-account-configuration-inspection
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-account-configuration-inspection iot-describe-account-encryption-configuration iot-describe-encryption-configuration-default
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|DescribeEncryptionConfiguration|2xx->2xx|$.configurationDetails
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: a98024774c875874c3399b8934486c99bd4f7a90

# iot DescribeEncryptionConfiguration always emits configurationDetails, which AWS omits for the default configuration

> _Note: this issue was identified against the code base at commit `a98024774c875874c3399b8934486c99bd4f7a90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEncryptionConfiguration

## Description
Cause 1 of 1: DescribeEncryptionConfiguration unconditionally returns a `configurationDetails` structure on the default (AWS-owned-key) account encryption configuration, where AWS returns no such member at all.

AWS: Smithy (com.amazonaws.iot#DescribeEncryptionConfiguration, GET /encryption-configuration, 200) models the output as encryptionType / kmsKeyArn / kmsAccessRoleArn / configurationDetails / lastModifiedDate, all OPTIONAL — none is @required and the structure has no default. `configurationDetails` targets ConfigurationDetails, documented as "The encryption configuration details that include the status information of the Key Management Service (KMS) key and the KMS access role", whose `configurationStatus` (enum ConfigurationStatus: HEALTHY | UNHEALTHY) is documented as "The health status of KMS key and KMS access role. If either KMS key or KMS access role is UNHEALTHY, the return value will be UNHEALTHY. To use a customer managed KMS key, the value of configurationStatus must be HEALTHY." The member therefore describes the health of a CUSTOMER-MANAGED key plus its access role; an account that has never called UpdateEncryptionConfiguration has neither, and the recorded responses confirm it: for the untouched default configuration AWS answers 200 with `configurationDetails` ABSENT from the JSON body (recorded behavior; the model states nothing beyond the member being optional).

Emulator: answers 200 but always serializes `configurationDetails` as {"configurationStatus": "HEALTHY"} — replay reports `$.configurationDetails: type_mismatch (expected None, got {'configurationStatus': 'HEALTHY'})` on three independent fixtures that each read the account's default encryption configuration. Status and every other member match; only this member is unsolicited.

Why: a client that uses the presence of `configurationDetails` to decide whether the account has a customer-managed KMS key configured — which is exactly what the member documents — concludes against the emulator that one is configured and healthy on a brand-new account. Deserializers in typed SDKs surface a populated Option/struct where AWS leaves it empty, so conditional logic ("if details are present, report/validate KMS health") takes the wrong branch, and assertions that the default configuration carries no KMS health block fail. Hypothesis: the handler builds the response from a state record that initialises the health block eagerly rather than only when a KMS key and access role have been set.

Fix: the DescribeEncryptionConfiguration handler/serializer in the iot service crate (and the encryption-configuration state it reads): emit `configurationDetails` only when a customer-managed KMS key / access role has actually been configured for the account (i.e. after UpdateEncryptionConfiguration), and omit the member entirely for the default AWS-owned-key configuration instead of synthesising a HEALTHY status. The status value itself, when the member IS emitted, must reflect the health of the configured key and role rather than being a constant.

No open issue covers this operation; the adjacent open iot issues (20261212T145439Z-iot-response-text-the-emulator-authors-itself-diverges.md, 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md) concern emulator-authored error/status TEXT, not an unsolicited output member on a successful read.

Traces: iot-account-configuration-inspection#task#1 (representative), plus the same cluster's iot-describe-account-encryption-configuration#task#1 and iot-describe-encryption-configuration-default#task#1.

## Evidence
Fixture iot-account-configuration-inspection, step task#1, operation DescribeEncryptionConfiguration (GET /encryption-configuration).
Expected (recorded AWS): HTTP 200, JSON body WITHOUT a `configurationDetails` member.
Actual (emulator): HTTP 200, body containing `"configurationDetails": {"configurationStatus": "HEALTHY"}`.
Replay detail: `$.configurationDetails: type_mismatch (expected None, got {'configurationStatus': 'HEALTHY'})`.
Divergence key: service=iot|DescribeEncryptionConfiguration|status=200->200|keys=$.configurationDetails.
Cluster size 3 (affected_count=3): iot-account-configuration-inspection#task#1, iot-describe-account-encryption-configuration#task#1, iot-describe-encryption-configuration-default#task#1 — all three read the account's default, never-updated encryption configuration, so the unsolicited member is emitted for every default-state read rather than being fixture-specific.
Model basis: smithy_query operation=DescribeEncryptionConfiguration (all output members optional) and shape=ConfigurationDetails,ConfigurationStatus (member documents KMS key + KMS access role health; enum values HEALTHY, UNHEALTHY).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Against a fresh account state that has never called UpdateEncryptionConfiguration, issue GET /encryption-configuration (iot DescribeEncryptionConfiguration), e.g. `aws iot describe-encryption-configuration`.
3. Observe the 200 response body contains `"configurationDetails": {"configurationStatus": "HEALTHY"}`.
4. The recorded AWS response for the same default configuration returns 200 with no `configurationDetails` member at all — see fixture iot-account-configuration-inspection step task#1 (also iot-describe-account-encryption-configuration#task#1 and iot-describe-encryption-configuration-default#task#1).
