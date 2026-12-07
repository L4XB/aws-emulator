Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# Schema validation refuses the documented string form of a numeric property, so a metadata record written the way the model documents is rejected

_Filed: 2026-12-07T12:58:14Z_
_Operation: PutActions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three metadata puts (PutActions, PutItems, PutUsers) funnel through `crate::state::put_metadata_records` -> `schema::validate_properties`, which checks each record's `properties` value against the Avro type the dataset's schema declares for the matching column. For the numeric Avro types the check demands a JSON NUMBER: `type_admits` answers `int` only for `value.as_i64()` inside the i32 range, `long` only for `is_i64() || is_u64()`, and `float`/`double` only for `is_number()`.

But the model documents a `properties` map as "A string map" of metadata and, for each of the three record shapes, gives a concrete example whose value for a numeric-sounding field is a QUOTED string: `{"value": "100"}` matching the 'VALUE' field of the Actions schema, `{"numberOfRatings": "12"}` matching 'NUMBER_OF_RATINGS' of the Items schema, `{"numberOfVideosWatched": "45"}` matching 'NUMBER_OF_VIDEOS_WATCHED' of the Users schema. A string can never satisfy `type_admits("long"|"int"|"double", ..)`, so once a dataset is registered with a schema that declares such a column with a numeric type — which is the shape this crate's own test fixtures use (`ACTION_VALUE: long`, `MEMBER_SINCE: long`, `PRICE: ["null","double"]`) — a record written in the documented string form is refused `InvalidInputException` (400) `Schema validation failed with <column>: type mismatch` and the whole batch stores nothing. The ONLY accepted form is the unquoted JSON number, which is not the form the member documentation shows.

The shared helper serves all three puts, so PutItems and PutUsers fail identically; PutActions is named here because `Action$properties` carries the example quoted below and the crate's `ACTIONS_SCHEMA` fixture declares `ACTION_VALUE` as `long`. This is distinct from the already-filed PutItems issues on this module: one is about a column whose declared type list comes out EMPTY, the other about two properties keys folding to one column. Here the type list is readable and non-empty and only one key names the column; the defect is that a numeric column admits no string at all. A fix that admits a string spelling a value of the declared numeric type leaves the pinned row `{"actionValue":"twelve"}` refused, because "twelve" spells no number.

## Evidence

Model (`smithy_query(query="doc", shape="Action", member="properties")`):
```
A string map of action-specific metadata. Each element in the map consists of a key-value pair. For example, {"value": "100"}.
The keys use camel case names that match the fields in the schema for the Actions dataset. In the previous example, the value matches the 'VALUE' field defined in the Actions schema.
```
The same form on the two sibling members (`smithy_query(query="shape", shape="Item,User")`): Item$properties — "A string map of item-specific metadata ... For example, {\"numberOfRatings\": \"12\"} ... the numberOfRatings matches the 'NUMBER_OF_RATINGS' field defined in the Items schema"; User$properties — "For example, {\"numberOfVideosWatched\": \"45\"} ... matches the 'NUMBER_OF_VIDEOS_WATCHED' field defined in the Users schema".

The code that refuses that value — `services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state/schema.rs:117-129`:
```
fn type_admits(declared: &str, value: &Value) -> bool {
    match declared {
        "null" => value.is_null(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "int" => value
            .as_i64()
            .is_some_and(|number| i32::try_from(number).is_ok()),
        "long" => value.is_i64() || value.is_u64(),
        "float" | "double" => value.is_number(),
        _ => true,
    }
}
```
reached for every record through `src/state/schema.rs:197-201`:
```
            Some(value) => {
                if !column.admits(value) {
                    return Err(property_type_mismatch_message(&column.name));
                }
            }
```
and rendered as the batch-wide 400 at `src/state.rs:645-646` (`schema::validate_properties(&columns, properties.as_ref()).map_err(MetadataPutError::InvalidInput)?`), from the `PutActions` handler at `src/ops/put_actions.rs:192` (`crate::state::put_metadata_records(` ... `MetadataKind::Actions,` ... `"Action.properties",`), and identically from `src/ops/put_items.rs:190` and `src/ops/put_users.rs:189`.

The crate's own fixture shows the numeric column this breaks on — `tests/all/ingestion.rs:3170-3174`:
```
const ACTIONS_SCHEMA: &str = r#"{"type":"record","name":"Actions",
    "namespace":"com.amazonaws.personalize.schema","fields":[
    {"name":"ACTION_ID","type":"string"},
    {"name":"ACTION_VALUE","type":"long"},
    {"name":"NOTES","type":["null","string"]}],"version":"1.0"}"#;
```
Test coverage: every accepted row of `SCHEMA_CASES` sends the NUMBER form (`tests/all/ingestion.rs:3267-3272` `properties: r#"{"actionValue":12,"notes":"watched"}"#` -> `Accepted`; `ingestion.rs:3222` `{"tier":"gold","memberSince":1700000000}`; `ingestion.rs:3252` `{"genre":"drama","price":9.99}`), and the only string-for-a-numeric-column row spells no number at all (`ingestion.rs:3279-3284` `properties: r#"{"actionValue":"twelve"}"#` -> `TypeMismatch("actionvalue")`). No row of `SCHEMA_CASES` (ingestion.rs:3218-3285) sends the documented `"100"` / `"12"` / `"45"` string form for a numeric column, so `tests/all/ingestion.rs:3315 a_metadata_record_is_validated_against_the_columns_of_its_datasets_schema` never exercises it.

## Steps to Reproduce

1. Seed an Actions dataset carrying a schema the way `tests/all/ingestion.rs:3300 seed_dataset_with_schema` does, with `ACTIONS_SCHEMA` (`ACTION_ID` string, `ACTION_VALUE` long, `NOTES` ["null","string"]).
2. POST /actions with `{"datasetArn": "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTIONS", "actions": [{"actionId": "action-1", "properties": "{\"actionValue\": \"100\"}"}]}` — the value spelled exactly as `Action$properties` documents it (`{"value": "100"}`).
3. Observe HTTP 400 `InvalidInputException` with `Schema validation failed with actionvalue: type mismatch`, and `state.datasets[arn].actions` empty: the batch stored nothing.
4. Repeat with the unquoted number (`"{\"actionValue\": 100}"`): HTTP 200 and the record is stored — so the only accepted spelling is the one the member documentation does not use.
5. Same on /items with `ITEMS_SCHEMA` and `{"numberOfRatings": "12"}`-style values for a numeric column, and on /users with `MEMBER_SINCE` (long) and `"1700000000"`: `put_metadata_records` is shared, so all three puts refuse the documented form.
