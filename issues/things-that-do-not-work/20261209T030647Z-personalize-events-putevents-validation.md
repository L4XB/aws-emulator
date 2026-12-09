Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: cbcfc7f74672a5a85edb31f3627c5afb007f9c63

# Event-stream properties are never checked against the dataset's schema columns, although the crate applies exactly that check to metadata properties documented with the same correspondence

_Filed: 2026-12-09T03:06:47Z_
_Operation: PutEvents | Class: validation_

> _Note: this issue was identified against the code base at commit `cbcfc7f74672a5a85edb31f3627c5afb007f9c63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate implements one rule twice over for `properties` maps and applies it to only one of the two paths that the model documents it for.

For the three metadata puts, `crate::state::put_metadata_records` reads the dataset's schema columns and runs every record's `properties` through `schema::validate_properties`, so a record missing a column its dataset requires, or carrying a value of a JSON type the column's declared Avro type does not hold, is refused with `InvalidInputException` (400) and the batch stores nothing.

For the two event-stream puts (`PutEvents` into the item-interaction stream, `PutActionInteractions` into the action-interaction stream), the shared pass `crate::state::ingest_event_stream_records` performs exactly two per-record checks — `properties` parses as a JSON object, and no key names a reserved keyword — and never calls `validate_properties` at all. Yet `Event$properties` and `ActionInteraction$properties` carry the SAME documented correspondence the metadata members carry, and that correspondence is the one the crate's own schema module says "is what makes them checkable at all": the keys are the Item interactions / Action interactions dataset's schema fields in another spelling.

Consequence: an event whose `properties` carry no value for a column the interaction dataset's schema declares non-nullable, or carry a value of a type the column cannot hold, is answered 200 and persisted into the tracker's stream. Because every operation of this service answers an empty body, the stored stream is the whole observable result, and the sibling Personalize crates read that same stream back — so a row no import would have admitted becomes indistinguishable from a valid one. The crate already holds everything the check needs: `validate_properties`/`schema_columns` are public in `crate::state`, `Dataset.schema` holds the schema the control plane recorded, `Dataset.dataset_type` identifies which dataset is the interactions one, and `EventTracker.dataset_group_arn` records which dataset group the tracker belongs to. The natural bound mirrors the metadata side's own documented bound ("a dataset registered without a schema is checked against no columns"): a tracker whose group or whose interactions-dataset schema is unknown is checked against no columns.

One gap in one shared pass; `PutEvents` is named as the first caller, and the fix covers `PutActionInteractions` too.

## Evidence

The model states the same column correspondence for an EVENT's properties as for a metadata record's — smithy_query(query="shape", shape="Event"), member `properties`:
  "The keys use camel case names that match the fields in the Item interactions dataset's schema. In the above example, the numberOfRatings would match the 'NUMBER_OF_RATINGS' field defined in the Item interactions dataset's schema."
(`ActionInteraction$properties` carries the equivalent sentence: "The keys use camel case names that match the fields in the Action interactions schema. In the above example, the numberOfActions would match the 'NUMBER_OF_ACTIONS' field defined in the Action interactions schema.")

The crate states that this correspondence is what makes a properties map checkable, and implements the check — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state/schema.rs:6-14:
```
//! `Item$properties` / `User$properties` / `Action$properties` are each "a string map of
//! <entity>-specific metadata" whose "keys use camel case names that match the fields in
//! the schema for the <...> dataset" (`smithy_query(query="doc", shape="User",
//! member="properties")`), so a record's properties are the dataset's own COLUMNS written
//! in another spelling — which is what makes them checkable at all: the dataset's schema
//! says which columns exist, which of them a record must carry and what each one holds.
//! A record that does not fit those columns is not a record of this dataset, and Amazon
//! Personalize refuses the batch as the input fault it is (`InvalidInputException`, 400)
```

The metadata path applies it — src/state.rs:604-609:
```
/// Every record is then checked against the dataset's own SCHEMA
/// ([`schema::validate_properties`]) — the columns a record's `properties` are written in
/// another spelling of — so a record missing a column its dataset requires, or carrying a
/// value of a type a column does not hold, is refused (`InvalidInputException`, 400) and
/// the batch stores nothing. A dataset registered without a schema is checked against no
/// columns.
```
and the call itself, src/state.rs:654-655:
```
            schema::validate_properties(&columns, properties.as_ref())
                .map_err(MetadataPutError::InvalidInput)?;
