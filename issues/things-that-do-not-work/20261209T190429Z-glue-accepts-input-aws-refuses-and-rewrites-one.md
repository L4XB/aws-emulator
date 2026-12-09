Issue-Source: trace-sweep-divergence
Issue-Trace: glue-create-script-refuses-malformed-dag
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-create-script-refuses-malformed-dag glue-custom-entity-type-regex-and-bound-validation glue-get-registry-invalid-input glue-schema-by-definition-identity-invalid-input glue-partition-index-duplicate-name-refused
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateScript|4xx->2xx|$.Message
Issue-Key: glue|CreateScript|4xx->2xx|$.__type
Issue-Key: glue|CreateScript|4xx->2xx|status
Issue-Key: glue|GetCustomEntityType|4xx->2xx|$.Message
Issue-Key: glue|GetCustomEntityType|4xx->2xx|$.__type
Issue-Key: glue|GetCustomEntityType|4xx->2xx|status
Issue-Key: glue|GetRegistry|4xx->2xx|$.Message
Issue-Key: glue|GetRegistry|4xx->2xx|$.__type
Issue-Key: glue|GetRegistry|4xx->2xx|status
Issue-Key: glue|GetSchemaByDefinition|4xx->2xx|$.Message
Issue-Key: glue|GetSchemaByDefinition|4xx->2xx|$.__type
Issue-Key: glue|GetSchemaByDefinition|4xx->2xx|status
Issue-Key: glue|CreatePartitionIndex|4xx->4xx|$.Message
Issue-Key: glue|CreatePartitionIndex|4xx->2xx|$
Issue-Key: glue|CreatePartitionIndex|4xx->2xx|status
Issue-Key: glue|GetPartitionIndexes|2xx->2xx|$.PartitionIndexDescriptorList[*]
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue accepts input AWS refuses and rewrites one duplicate-index refusal

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScript

## Description
Seven causes, one shared fault: the emulator omits the operation's semantic pre-checks, so requests AWS refuses are accepted with 200 (and the state change they imply is committed). The duplicate-partition-index pair shows both halves of the fault — one duplicate is refused with the emulator's own wording, the other is not refused at all and leaves a phantom index in state.

AWS (general): each of these operations refuses before mutating or reading, with 400 and a Glue-modelled error (Smithy: InvalidInputException / EntityNotFoundException / AlreadyExistsException, all client errors with httpError 400 and a `Message` member, all bound to the operations below). Error class and message are requirements; names/ids in the messages come from the request and the emulator's state.

Emulator (general): 200 with a success body (or, for CreatePartitionIndex, an empty 200), and the invalid input is retained.

Why: clients use these refusals as their correctness gate. Accepting an unknown transform type, a conflicting identity pair, an absent entity or a duplicate index means the caller's error branch never runs and the emulator's catalog diverges from what AWS would hold — the phantom partition index then shows up in a subsequent GetPartitionIndexes listing that AWS would not return.

Fix: per-operation pre-flight validation in each handler (CreateScript DAG node typing, CreateCustomEntityType/GetCustomEntityType existence, GetRegistry/GetSchemaByDefinition mutually-exclusive identity, CreatePartitionIndex duplicate detection) plus the partition-index state write that must not happen on refusal.

Cause 1 of 7: CreateScript with a DAG node whose transformation type is unknown. AWS: 400 InvalidInputException, Message "Unknown transformation type <type>" — fixed text "Unknown transformation type" plus the submitted type. Emulator: 200 with a generated script. Trace: glue-create-script-refuses-malformed-dag#task#3.
Cause 2 of 7: GetCustomEntityType for a name that does not exist. AWS: 400 EntityNotFoundException, Message "An existing Custom Entity Type: <name> cannot be found for Account Id <accountId>" — fixed text with the requested name and the caller's account id. Emulator: 200. Trace: glue-custom-entity-type-regex-and-bound-validation#task#2. (The open issue 20261102T132146Z-glue-answers-200-for-absent-entities-and-an.md covers GetConnection's absent-entity 200 only and does not carry this step's replay key.)
Cause 3 of 7: GetRegistry with BOTH registryName and registryArn supplied. AWS: 400 InvalidInputException, Message "One of registryName or registryArn has to be provided, both cannot be provided." (fixed text). Emulator: 200. Trace: glue-get-registry-invalid-input#task#5.
Cause 4 of 7: GetSchemaByDefinition with both (registryName and schemaName) and schemaArn supplied. AWS: 400 InvalidInputException, Message "One of (registryName and schemaName) or schemaArn has to be provided, both cannot be provided." (fixed text). Emulator: 200. Trace: glue-schema-by-definition-identity-invalid-input#task#5.
Cause 5 of 7: CreatePartitionIndex with an index name that already exists. AWS: 400, Message "Partition Index <indexName> already exists with the same name." — fixed text with the submitted index name. Emulator: 400 with its own "Partition index already exists.", which names nothing. Trace: glue-partition-index-duplicate-name-refused#task#5.
Cause 6 of 7: CreatePartitionIndex with a NEW name but the same key set as an existing index. AWS: 400 AlreadyExistsException, Message "Partition Index <existingIndexName> already exists with the same keys." — fixed text with the colliding index's name. Emulator: 200 with an empty body. Trace: glue-partition-index-duplicate-name-refused#task#6.
Cause 7 of 7: consequence of cause 6 — GetPartitionIndexes then lists a second PartitionIndexDescriptor (the index AWS never created). AWS returns only the one index. Trace: glue-partition-index-duplicate-name-refused#task#7.

## Evidence
Cause 1: status expected 400, got 200; $.__type missing (expected 'InvalidInputException'); $.Message missing (expected 'Unknown transformation type NoSuchNodeType').
Cause 2: status expected 400, got 200; $.__type missing (expected 'EntityNotFoundException'); $.Message missing (expected 'An existing Custom Entity Type: <name> cannot be found for Account Id <accountId>').
Cause 3: status expected 400, got 200; $.Message missing (expected 'One of registryName or registryArn has to be provided, both cannot be provided.').
Cause 4: status expected 400, got 200; $.Message missing (expected 'One of (registryName and schemaName) or schemaArn has to be provided, both cannot be provided.').
Cause 5: $.Message expected 'Partition Index by_region_code already exists with the same name.', got 'Partition index already exists.'.
Cause 6: status expected 400, got 200; $ empty_body — expected {__type: 'AlreadyExistsException', Message: 'Partition Index by_region_code already exists with the same keys.'}, got {}.
Cause 7: $.PartitionIndexDescriptorList[1] extra — the emulator lists a second descriptor (IndexStatus CREATING) that AWS does not return.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-create-script-refuses-malformed-dag#task#3; glue-custom-entity-type-regex-and-bound-validation#task#2; glue-get-registry-invalid-input#task#5; glue-schema-by-definition-identity-invalid-input#task#5; glue-partition-index-duplicate-name-refused#task#5, #task#6 and #task#7.
