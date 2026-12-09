Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 6ddfbc56b8af5c13d2b22194304a923a7ec8fa68

# Schema validation skips the type check for a record-identifier column, contradicting the module's "exempt from the first rule" documentation

_Filed: 2026-12-09T04:51:39Z_
_Operation: PutItems | Class: validation_

> _Note: this issue was identified against the code base at commit `6ddfbc56b8af5c13d2b22194304a923a7ec8fa68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::schema::validate_properties` — the one schema check that `PutItems`, `PutUsers` and `PutActions` share through `put_metadata_records` — documents TWO rules per column (a column whose declared type does not admit `null` must have a value, and a value a record does carry must be of a JSON type the column's declared Avro type holds), and documents the record-identifier columns (`itemId` / `userId` / `actionId`) as exempt from the FIRST rule only, because the service fills them from the record's own id member.

The code implements that exemption as a `continue` at the top of the per-column loop, which skips BOTH rules. So a record that DOES write a key naming its identifier column inside `properties` has that value stored completely unjudged: `properties = {"itemId": 42}` against a schema column `{"name":"ITEM_ID","type":"string"}` is accepted with 200 and persisted, where the identical declaration/value pair on any other column is refused `InvalidInputException` (400) `Schema validation failed with <column>: type mismatch`.

This is exactly the outcome `validate_properties`'s own doc says the design avoids: an unjudged value left "stored — and readable" under a column it was never checked against. No test pins the accepted behaviour — both schema tests that touch identifier columns deliberately avoid sending a key for one.

## Evidence

Module doc scopes the exemption to the first rule — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state/schema.rs:26-29:
```
//! ONE kind of column is exempt from the first rule, because no `properties` map carries
//! it: the identifier a metadata record is addressed by ([`RECORD_ID_MEMBERS`]), which
//! Amazon Personalize fills from the record's own id member rather than from its
//! properties, so leaving it out of a properties map is not leaving it unset. Nothing
//! else is exempt: ...
```
and `validate_properties`'s own doc — schema.rs:243-250:
```
/// EVERY value the record carries for a column is judged, not one of them. ...
/// Judging one of them would leave the others stored — and readable, since a reader matches a stored key to a
/// column by the same correspondence — without ever being checked against the column they
/// name
```
The code skips the whole column, i.e. the type check at schema.rs:276-280 too — schema.rs:255-258:
```
    for column in columns {
        if filled_from_the_records_own_member(&column.name) {
            continue;
        }
```
The helper it calls is purely name-based — schema.rs:313-317: `RECORD_ID_MEMBERS.iter().any(|filled| names_same_field(filled, name))`.

The path is reached from the handler: services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/ops/put_items.rs:192-198 calls `crate::state::put_metadata_records(... MetadataKind::Items, "Item.properties", &records)`, which at src/state.rs:654 calls `schema::validate_properties(&columns, properties.as_ref())`.

Test coverage leaves it unpinned: `the_record_identifier_column_is_the_only_exempt_column` (tests/all/ingestion.rs:4045-4048) only sends records that name NO key for the identifier column — `for properties in [Some(r#"{"tags":"a|b"}"#), Some("{}"), None]` — and `a_column_named_like_an_event_keyword_is_judged_like_any_other_column` explicitly filters the identifier names out (tests/all/ingestion.rs:3862-3867: `.filter(|keyword| !RECORD_ID_MEMBERS.iter().any(|member| member == keyword))`). The contrast case that IS pinned for an ordinary column is tests/all/ingestion.rs:3913-3918 / 3955-3958 (declared `"string"`/`"long"` + wrong JSON type => `ColumnOutcome::TypeMismatch`).

## Steps to Reproduce

1. Seed an Items dataset with a schema whose identifier column is declared with a concrete type, as tests/all/ingestion.rs `schema_declaring("/items", ...)` does: register `arn:aws:personalize:us-east-1:123456789012:dataset/demo/ITEMS` and set its `schema` to `{"type":"record","name":"Items","namespace":"com.amazonaws.personalize.schema","fields":[{"name":"ITEM_ID","type":"string"},{"name":"TAGS","type":["null","string"]}],"version":"1.0"}`.
2. POST /items with body `{"datasetArn": "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ITEMS", "items": [{"itemId": "item-1", "properties": "{\"itemId\": 42}"}]}`.
3. Observe HTTP 200 and the record stored with `properties = {"itemId": 42}` — the value was never checked against the `ITEM_ID` column declared `"string"`.
4. Repeat the same request with the column renamed to `TAGS` (declared `"string"`) and `properties = {"tags": 42}`: it is refused 400 `InvalidInputException` with `Schema validation failed with tags: type mismatch`, showing the identifier column alone escapes the second rule the module documents it is NOT exempt from.
