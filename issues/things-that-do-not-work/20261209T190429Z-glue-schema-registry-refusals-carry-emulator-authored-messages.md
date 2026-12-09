Issue-Source: trace-sweep-divergence
Issue-Trace: glue-get-registry-invalid-input
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-get-registry-invalid-input glue-query-schema-version-metadata-input-bounds glue-remove-schema-version-metadata-invalid-input glue-schema-by-definition-identity-invalid-input glue-schema-version-metadata-duplicate-pair-rejected glue-list-registries-invalid-input
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetSchemaByDefinition|4xx->4xx|$.Message
Issue-Key: glue|PutSchemaVersionMetadata|4xx->4xx|$.Message
Issue-Key: glue|QuerySchemaVersionMetadata|2xx->4xx|$.MetadataInfoMap
Issue-Key: glue|QuerySchemaVersionMetadata|2xx->4xx|$.SchemaVersionId
Issue-Key: glue|QuerySchemaVersionMetadata|2xx->4xx|status
Issue-Key: glue|ListRegistries|4xx->2xx|$.Message
Issue-Key: glue|ListRegistries|4xx->2xx|$.__type
Issue-Key: glue|ListRegistries|4xx->2xx|status
Issue-Related: 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue Schema Registry refusals carry emulator-authored messages and one valid query is refused

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRegistry

## Description
Seven causes in the Glue Schema Registry surface: the identity/duplicate refusals are reworded by the emulator (right status, right error class, wrong message), one valid metadata query is refused outright, and an invalid pagination token is accepted.

AWS (general): the Schema Registry operations refuse missing/ambiguous identity with 400 InvalidInputException (Smithy: com.amazonaws.glue#InvalidInputException, client, httpError 400, member `Message`; bound to GetRegistry, QuerySchemaVersionMetadata, RemoveSchemaVersionMetadata, GetSchemaByDefinition, PutSchemaVersionMetadata, ListRegistries). The message wording is a requirement: AWS names the *wire* parameter names in lowerCamel (registryName, registryArn, schemaVersionId, schemaName, schemaArn, schemaVersionNumber), and for the composite-identity operations it enumerates which attributes were present. The variable parts are the attribute presence flags and the submitted ids/keys/values; the rest is fixed text.

Emulator (general): a shorter, PascalCase, emulator-authored sentence ("One of RegistryArn or RegistryName has to be provided."), so the message is not AWS's; plus two missing checks/over-checks.

Why: callers that match on the message (log scrapers, test assertions, user-facing surfacing) see text AWS never emits; and a Schema-Registry client that legitimately queries metadata is blocked by a 400 while a forged pagination token is silently honoured.

Fix: the Schema Registry handlers' identity-resolution and duplicate-detection validators (message rendering), the QuerySchemaVersionMetadata handler's accept path, and the ListRegistries pagination-token decoder.

Cause 1 of 7: GetRegistry with neither registryName nor registryArn. AWS Message: "At least one of registryName or registryArn has to be provided." (fixed text). Emulator: "One of RegistryArn or RegistryName has to be provided.". Trace: glue-get-registry-invalid-input#task#3.
Cause 2 of 7: QuerySchemaVersionMetadata with an incomplete identity. AWS Message: "One of schemaVersionId / schemaName and registryName and schemaVersionNumber (isLatestVersion or versionNumber) / schemaArn and schemaVersionNumber (isLatestVersion or versionNumber) has to be present in the request. The presence of the attributes is as follows: schemaVersionId: <bool>, registryName: <bool>, schemaName: <bool>, schemaArn: <bool>, schemaVersionNumber: (isLatestVersion: <bool>, versionNumber: <bool>)." — fixed text with the six presence flags taken from the request. Emulator: "One of SchemaVersionId or SchemaId and SchemaVersionNumber has to be provided.". Trace: glue-query-schema-version-metadata-input-bounds#task#6.
Cause 3 of 7: RemoveSchemaVersionMetadata with an incomplete identity — same AWS sentence as cause 2, same emulator replacement. Trace: glue-remove-schema-version-metadata-invalid-input#task#4.
Cause 4 of 7: GetSchemaByDefinition with neither (registryName and schemaName) nor schemaArn. AWS Message: "At least one of (registryName and schemaName) or schemaArn has to be provided." (fixed text). Emulator: "One of SchemaArn or SchemaName has to be provided.". Trace: glue-schema-by-definition-identity-invalid-input#task#4.
Cause 5 of 7: PutSchemaVersionMetadata with a key/value pair already attached. AWS Message: "Resource already exist for schema version id: <schemaVersionId>, metadata key: <key>, metadata value: <value>" — fixed text with the version id, key and value from the request/state. Emulator: "Metadata key value pair already exists. MetadataKey: <key>, MetadataValue: <value>". Trace: glue-schema-version-metadata-duplicate-pair-rejected#task#4.
Cause 6 of 7: QuerySchemaVersionMetadata with the identity this step supplies is ACCEPTED by AWS — 200 with SchemaVersionId echoed and an (empty) MetadataInfoMap (Smithy: QuerySchemaVersionMetadataResponse.MetadataInfoMap, SchemaVersionId @length 36 UUID pattern). The emulator answers 400, so the query never returns. Trace: glue-query-schema-version-metadata-input-bounds#task#5.
Cause 7 of 7: ListRegistries with an undecodable NextToken. AWS: 400 InvalidInputException, Message "The provided value for pagination token is invalid, NextToken: <submitted token>" — fixed text with the token as submitted. Emulator: 200. Trace: glue-list-registries-invalid-input#task#4.

## Evidence
Cause 1: $.Message expected 'At least one of registryName or registryArn has to be provided.', got 'One of RegistryArn or RegistryName has to be provided.'.
Causes 2 and 3: $.Message expected the full 'One of schemaVersionId / schemaName and registryName and schemaVersionNumber (...) ... The presence of the attributes is as follows: schemaVersionId: false, registryName: true, schemaName: true, schemaArn: false, schemaVersionNumber: (isLatestVersion: false, versionNumber: false).' sentence, got 'One of SchemaVersionId or SchemaId and SchemaVersionNumber has to be provided.'.
Cause 4: $.Message expected 'At least one of (registryName and schemaName) or schemaArn has to be provided.', got 'One of SchemaArn or SchemaName has to be provided.'.
Cause 5: $.Message expected 'Resource already exist for schema version id: <uuid>, metadata key: owner, metadata value: orders', got 'Metadata key value pair already exists. MetadataKey: owner, MetadataValue: orders'.
Cause 6: status expected 200, got 400; $.MetadataInfoMap missing (expected {}); $.SchemaVersionId missing (expected the queried version id).
Cause 7: status expected 400, got 200; $.__type and $.Message missing (expected 'The provided value for pagination token is invalid, NextToken: <token>').

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-get-registry-invalid-input#task#3; glue-query-schema-version-metadata-input-bounds#task#6 and #task#5; glue-remove-schema-version-metadata-invalid-input#task#4; glue-schema-by-definition-identity-invalid-input#task#4; glue-schema-version-metadata-duplicate-pair-rejected#task#4; glue-list-registries-invalid-input#task#4.
