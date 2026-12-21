Issue-Source: trace-sweep-divergence
Issue-Trace: glue-security-configuration-data-quality-encryption-mode-enum
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-security-configuration-data-quality-encryption-mode-enum glue-catalog-discovery-mode-refusals schema-versions-diff-type-enum-edge glue-plan-language-enum-edge glue-schema-name-and-description-pattern-edges glue-tag-resource-tags-to-add-entry-bounds security-configuration-delete-name-length-edge glue-create-dev-endpoint-public-keys-and-glue-version-edges glue-get-catalog-catalog-id-length-edge glue-batch-get-dq-evaluation-run-id-count-edge
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateSecurityConfiguration|4xx->4xx|$.Message
Issue-Key: glue|CreateSecurityConfiguration|4xx->4xx|$.__type
Issue-Key: glue|PutCatalogDiscovery|4xx->4xx|$.Message
Issue-Key: glue|PutCatalogDiscovery|4xx->4xx|$.__type
Issue-Key: glue|GetSchemaVersionsDiff|4xx->4xx|$.Message
Issue-Key: glue|GetSchemaVersionsDiff|4xx->4xx|$.__type
Issue-Key: glue|GetPlan|4xx->4xx|$.Message
Issue-Key: glue|GetPlan|4xx->4xx|$.__type
Issue-Key: glue|CreateSchema|4xx->4xx|$.Message
Issue-Key: glue|CreateSchema|4xx->4xx|$.__type
Issue-Key: glue|TagResource|4xx->4xx|$.Message
Issue-Key: glue|TagResource|4xx->4xx|$.__type
Issue-Key: glue|DeleteSecurityConfiguration|4xx->4xx|$.Message
Issue-Key: glue|DeleteSecurityConfiguration|4xx->4xx|$.__type
Issue-Key: glue|CreateDevEndpoint|4xx->4xx|$.Message
Issue-Key: glue|CreateDevEndpoint|4xx->4xx|$.__type
Issue-Key: glue|GetCatalog|4xx->4xx|$.Message
Issue-Key: glue|GetCatalog|4xx->4xx|$.__type
Issue-Key: glue|BatchGetDataQualityRulesetEvaluationRun|4xx->4xx|$.__type
Issue-Key: glue|BatchGetDataQualityRulesetEvaluationRun|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue enum and length refusals answer an unmodeled ValidationException with no Message

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSecurityConfiguration

## Description
10 causes, one shared fault: whenever an input fails an enum, pattern or size constraint, Glue answers HTTP 400 with `__type` "InvalidInputException" and a `Message`; the emulator answers `__type` "ValidationException" - an error class these operations do not model - and omits `Message` entirely (or, in one case, puts its text in a `message` member the recording does not carry).

Cause 1 of 10: CreateSecurityConfiguration. AWS: refuses an out-of-set DataQualityEncryptionMode with InvalidInputException and `1 validation error detected: Value 'SSE-S3' at 'encryptionConfiguration.dataQualityEncryption.dataQualityEncryptionMode' failed to satisfy constraint: Member must satisfy enum value set: [SSE-KMS, DISABLED]` - fixed text apart from the rejected value, the member path and the enum set, all of which come from the request and the model. Emulator: ValidationException, no `Message`. Fix: the CreateSecurityConfiguration validation. Traces: glue-security-configuration-data-quality-encryption-mode-enum#task#1 (also #task#2).

Cause 2 of 10: PutCatalogDiscovery. AWS: InvalidInputException, `1 validation error detected: Value at 'mode' failed to satisfy constraint: Member must satisfy enum value set: [OPTED_OUT, OPTED_IN]`. Emulator: ValidationException, no `Message`. Traces: glue-catalog-discovery-mode-refusals#task#2.

Cause 3 of 10: GetSchemaVersionsDiff. AWS: InvalidInputException, `Invalid SchemaVersionDiffType: <value>` (fixed prefix, value from the request). Emulator: ValidationException, no `Message`. Traces: schema-versions-diff-type-enum-edge#task#1 (also #task#2).

Cause 4 of 10: GetPlan. AWS: InvalidInputException, `Language <value> not supported`. Emulator: ValidationException, no `Message`. Traces: glue-plan-language-enum-edge#task#3.

Cause 5 of 10: CreateSchema. AWS: InvalidInputException, `The parameter value contains one or more characters that are not valid. Parameter Name: schemaName` (fixed sentence; only the parameter name varies). Smithy: SchemaRegistryNameString @pattern ^[a-zA-Z0-9-_$#.]+$. Emulator: ValidationException, no `Message`. Traces: glue-schema-name-and-description-pattern-edges#task#2.

Cause 6 of 10: TagResource. AWS: InvalidInputException, `1 validation error detected: Value '<map rendered as {k=v, ...}>' at 'tagsToAdd' failed to satisfy constraint: Member must have length less than or equal to 50`. Emulator: ValidationException, no `Message`. Traces: glue-tag-resource-tags-to-add-entry-bounds#task#2.

Cause 7 of 10: DeleteSecurityConfiguration. AWS: InvalidInputException, `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 255` (Smithy: NameString @length max 255). Emulator: ValidationException, no `Message`. Traces: security-configuration-delete-name-length-edge#task#2.

Cause 8 of 10: CreateDevEndpoint. AWS: InvalidInputException, `1 validation error detected: Value '<the public-key list>' at 'publicKeys' failed to satisfy constraint: Member must have length less than or equal to 5`. Emulator: ValidationException, no `Message`. Traces: glue-create-dev-endpoint-public-keys-and-glue-version-edges#task#2 (also #task#4).

Cause 9 of 10: GetCatalog. AWS: InvalidInputException, `Catalog name cannot exceed the length of 128` (wholly fixed text). Emulator: ValidationException, no `Message`. Traces: glue-get-catalog-catalog-id-length-edge#task#1 (also #task#2).

Cause 10 of 10: BatchGetDataQualityRulesetEvaluationRun. AWS: InvalidInputException (the recording carries no `message` member). Emulator: ValidationException plus a `message` member `1 validation error detected: Value at 'runIds' failed to satisfy constraint: Member must have length less than or equal to 100` that the recorded response does not have. Traces: glue-batch-get-dq-evaluation-run-id-count-edge#task#1.

Why (all ten): Glue clients branch on the error code, and retries/handlers keyed to InvalidInputException never fire for an error typed ValidationException; with `Message` absent there is nothing to log or surface either.
Fix: these operations' validation layer must raise the service's own InvalidInputException with the message above instead of the framework's constraint exception. The open issue 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md covers the same substitution on a different set of operations and does not carry these replay keys.

## Evidence
Expected: HTTP 400, `__type` "InvalidInputException", `Message` present and carrying the per-operation sentence quoted per cause.
Actual: HTTP 400, `__type` "ValidationException", `Message` missing in nine causes; in BatchGetDataQualityRulesetEvaluationRun an extra `message` member appears that the recording does not carry.
Smithy: com.amazonaws.glue#NameString @length {min 1, max 255}; com.amazonaws.glue#SchemaRegistryNameString @pattern ^[a-zA-Z0-9-_$#.]+$.

## Steps to Reproduce
Replay glue-security-configuration-data-quality-encryption-mode-enum step task#1 and each listed fixture#step: submit the out-of-set or oversized value and compare the response `__type` and `Message`.
