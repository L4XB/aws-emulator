Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-data-automation-library-name-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-data-automation-library-name-length-bound
Issue-Shape-Id: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Key: bedrock-data-automation|GetDataAutomationLibrary|2xx->2xx|$.library.entityTypes[*].entityMetadata
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 3c9b29ee1077b480f6cc0fb2d70b42f907497cf8

# GetDataAutomationLibrary serializes entityMetadata as a JSON object instead of a JSON string

> _Note: this issue was identified against the code base at commit `3c9b29ee1077b480f6cc0fb2d70b42f907497cf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataAutomationLibrary

## Description
Cause 1 of 1: GetDataAutomationLibrary emits the library's entityTypes[].entityMetadata member with the wrong JSON wire type.

AWS: Smithy (com.amazonaws.bedrockdataautomation) models EntityTypeInfo.entityMetadata -> EntityMetadata, and EntityMetadata is a `string` shape documented as "JSON string representing relevant metadata for the entity type". DataAutomationLibrary.entityTypes -> EntityTypeInfoList -> EntityTypeInfo, returned under GetDataAutomationLibraryResponse.library with HTTP 200 (http: POST /data-automation-libraries/{libraryArn}/, code 200). Because the member is a string, the rest-json1 payload MUST carry the metadata as a quoted, escaped JSON *string* value, e.g. "entityMetadata": "{\"<key>\":<value>}" — the JSON document describing the entity type is the string's CONTENT, not the member's structure. The recorded response for this step asserts exactly that string shape for the member.

Emulator: replay of the step returns HTTP 200 (status matches) but serializes the member as a nested JSON object: $.library.entityTypes[0].entityMetadata came back as {"ingestionJobCount":0} — an object literal where a string is modeled. The counter value itself is per-run state and is not the requirement; the requirement is that whatever metadata document the emulator computes be emitted as an escaped JSON string.

Why: every generated AWS SDK deserializes this member into a plain string (Rust String, Java String, Python str). Given an object there, strict deserializers raise a type/parse error and fail the whole GetDataAutomationLibrary call, so a client cannot read a library at all once any entity type is present; lenient ones hand back a value the client then re-parses incorrectly. Clients that call json.loads/ObjectMapper.readTree on the member — the documented way to consume it — break on a value that is already parsed.

Fix: the GetDataAutomationLibrary output serializer / the library response projection for the bedrock-data-automation service — the place where EntityTypeInfo is rendered must stringify the metadata document (serialize to a JSON string, then emit that string as the member value) rather than inlining it as a sub-object. The same projection is shared with any other operation that returns EntityTypeInfoList, so fix it where EntityTypeInfo is built, not at one call site.

Traces: bedrock-data-automation-library-name-length-bound#task#2 (GetDataAutomationLibrary, expected 200 / got 200, $.library.entityTypes[0].entityMetadata shape divergence).

## Evidence
Fixture bedrock-data-automation-library-name-length-bound, step task#2, operation GetDataAutomationLibrary.

Expected (recorded AWS response, 200): $.library.entityTypes[0].entityMetadata present as a JSON string whose content is the metadata document (member modeled as EntityMetadata = smithy `string`).

Actual (emulator, 200): $.library.entityTypes[0].entityMetadata = {"ingestionJobCount":0} — a JSON object, not a string.

Replay detail verbatim: "$.library.entityTypes[0].entityMetadata: value_mismatch (expected '<shaped-not-asserted>', got '{\"ingestionJobCount\":0}')".

Model citation: Smithy EntityTypeInfo.entityMetadata -> EntityMetadata (type: string, doc: "JSON string representing relevant metadata for the entity type"); DataAutomationLibrary.entityTypes -> EntityTypeInfoList<EntityTypeInfo>.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture bedrock-data-automation-library-name-length-bound; the fixture creates a data-automation library with at least one entity type, then at step task#2 calls GetDataAutomationLibrary (POST /data-automation-libraries/{libraryArn}/) for that library.
3. Inspect the 200 response body at $.library.entityTypes[0].entityMetadata.
4. Observed: a JSON object (e.g. {"ingestionJobCount":0}). Expected: a JSON string containing that document, e.g. "{\"ingestionJobCount\":0}", since EntityMetadata is modeled as a string.
