Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: f2cbc8776ebcf28d626627725b882c136f3ed358

# The schema validator refuses a record for a column whose declared type it cannot judge, which its own module doc says it never does

_Filed: 2026-12-11T00:41:13Z_
_Operation: PutUsers | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f2cbc8776ebcf28d626627725b882c136f3ed358`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::schema` is the one schema check the three metadata puts share (reached from `PutUsers`/`PutItems`/`PutActions` through `put_metadata_records`). Its module doc states ONE rule for a column whose declared Avro type the module cannot judge, and says that rule covers BOTH ways a type can be unjudgeable — an Avro type NAME the module does not match on, and a `type` member no name can be read off at all: such a column is "neither required of a record nor checked against the value one carries for it". `type_admits`'s own doc restates it: "no record is rejected for a rule the document does not state".

The code implements only HALF of that. `DeclaredType::admits_null` answers `true` for `Unreadable` (so a `{"name":"TAGS"}` column with no readable type requires nothing), but for `Named(name)` it answers `name == "null"` — so a column declared with a type name the module does not match on (`bytes`, `enum`, `array`, `map`, `fixed`, i.e. exactly the names `type_admits` falls through to `_ => true` for) is treated as NOT admitting null, and `validate_properties` refuses any record that carries no value for it with `InvalidInputException` (400) `Schema validation failed with tags: missing required attribute`.

So one of the two unjudgeable-column cases the doc groups together IS required of a record, and a record is rejected for the only rule the module says it never invents. The crate contradicts itself here: the code behaviour is deliberate and pinned by a test that states the opposite bound ("The bound of that rule, so it does not swallow the one thing a type NAME always states: a name the validator does not match on is still a name, and a non-union column of one does not admit `null`"), so it is the module-level doc and `type_admits`'s doc that assert a rule the code under them breaks. A maintainer reading schema.rs today is told the validator leaves such a column unjudged, and extending the validator (or "fixing" it to match the doc) on that premise would reverse a tested refusal. Reconciling the two sides changes no response and no existing test.

## Evidence

Module doc claims BOTH unjudgeable cases are exempt — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state/schema.rs:49-54:
```
//! A column whose declared type this module cannot judge is not judged: the point is to
//! refuse what certainly does not fit, never to invent a constraint the document does not
//! state. That covers both ways a declared type can be unjudgeable — an Avro type NAME
//! this module does not match on, and a `type` member it cannot read a name off at all
//! ([`DeclaredType::Unreadable`]) — so such a column is neither required of a record nor
//! checked against the value one carries for it.
```
and `type_admits` repeats it — schema.rs:159-161:
```
/// Any other declared type — a nested record, an Avro type this emulator cannot judge — is
/// left unchecked rather than refused, so no record is rejected for a rule the document
/// does not state.
```
while that same function falls through for every such name — schema.rs:163-173: `match declared { "null" => ..., "string" => ..., ... _ => true, }`.

The code that makes the NAME case required anyway — schema.rs:111-118:
```
    /// Whether this declared type admits no value: the Avro `null` does, and a type this
    /// module could not read is left unjudged rather than made to require one.
    fn admits_null(&self) -> bool {
        match self {
            DeclaredType::Named(name) => name == "null",
            DeclaredType::Unreadable => true,
        }
    }
```
and the refusal it drives — schema.rs:263-271:
```
        let requires_a_value = !column.admits_null()
            && !filled_from_the_records_own_member(record_id_member, &column.name);
        let values = property_values(properties, &column.name);
        if values.is_empty() {
            ...
            if requires_a_value {
                return Err(missing_required_attribute_message(&column.name));
```

Reached from the handler: src/ops/put_users.rs:193-199 calls `crate::state::put_metadata_records(&mut state.lock(), &input.dataset_arn, crate::state::MetadataKind::Users, "User.properties", &records)`, which calls `schema::validate_properties(&columns, kind.record_id_member(), properties.as_ref())` at src/state.rs:675.

The test that pins the code and states the opposite bound — tests/all/ingestion.rs:3497-3503:
```
/// The bound of that rule, so it does not swallow the one thing a type NAME always states:
/// a name the validator does not match on is still a name, and a non-union column of one
/// does not admit `null`, so a record leaving it unset is refused while any value it does
/// send fits. The names are Avro's own complex-type names (`array`, `map`, `enum`, `fixed`,
/// `bytes`), none of which this emulator judges a value by.
#[tokio::test]
async fn an_unrecognised_type_name_still_requires_a_value_and_accepts_any() {
```
with the asserted refusal at tests/all/ingestion.rs:3545-3551: `let expected = "Schema validation failed with tags: missing required attribute";` … `assert_refused(&case, &reply, 400, "InvalidInputException");`.

The sibling case the doc groups with it is asserted the other way — tests/all/ingestion.rs:3468-3473: "A column whose declared type the validator cannot read states no rule, so it judges no record… Refusing here would invent both a required column and a type constraint the schema document never stated" (`a_column_whose_declared_type_cannot_be_read_judges_no_record`, which includes the `None`/`{}` properties rows and expects 200).

## Steps to Reproduce

1. Register a Users dataset whose schema declares one column with an Avro type name this module does not match on: seed `arn:aws:personalize:us-east-1:123456789012:dataset/demo/USERS` with `schema = {"type":"record","name":"Users","namespace":"com.amazonaws.personalize.schema","fields":[{"name":"USER_ID","type":"string"},{"name":"TAGS","type":"bytes"}],"version":"1.0"}` (as `seed_dataset_with_schema` does in tests/all/ingestion.rs).
2. POST /users with `{"datasetArn":"arn:aws:personalize:us-east-1:123456789012:dataset/demo/USERS","users":[{"userId":"user-1"}]}` (no `properties` at all).
3. Observe HTTP 400 `InvalidInputException` with `Schema validation failed with tags: missing required attribute`, and nothing stored — the column was required of the record although src/state/schema.rs:49-54 says a column whose declared type the module cannot judge is "neither required of a record nor checked against the value one carries for it".
4. Repeat with the same column declared `{"name":"TAGS"}` (no `type` member — the other half of the same doc sentence): the identical request is answered 200 and the record is stored, so the two cases the doc groups together behave oppositely.