```

The event-stream path skips it — src/state/event_stream.rs:11-16 enumerates every rule the pass applies:
```
//! * every record of the batch is validated BEFORE any of it is stored, so a batch
//!   carrying one unusable record stores none of it — the call has one status;
//! * a record whose caller omitted `eventId` is stamped with a generated one
//! * a record whose id the stream has already seen is ingested once, not twice
```
and the only per-record validation in the pass, src/state/event_stream.rs:108-113:
```
        let members = shared_members(record);
        let properties = match members.properties {
            Some(raw) => Some(parse_properties(Stored::PROPERTIES_MEMBER, raw, true)?),
            None => None,
        };
        validated.push((record, members.event_id.map(str::to_string), properties));
```
— `parse_properties` only parses the JSON and screens reserved keys (src/state.rs:186-204); `validate_properties` is never reached from this pass. `PutEvents` enters it at src/ops/put_events.rs:217-224 (`crate::state::ingest_event_stream_records(`) and `PutActionInteractions` at src/ops/put_action_interactions.rs:219-226.

The state the check would need is already modelled in this crate: src/state.rs:283-285 — `/// The dataset group the tracker belongs to, when whoever registered it knows:` / `pub dataset_group_arn: Option<String>,`; src/state.rs:463-476 — `pub schema: Option<String>,` and `pub dataset_type: Option<DatasetType>,` on `Dataset`. (Context, in another crate: services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/ingested.rs:291 — `.filter(|tracker| tracker.dataset_group_arn.as_deref() == Some(dataset_group_arn))` — the tracker-to-dataset-group linkage is already derived from these same fields.)

Test coverage: the metadata side is pinned by tests/all/ingestion.rs:3315 `a_metadata_record_is_validated_against_the_columns_of_its_datasets_schema` (with its stated bound at :3356 `a_dataset_registered_without_a_schema_is_validated_against_no_columns`). The only event-stream `properties` test is tests/all/ingestion.rs:340 `properties_must_be_a_json_object_and_the_event_streams_reserve_six_keys`; no test seeds an interactions-dataset schema and sends an event against it, so nothing pins the exemption.

## Steps to Reproduce

1. Seed the store the way the control plane does: `register_dataset("arn:aws:personalize:us-east-1:123456789012:dataset/demo/INTERACTIONS")` and set its `.schema` to an Avro record declaring a non-nullable column, e.g. `{"type":"record","name":"Interactions","namespace":"com.amazonaws.personalize.schema","fields":[{"name":"USER_ID","type":"string"},{"name":"ITEM_ID","type":"string"},{"name":"TIMESTAMP","type":"long"},{"name":"NUMBER_OF_RATINGS","type":"int"}],"version":"1.0"}` (the same shape tests/all/ingestion.rs:3406 `schema_declaring` builds).
2. Register a tracker in the same dataset group: `register_event_tracker("tracker-1", Some("arn:aws:personalize:us-east-1:123456789012:dataset-group/demo".to_string()))`.
3. POST /events with an event whose properties do not fit that schema — a value of the wrong JSON type for the declared column: `{"trackingId":"tracker-1","sessionId":"session-1","eventList":[{"eventType":"click","sentAt":1764000000,"itemId":"item-1","properties":"{\"numberOfRatings\":\"not a number\"}"}]}`.
4. Observe HTTP 200 and the record persisted in `state.event_trackers["tracker-1"].events`, with `properties` holding the unusable value.
5. Compare with the metadata side, which refuses the equivalent record: POST /items against a dataset whose schema declares the same column answers 400 `Schema validation failed with numberofratings: type mismatch` (src/state/schema.rs:81-86, pinned by tests/all/ingestion.rs:3315).
6. Also POST /action-interactions with a `properties` map that omits a non-nullable column of an Action interactions schema: likewise 200 and persisted, because both event streams go through the same pass (src/state/event_stream.rs:94-125).
