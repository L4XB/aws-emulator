Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 7b47b075edf4dbac2671622b59d771e63de3d52d

# The record-identifier schema exemption is too broad: it still exempts USER_ID/ITEM_ID columns from puts whose record has no such member, and it skips the type rule as well as the required rule

_Filed: 2026-12-08T09:13:12Z_
_Operation: PutActions | Class: validation_

> _Note: this issue was identified against the code base at commit `7b47b075edf4dbac2671622b59d771e63de3d52d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three metadata puts validate each record's `properties` against the dataset's schema columns through `crate::state::put_metadata_records` -> `schema::validate_properties`. That validator skips a column outright when its name folds to one of `RECORD_ID_MEMBERS` (`itemId`, `userId`, `actionId`), for EVERY metadata kind and for BOTH of its rules. Two consequences contradict the crate's own stated rules:

(1) A column named after ANOTHER kind's identifier is still exempt. `PutActions` carries an `Action` record, whose only members are `actionId` and `properties` (smithy_query closure for PutActions: `"Action": {"members": {"actionId": ..., "properties": ...}}`), so nothing can fill a `USER_ID` or `ITEM_ID` column of its dataset — yet `filled_from_the_records_own_member` exempts both. `userId` is also one of the six keywords `Event$properties` reserves (`RESERVED_PROPERTY_KEYS`, state.rs:104-111), and the handler doc and the schema module doc both say such a column must be judged like any other precisely because the record has no member to fill it from. So a dataset schema declaring a required `USER_ID` column accepts a record that leaves it unset (HTTP 200, record stored), while the identical fault on a `TIER`-style column is refused `InvalidInputException` 400 `Schema validation failed with tier: missing required attribute`. The same holds on `/items` for `USER_ID`/`ACTION_ID` columns, since `put_metadata_records` is shared (state.rs:601, called from put_items.rs:192, put_users.rs:191, put_actions.rs:194).

(2) The exemption also disables the SECOND rule. The module doc scopes it to "the first rule" (the required-value rule), and `filled_from_the_records_own_member`'s own doc says only that "Such a column is never required OF a properties map" — but the code `continue`s past the column, so a value the record DOES carry for it is never type-checked. A `/actions` record whose `properties` are `{"actionId": 7}` against a schema declaring `{"name":"ACTION_ID","type":"string"}` is accepted and stored, while a number for any other string column is refused `Schema validation failed with <column>: type mismatch`.

## Evidence

The rule the handler states — `services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/ops/put_actions.rs:20-27`:
```
//! COLUMNS of the dataset's own schema in another spelling, so they are validated against
//! it: a column the schema requires and the record leaves unset, or a value whose JSON
//! type the column's declared type does not hold, is `InvalidInputException`, 400 — and a
//! column named like an event field is judged by those two rules like any other, because
//! an action record carries no member the service could fill it from
//! (`crate::state::validate_properties`). The behaviour itself lives in
//! `crate::state::put_metadata_records`, which `PutItems` and `PutUsers` share.
```

The two rules and the scope of the ONE exemption — `src/state/schema.rs:21-35`:
```
//! * a column whose declared type does not admit `null` must have a value in every
//!   record — a column declared as a union with `"null"` is the optional one;
//! * a value a record does carry must be of a JSON type the column's declared Avro type
//!   holds.
//!
//! ONE kind of column is exempt from the first rule, because no `properties` map carries
//! it: the identifier a metadata record is addressed by ([`RECORD_ID_MEMBERS`]), which
//! Amazon Personalize fills from the record's own id member rather than from its
//! properties, so leaving it out of a properties map is not leaving it unset. Nothing
//! else is exempt: a metadata record carries no member but its id and its `properties`,
//! so every other column of the dataset — whatever it is NAMED, the keywords an event's
//! properties map reserves included ([`super::RESERVED_PROPERTY_KEYS`], documented on
//! `Event$properties` / `ActionInteraction$properties` because an EVENT carries those
//! fields as its own members) — can only be filled from the properties map, and is read
//! off the schema by both rules like any other.
```

The code skips the column entirely, for every kind — `src/state/schema.rs:240-257`:
```
    for column in columns {
        if filled_from_the_records_own_member(&column.name) {
            continue;
        }
        match properties.and_then(|properties| property_value(properties, &column.name)) {
            None | Some(Value::Null) => {
                if !column.admits_null() {
                    return Err(missing_required_attribute_message(&column.name));
```
and `src/state/schema.rs:272-283`:
```
/// Whether the column `name` is one Amazon Personalize fills from a metadata record's OWN
/// member rather than from its `properties`: the record identifiers, and only those
/// ([`RECORD_ID_MEMBERS`]) — the sole member such a record carries beside its properties.
///
/// Such a column is never required OF a properties map, because the record states it
/// elsewhere. A column named anything else has no member to be filled from, so it is
/// judged against the properties map however the dataset happens to name it.
fn filled_from_the_records_own_member(name: &str) -> bool {
    RECORD_ID_MEMBERS
        .iter()
        .any(|filled| names_same_field(filled, name))
}
```
with `src/state/schema.rs:56`: `pub const RECORD_ID_MEMBERS: [&str; 3] = ["itemId", "userId", "actionId"];` — and `userId` is also a reserved event keyword, `src/state.rs:104-111`:
```
pub const RESERVED_PROPERTY_KEYS: [&str; 6] = [
    "userId",
```

Test coverage: `tests/all/ingestion.rs:3704 a_column_named_like_an_event_keyword_is_judged_like_any_other_column` drives every route, but its column names come from `tests/all/ingestion.rs:3578-3583`, which filters out exactly these names:
```
fn keywords_a_metadata_record_carries_no_member_for() -> Vec<&'static str> {
    RESERVED_PROPERTY_KEYS
        .into_iter()
        .filter(|keyword| !RECORD_ID_MEMBERS.iter().any(|member| member == keyword))
        .collect()
}
```
and the test it defers to, `tests/all/ingestion.rs:3761 the_record_identifier_column_is_the_only_exempt_column`, seeds only the route's OWN identifier column (`schema_declaring`, ingestion.rs:3406-3412 maps `/actions` -> `ACTION_ID`) and never sends a value for it (`for properties in [Some(r#"{"tags":"a|b"}"#), Some("{}"), None]`, ingestion.rs:3764). So neither a cross-kind identifier column nor a wrong-typed value for the exempt column is pinned by any test.

## Steps to Reproduce

1. Register an Actions dataset the way `tests/all/ingestion.rs:3300 seed_dataset_with_schema` does, with a schema whose fields are `[{"name":"ACTION_ID","type":"string"},{"name":"USER_ID","type":"string"},{"name":"TIER","type":"string"}]`.
2. POST /actions with `{"datasetArn":"arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTIONS","actions":[{"actionId":"action-1","properties":"{\"tier\":\"gold\"}"}]}` — the record leaves the non-null `USER_ID` column unset, and an `Action` record carries no `userId` member. Observed: HTTP 200 and the record stored.
3. Compare with the same call omitting `tier` instead (`properties` = `{"userId":"u-1"}`): HTTP 400 `InvalidInputException`, `Schema validation failed with tier: missing required attribute` — the identical fault on a differently named column.
4. For the second symptom, POST /actions with `properties` = `{"actionId":7,"tier":"gold","userId":"u-1"}` against the same schema: HTTP 200 and the record stored, although `ACTION_ID` is declared `"string"` and the record carries a JSON number for it; the pinned row `tests/all/ingestion.rs:3640-3644` (`{"{key}":7}` for a `"string"` column) refuses the same JSON type on any non-exempt column with `Schema validation failed with <column>: type mismatch`.
5. Repeat step 2 on /items with an Items dataset whose schema declares a required `USER_ID` or `ACTION_ID` column: `put_metadata_records` is shared (state.rs:601, put_items.rs:192), so the record is accepted there too.
