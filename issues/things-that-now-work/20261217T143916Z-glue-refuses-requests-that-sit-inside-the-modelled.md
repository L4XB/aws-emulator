Issue-Source: trace-sweep-divergence
Issue-Trace: glue-custom-entity-type-regex-string-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-custom-entity-type-regex-string-length-bound glue-data-catalog-encryption-settings-catalog-id-length-edge
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetCustomEntityType|2xx->4xx|$.Name
Issue-Key: glue|GetCustomEntityType|2xx->4xx|$.RegexString
Issue-Key: glue|GetCustomEntityType|2xx->4xx|status
Issue-Key: glue|DeleteCustomEntityType|2xx->4xx|status
Issue-Key: glue|GetDataCatalogEncryptionSettings|2xx->4xx|$.DataCatalogEncryptionSettings
Issue-Key: glue|GetDataCatalogEncryptionSettings|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 37838d1d7c19bfe5900471b47dd8b6091afd3f83

# Glue refuses requests that sit inside the modelled length bounds with HTTP 400

> _Note: this issue was identified against the code base at commit `37838d1d7c19bfe5900471b47dd8b6091afd3f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCustomEntityType

## Description
Three net-new causes where the emulator refuses, with HTTP 400, a request AWS serves with HTTP 200. These are over-strict bounds: the values involved are inside the maxima the Smithy model states, so no refusal is permitted at all.

Cause 1 of 3: GetCustomEntityType cannot read back a custom entity type whose RegexString sits at the modelled bound.
AWS: Smithy -- CreateCustomEntityType.RegexString is @required targeting NameString with @length min 1 / max 255, and GetCustomEntityType.Name is @required (NameString, @length 1..255) with output members Name, RegexString and ContextWords. A RegexString at or under 255 characters is accepted at create and returned verbatim by the read; the recording pins HTTP 200 with `Name` = the created entity type's name and `RegexString` = the exact pattern that was stored.
Emulator: HTTP 400 -- `Name` and `RegexString` are both absent from the body, so the entity type either was never stored or cannot be read.
Why: a client that creates a custom entity type with a long-but-legal regex (the classic digit-run classifier) can never read it back; the resource appears not to exist even though create reported success, and any flow that round-trips the definition breaks.
Fix: the RegexString length bound in the CreateCustomEntityType/GetCustomEntityType handlers and the custom-entity-type state -- accept the full 1..255 range the model allows.
Traces: glue-custom-entity-type-regex-string-length-bound#task#4.

Cause 2 of 3: DeleteCustomEntityType cannot delete that same entity type.
AWS: recorded behavior -- the fixture's teardown deletes the custom entity type created above and AWS answers HTTP 200.
Emulator: HTTP 400.
Why: the resource is unreachable from both ends -- a client cannot clean up what it created, so the name stays permanently occupied for the rest of the session and a subsequent create of the same name cannot be reconciled.
Fix: same component as cause 1 (the custom-entity-type state / delete handler must resolve the record the create path accepted).
Traces: glue-custom-entity-type-regex-string-length-bound#teardown#5.

Cause 3 of 3: GetDataCatalogEncryptionSettings refuses a CatalogId at the modelled bound.
AWS: Smithy -- GetDataCatalogEncryptionSettings.CatalogId targets CatalogIdString with @length min 1 / max 255 and @pattern ^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*$; the operation's modelled errors are InternalServiceException, InvalidInputException and OperationTimeoutException. The recording pins HTTP 200 with a DataCatalogEncryptionSettings body carrying ConnectionPasswordEncryption.ReturnConnectionPasswordEncrypted and EncryptionAtRest.CatalogEncryptionMode (the recorded values themselves are shape-asserted only).
Emulator: HTTP 400 and no DataCatalogEncryptionSettings member at all.
Why: a read that AWS always answers becomes an error, so a client that passes a long (but legal) CatalogId cannot discover whether catalog encryption is on; defensive code reads this before writing connection passwords and will abort.
Fix: CatalogId validation on the GetDataCatalogEncryptionSettings read path.
Traces: glue-data-catalog-encryption-settings-catalog-id-length-edge#task#1 (cluster also covers #task#2).

Related open issues that do NOT own these replay keys: 20261217T130719Z-glue-applies-name-length-limits-aws-accepts-refusing.md ("Glue applies name length limits AWS accepts, refusing valid requests") and 20261217T130719Z-glue-read-paths-misclassify-an-over-long-catalogid.md. All three clusters here came back with an empty owned_by and stub_path.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

- glue-custom-entity-type-regex-string-length-bound#task#4 (GetCustomEntityType): expected 200, actual 400; `$.Name` missing (expected the created entity type name, got None); `$.RegexString` missing (expected the stored 128-character '\\d'-run pattern, got None).
- glue-custom-entity-type-regex-string-length-bound#teardown#5 (DeleteCustomEntityType): expected 200, actual 400.
- glue-data-catalog-encryption-settings-catalog-id-length-edge#task#1 (GetDataCatalogEncryptionSettings): expected 200, actual 400; `$.DataCatalogEncryptionSettings` missing (expected {'ConnectionPasswordEncryption': {'ReturnConnectionPasswordEncrypted': <shaped>}, 'EncryptionAtRest': {'CatalogEncryptionMode': <shaped>}}, got None). affected_count 2 (also #task#2).

Names and the specific regex/CatalogId strings are this recording's values; the requirement is that any value inside the modelled @length range is served, not refused.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue CreateCustomEntityType with a Name and a RegexString whose length is inside NameString's 1..255 bound (e.g. a ~128-character run of '\\d').
3. Call glue GetCustomEntityType for that Name -> emulator answers 400 with no Name/RegexString instead of 200 echoing both.
4. Call glue DeleteCustomEntityType for that Name -> emulator answers 400 instead of 200.
5. Call glue GetDataCatalogEncryptionSettings with a CatalogId at the 255-character bound -> emulator answers 400 instead of 200 with DataCatalogEncryptionSettings.
6. Equivalent replay: replay_wire_corpus and inspect glue-custom-entity-type-regex-string-length-bound#task#4, glue-custom-entity-type-regex-string-length-bound#teardown#5 and glue-data-catalog-encryption-settings-catalog-id-length-edge#task#1.
