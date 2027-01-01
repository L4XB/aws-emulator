Issue-Source: trace-sweep-divergence
Issue-Trace: glue-get-registry-invalid-input
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-get-registry-invalid-input glue-partition-column-statistics-delete-refusals glue-query-schema-version-metadata-input-bounds glue-remove-schema-version-metadata-invalid-input glue-udf-create-rejects-invalid-function-input glue-udf-delete-rejects-invalid-input glue-user-defined-function-update-and-listing-refusals
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetRegistry|4xx->4xx|$.Message
Issue-Key: glue|GetRegistry|4xx->4xx|$.__type
Issue-Key: glue|DeleteColumnStatisticsForPartition|4xx->4xx|$.Message
Issue-Key: glue|DeleteColumnStatisticsForPartition|4xx->4xx|$.__type
Issue-Key: glue|QuerySchemaVersionMetadata|4xx->4xx|$.Message
Issue-Key: glue|QuerySchemaVersionMetadata|4xx->4xx|$.__type
Issue-Key: glue|RemoveSchemaVersionMetadata|4xx->4xx|$.Message
Issue-Key: glue|RemoveSchemaVersionMetadata|4xx->4xx|$.__type
Issue-Key: glue|CreateUserDefinedFunction|4xx->4xx|$.Message
Issue-Key: glue|CreateUserDefinedFunction|4xx->4xx|$.__type
Issue-Key: glue|DeleteUserDefinedFunction|4xx->4xx|$.Message
Issue-Key: glue|DeleteUserDefinedFunction|4xx->4xx|$.__type
Issue-Key: glue|UpdateUserDefinedFunction|4xx->4xx|$.Message
Issue-Key: glue|UpdateUserDefinedFunction|4xx->4xx|$.__type
Issue-Key: glue|GetUserDefinedFunctions|2xx->4xx|$.UserDefinedFunctions
Issue-Key: glue|GetUserDefinedFunctions|2xx->4xx|status
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue input-validation refusals answer ValidationException instead of InvalidInputException with Glue's own message

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRegistry

## Description
Eight causes, one shared fault: these refusals are NOT generic constraint violations — AWS Glue rejects them in the operation's own validator and words the message itself. The emulator routes them through its generic validation layer, which answers __type "ValidationException" and drops the body's `Message` altogether; in the last cause the same layer refuses a request AWS accepts.

AWS (general): status 400, __type "InvalidInputException" (Smithy: com.amazonaws.glue#InvalidInputException, client error, httpError 400, member `Message`; bound to GetRegistry, QuerySchemaVersionMetadata, RemoveSchemaVersionMetadata, CreateUserDefinedFunction, DeleteUserDefinedFunction, UpdateUserDefinedFunction, DeleteColumnStatisticsForPartition). Each message is Glue's own sentence; its fixed text is quoted per cause below, with the only variable parts being the parameter/member name and the submitted value where shown.

Emulator: 400 with __type "ValidationException" and NO `Message` member at all.

Why: the __type is not one of the operation's modelled errors, so SDK/CLI error handling cannot classify the failure, and with `Message` absent the caller gets no diagnosis whatsoever — the response is indistinguishable across all eight distinct refusal reasons.

Fix: these refusals belong in each operation's own input validator (the handler's pre-flight checks), emitting InvalidInputException with Glue's sentence; the generic constraint layer must stop claiming them. The last cause additionally requires the UDF listing handler to stop validating a pattern AWS accepts.

Cause 1 of 8: GetRegistry with a RegistryId.RegistryName outside Glue's name bounds. AWS: 400 InvalidInputException, Message "The resource name contains too many or too few characters. Parameter Name: registryName" (fixed text, with the parameter name variable). Emulator: 400 ValidationException, no Message. Trace: glue-get-registry-invalid-input#task#6.
Cause 2 of 8: DeleteColumnStatisticsForPartition with an empty partition value. AWS: 400 InvalidInputException, Message "Partition value cannot be null or empty. One or more partition values is null or empty." (fixed text). Emulator: ValidationException, no Message. Trace: glue-partition-column-statistics-delete-refusals#task#4.
Cause 3 of 8: QuerySchemaVersionMetadata MaxResults out of range. AWS: 400 InvalidInputException, Message "Parameter Name: Max Results. The value: <submitted> should be greater than 0 and less than 50" — fixed text with the submitted value and the bound (Smithy: QuerySchemaVersionMetadataMaxResults @range min 1 max 50). Emulator: ValidationException, no Message. Trace: glue-query-schema-version-metadata-input-bounds#task#4.
Cause 4 of 8: RemoveSchemaVersionMetadata with an illegal metadata key. AWS: 400 InvalidInputException, Message "Parameter: key contains one or more characters that are not valid." (fixed text). Emulator: ValidationException, no Message. Trace: glue-remove-schema-version-metadata-invalid-input#task#5.
Cause 5 of 8: CreateUserDefinedFunction with an empty element in the function path. AWS: 400 InvalidInputException, Message "Some part of the path is null or an empty string." (fixed text). Emulator: ValidationException, no Message. Trace: glue-udf-create-rejects-invalid-function-input#task#2.
Cause 6 of 8: DeleteUserDefinedFunction with an empty FunctionName. AWS: 400 InvalidInputException, Message "Function name cannot be equal to null or empty" (fixed text). Emulator: ValidationException, no Message. Trace: glue-udf-delete-rejects-invalid-input#task#3.
Cause 7 of 8: UpdateUserDefinedFunction with an OwnerType outside Glue's accepted set. AWS: 400 InvalidInputException, Message "Owner Type is not valid" (fixed text). Emulator: ValidationException, no Message. Trace: glue-user-defined-function-update-and-listing-refusals#task#7.
Cause 8 of 8 (inverse of the same fault): GetUserDefinedFunctions with the pattern the recording uses is ACCEPTED by AWS — 200 with a one-element UserDefinedFunctions list carrying CatalogId, ClassName, CreateTime, DatabaseName, FunctionName, FunctionType, GovernanceMode, OwnerName, OwnerType and ResourceUris. The emulator refuses it with 400, so the listing is never returned. Trace: glue-user-defined-function-update-and-listing-refusals#task#5.

## Evidence
Causes 1-7: $.__type value_mismatch (expected 'InvalidInputException', got 'ValidationException') and $.Message missing, against the expected sentences: 'The resource name contains too many or too few characters. Parameter Name: registryName'; 'Partition value cannot be null or empty. One or more partition values is null or empty.'; 'Parameter Name: Max Results. The value: 51 should be greater than 0 and less than 50'; 'Parameter: key contains one or more characters that are not valid.'; 'Some part of the path is null or an empty string.'; 'Function name cannot be equal to null or empty'; 'Owner Type is not valid'.
Cause 8: status expected 200, got 400; $.UserDefinedFunctions missing (expected one function entry with FunctionType 'RegularFunction', GovernanceMode 'IAM_ONLY', OwnerType 'USER' and one JAR ResourceUri).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-get-registry-invalid-input#task#6, glue-partition-column-statistics-delete-refusals#task#4, glue-query-schema-version-metadata-input-bounds#task#4, glue-remove-schema-version-metadata-invalid-input#task#5, glue-udf-create-rejects-invalid-function-input#task#2, glue-udf-delete-rejects-invalid-input#task#3, glue-user-defined-function-update-and-listing-refusals#task#7 and #task#5.
