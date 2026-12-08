Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-field-level-encryption-config
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-get-field-level-encryption-config|run#26|AssertionError|assert fwd_qa is True, f"expected ForwardWhenQueryArgProfileIsUnknown True, got {fwd_qa!r}"
Issue-Commit: 998b08cce78e1b5dc0230333f2630e546a06dd13

# CreateFieldLevelEncryptionConfig stores ForwardWhenQueryArgProfileIsUnknown verbatim instead of forcing it True when QueryArgProfiles is non-empty

> _Note: this issue was identified against the code base at commit `998b08cce78e1b5dc0230333f2630e546a06dd13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFieldLevelEncryptionConfig

## Description
Cause 1 of 1: the field-level-encryption config's QueryArgProfileConfig.ForwardWhenQueryArgProfileIsUnknown is persisted and read back exactly as the create sent it, instead of the value CloudFront actually stores. Failing check: cloudfront.op-contract-get-field-level-encryption-config.

AWS: Smithy (com.amazonaws.cloudfront) models QueryArgProfileConfig.ForwardWhenQueryArgProfileIsUnknown as a required boolean and FieldLevelEncryptionConfig as the stored shape returned by GetFieldLevelEncryptionConfig; the model states no coercion rule, so this is recorded behavior only. The recording shows that when CreateFieldLevelEncryptionConfig is sent QueryArgProfileConfig with a NON-EMPTY QueryArgProfiles (Quantity >= 1) and ForwardWhenQueryArgProfileIsUnknown=false, the stored config CloudFront returns from GetFieldLevelEncryptionConfig carries ForwardWhenQueryArgProfileIsUnknown=true — CloudFront normalises the flag to true whenever a query-arg-to-profile mapping exists, whatever the create requested. The rest of the stored config in the recording round-trips unchanged (CallerReference, Comment, the QueryArgProfiles item naming the created profile id, and ContentTypeProfileConfig.ForwardWhenContentTypeIsUnknown=true), and the response carries a non-empty ETag.

Emulator: GetFieldLevelEncryptionConfig returns ForwardWhenQueryArgProfileIsUnknown=false for that same config — the flag the create sent is echoed with no normalisation. The check fails on `assert fwd_qa is True, f"expected ForwardWhenQueryArgProfileIsUnknown True, got {fwd_qa!r}"` -> "AssertionError: expected ForwardWhenQueryArgProfileIsUnknown True, got False".

Why: a client that reads back the config it just created to decide whether unknown-profile requests are forwarded (or that diffs desired vs actual state, as CloudFormation/CDK and Terraform do) sees a value AWS never stores. Against AWS the read-back is stable at true; against the emulator the diff never converges, and FLE behaviour inferred from the config is inverted for the unknown-profile case.

Fix: the CreateFieldLevelEncryptionConfig / UpdateFieldLevelEncryptionConfig handler's state normalisation for the field-level-encryption config — the stored QueryArgProfileConfig must set ForwardWhenQueryArgProfileIsUnknown=true when QueryArgProfiles is non-empty, and GetFieldLevelEncryptionConfig / GetFieldLevelEncryption must serialise the stored value.

Traces: cloudfront.op-contract-get-field-level-encryption-config (the config is created with ForwardWhenQueryArgProfileIsUnknown=false and one QueryArgProfile, then read back).

## Evidence
Expected (AWS, recorded): GetFieldLevelEncryptionConfig -> FieldLevelEncryptionConfig.QueryArgProfileConfig.ForwardWhenQueryArgProfileIsUnknown == true, for a config created with ForwardWhenQueryArgProfileIsUnknown=false and QueryArgProfiles {Quantity: 1, Items: [{QueryArg, ProfileId}]}.
Actual (emulator): ForwardWhenQueryArgProfileIsUnknown == false.
Check output: File "check_cloudfront_op_contract_get_field_level_encryption_config.py", line 118, in run / assert fwd_qa is True / AssertionError: expected ForwardWhenQueryArgProfileIsUnknown True, got False.
The sibling flag ContentTypeProfileConfig.ForwardWhenContentTypeIsUnknown (created true, empty ContentTypeProfiles) and the ETag assertion both pass, so the divergence is isolated to the query-arg flag.

## Steps to Reproduce
1. CreatePublicKey with an RSA public key PEM; note PublicKey.Id.
2. CreateFieldLevelEncryptionProfile with one EncryptionEntity referencing that key id; note FieldLevelEncryptionProfile.Id.
3. CreateFieldLevelEncryptionConfig with QueryArgProfileConfig = {ForwardWhenQueryArgProfileIsUnknown: false, QueryArgProfiles: {Quantity: 1, Items: [{QueryArg: "<any>", ProfileId: <profile id>}]}} and ContentTypeProfileConfig = {ForwardWhenContentTypeIsUnknown: true, ContentTypeProfiles: {Quantity: 0}}.
4. GetFieldLevelEncryptionConfig with the returned FieldLevelEncryption.Id.
5. Observe FieldLevelEncryptionConfig.QueryArgProfileConfig.ForwardWhenQueryArgProfileIsUnknown: AWS returns true, the emulator returns false.
