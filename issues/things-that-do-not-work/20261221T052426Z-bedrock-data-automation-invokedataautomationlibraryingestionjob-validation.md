Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 99ae542a622648b7c6d2bc5a2cb5f3b28114be3a

# An S3-sourced ingestion document is held to the modelled @length of description and phrase text but not to their @pattern, unlike entityId in the same walk

_Filed: 2026-12-21T05:24:26Z_
_Operation: InvokeDataAutomationLibraryIngestionJob | Class: validation_

> _Note: this issue was identified against the code base at commit `99ae542a622648b7c6d2bc5a2cb5f3b28114be3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`InvokeDataAutomationLibraryIngestionJob` resolves an `s3Object` source through `crate::state::ingested_payload::payload_of_document`, whose module states the rule that the document is held to EVERY modelled constraint of the members it fills, because — unlike an `inlinePayload` — an object's bytes never passed the request boundary's constraint walk.

The walk only partly does that. For `entityId` it checks the modelled `@length` AND the modelled `@pattern` (`entity_id_is_well_formed`), and the delete arm checks both for every element of `entityIds`. For the two other constrained string members of the same payload it checks the LENGTH only:

* `VocabularyEntityInfo$description` -> `EntityDescription`, which the model gives both `@length(0..300)` and a character-class `@pattern`; the walk passes only `DESCRIPTION_LENGTH`;
* `Phrase$text` / `Phrase$displayAsText` -> `PhraseText` / `PhraseDisplayAsText`, which the model gives `@length(1..256)` and `@pattern(".+")`; the walk passes only `PHRASE_TEXT_LENGTH`.

Consequence: a source object whose `description` carries characters the modelled class does not admit (e.g. Cyrillic or CJK text) is read as a valid payload, the job settles `COMPLETED`, the entity is stored, and `GetDataAutomationLibraryEntity` / `ListDataAutomationLibraryEntities` then serve a `description` value the model's own `@pattern` refuses — while the IDENTICAL payload submitted as `inlinePayload` is refused at the request boundary, which is exactly the asymmetry the module says cannot exist. The constant docs record this: they quote only the `@length` of those two shapes and no pattern, while the `entityId` constant is paired with an explicit pattern check.

## Evidence

The rule the module states — `src/state/ingested_payload.rs:20-23`:
```
//! request has passed the request boundary's constraint walk before any handler runs; a document read out of an object has passed
//! nothing, so every modelled constraint of the members it fills is checked HERE — a document
//! outside them describes no payload this service could have accepted inline either.
```

`entityId` gets length AND pattern — `src/state/ingested_payload.rs:326-333`:
```
    let entity_id = optional_text(vocabulary, "entityId", &at, &ENTITY_ID_LENGTH)?;
    if let Some(entity_id) = entity_id.as_deref() {
        if !entity_id_is_well_formed(entity_id) {
            return Err(format!(
                "{at}'s \"entityId\" carries a character the modelled pattern does not admit"
            ));
        }
    }
```
and so does every delete id — `src/state/ingested_payload.rs:405-417`:
```
        if !ENTITY_ID_LENGTH.contains(&text.chars().count()) { ... }
        if !entity_id_is_well_formed(text) {
            return Err(format!(
                "id {index} carries a character the modelled pattern does not admit"
            ));
        }
```

`description` gets length only — `src/state/ingested_payload.rs:342`:
```
        description: optional_text(vocabulary, "description", &at, &DESCRIPTION_LENGTH)?,
```
and so do the phrase texts — `src/state/ingested_payload.rs:370-376`:
```
                text: required_text(members, "text", &at, Some(&PHRASE_TEXT_LENGTH))?,
                display_as_text: optional_text(
                    members,
                    "displayAsText",
                    &at,
                    &PHRASE_TEXT_LENGTH,
                )?,
```
with `optional_text` / `required_text` checking nothing but the range handed in — `src/state/ingested_payload.rs:451-458`:
```
    if !length.contains(&text.chars().count()) {
        return Err(format!(
            "{at}'s \"{member}\" is {} characters, outside the modelled {}..{}",
```

The constants record only half the constraint — `src/state/ingested_payload.rs:180-184`:
```
/// The modelled `EntityDescription` length (`@length(min: 0, max: 300)`).
const DESCRIPTION_LENGTH: RangeInclusive<usize> = 0..=300;

/// The modelled `PhraseText` and `PhraseDisplayAsText` length (`@length(min: 1, max: 256)`).
const PHRASE_TEXT_LENGTH: RangeInclusive<usize> = 1..=256;
```
while the model gives those members a pattern as well — `smithy_query(query="shape", shape="VocabularyEntityInfo,Phrase")`:
```
"description": {"target": "EntityDescription", "length": {"min": 0, "max": 300}, "pattern": "^[a-zA-Z0-9\\s!\"\\#\\$%'&...]*$", "sensitive": true}
"text": {"target": "PhraseText", "required": true, "length": {"min": 1, "max": 256}, "pattern": ".+", "sensitive": true}
"displayAsText": {"target": "PhraseDisplayAsText", "length": {"min": 1, "max": 256}, "pattern": ".+", "sensitive": true}
```

The stored value is served straight back out — `src/state/library_entities.rs:98-105`:
```
    pub fn to_entity_details(&self) -> EntityDetails {
        EntityDetails::Vocabulary(VocabularyEntity {
            entity_id: Some(self.entity_id.clone()),
            description: self.description.clone(),
```

Test coverage: `tests/all/library_entity_ingestion_from_s3.rs` covers documents refused for structure, arm mismatch and (per its own rows) the `entityId` pattern, and `src/state/ingested_payload.rs`'s own `mod tests` tables the document faults — no row submits a `description` or a `phrases[].text` outside the modelled character class, so nothing pins the current answer.

## Steps to Reproduce

1. Boot the emulator with Amazon S3 mounted on the same engine; `CreateBucket` for the source and output buckets.
2. `PUT /data-automation-libraries/` to mint a `libraryArn`.
3. `PutObject` a source document: {"upsertEntitiesInfo":[{"vocabulary":{"entityId":"vocab-1","description":"\u043e\u043f\u0438\u0441\u0430\u043d\u0438\u0435","language":"EN","phrases":[{"text":"\u0430\u043a\u043c\u0435"}]}}]} — the `description` and `text` values carry characters the modelled `EntityDescription` class does not admit.
4. `PUT /data-automation-libraries/{libraryArn}/library-ingestion-jobs/` with `entityType=VOCABULARY`, `operationType=UPSERT`, `inputConfiguration={"s3Object":{"s3Uri":"s3://<src>/<key>"}}` and a valid `outputConfiguration` — observe 201.
5. Wait out `INGESTION_JOB_SPAN` and `POST /data-automation-libraries/{libraryArn}/library-ingestion-jobs/{jobArn}`: `jobStatus` is `COMPLETED` with no `errorType`, i.e. the document was accepted as a payload.
6. `POST /data-automation-libraries/{libraryArn}/entityType/VOCABULARY/entities/vocab-1`: the response's `vocabulary.description` carries the out-of-pattern text the model's `EntityDescription` refuses.
7. Submit the SAME payload as `inputConfiguration.inlinePayload` instead: the request boundary's constraint walk refuses it 400 ValidationException on the `description` pattern — the two arms of one modelled input disagree about the same document.
