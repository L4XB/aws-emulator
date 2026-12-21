Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 86298a059e53a465be8920180a7883881747f0d7

# The event-time feature's value is never held against its declared FeatureType, so a Fractional event-time column accepts an ISO-8601 string (and a String one accepts Unix seconds)

_Filed: 2026-12-21T07:08:47Z_
_Operation: UpdateRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `86298a059e53a465be8920180a7883881747f0d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every write of this data plane reads the value posted for the feature group's own event-time feature through the type-BLIND parser `crate::state::parse_event_time_secs`, which accepts an ISO-8601 timestamp OR epoch seconds whatever the group declared that feature's `FeatureType` to be, and the crate's one type rule (`record_schema::unparseable_value`) explicitly `continue`s past that feature so its value is held against nothing else either.

Two consequences, both reachable with input the model allows and a feature group the SageMaker control plane really creates (`CreateFeatureGroup` refuses a group whose `EventTimeFeatureName` is not one of the `FeatureDefinitions`, and refuses an `Integral` event-time feature, so the declared type is always on hand and is always `String` or `Fractional`):

* A group whose event-time feature is declared `Fractional` accepts `"2024-01-01T00:00:00Z"`. The value is stored verbatim and `GetRecord`/`BatchGetRecord` then serve a non-numeric string as the value of a `Fractional` column — while EVERY OTHER `Fractional` feature of the same group is refused for exactly that value, because `unparseable_value` holds it against `holds_value` (`value.parse::<f64>()`). The exemption is wider than the rule it cites.
* A group whose event-time feature is declared `String` accepts `"1704067200"` (epoch seconds), the spelling the documentation reserves for a `Fractional` event-time feature.

The gap is in one place reached by every writer: `UpdateRecord` reads it inline in its own handler (`src/ops/update_record.rs:416-427`) and also calls `unparseable_value` itself (`src/ops/update_record.rs:331`); `PutRecord` (`src/ops/put_record.rs:250` and `crate::state::prepare_record`) and each `BatchWriteRecord` entry (`src/ops/batch_write_record.rs:256-257`) reach the same two reads. Nothing in the crate pins the lenient reading: the suites that declare an event-time FeatureType pair each type with its own spelling and never cross them.

## Evidence

The documented rule, keyed to the DECLARED type — `smithy_query(query="doc", shape="CreateFeatureGroupRequest", member="EventTimeFeatureName", model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")`:

> "An `EventTime` can be a `String` or `Fractional`. ... `Fractional`: `EventTime` feature values must be a Unix timestamp in seconds. ... `String`: `EventTime` feature values must be an ISO-8601 string in the format. The following formats are supported `yyyy-MM-dd'T'HH:mm:ssZ` and `yyyy-MM-dd'T'HH:mm:ss.SSSZ` ..."

The crate QUOTES that same sentence and then exempts the feature from any type check — `src/state/record_schema.rs:232-236`:
```
/// The group's EVENT-TIME feature is read by the event-time rule instead
/// ([`crate::state::parse_event_time_secs`]): "Fractional: EventTime feature values must be
/// a Unix timestamp in seconds. String: EventTime feature values must be an ISO-8601 string"
/// (`EventTimeFeatureName`), so the value stated for it is held against the two spellings an
/// event time takes rather than against its declared type alone.
```
and the code under it, `src/state/record_schema.rs:241-249`:
```rust
pub fn unparseable_value(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    record: &[crate::ops::types::FeatureValue],
) -> Option<String> {
    let declared = definition.features_by_name();
    for posted in record {
        if posted.feature_name == definition.event_time_feature_name {
            continue;
        }
```

The "event-time rule" it defers to ignores the declared type — `src/state.rs:870-884`:
```rust
/// A Feature Store event-time feature is either a `String` holding an ISO-8601
/// timestamp or a `Fractional`/`Integral` holding seconds since the epoch, so both
/// forms are accepted; anything else is not a timestamp and has no instant to compare.
pub fn parse_event_time_secs(event_time: &str) -> Option<f64> {
    if let Ok(parsed) = DateTime::from_str(event_time, Format::DateTime) {
        return Some(parsed.as_secs_f64());
    }
    event_time.trim().parse::<f64>().ok().filter(|secs| secs.is_finite())
}
```
(It takes no `definition` and no `FeatureType` at all.)

The contrast inside this crate — the rule every OTHER `Fractional` feature is held to, `src/state/record_schema.rs:216-222`:
```rust
fn holds_value(feature_type: &NumericFeatureType, value: &str) -> bool {
    if feature_type == &INTEGRAL {
        value.parse::<i64>().is_ok()
    } else {
        value.parse::<f64>().is_ok_and(f64::is_finite)
    }
}
```
so `"2024-01-01T00:00:00Z"` posted for any other `Fractional` feature is refused with `unparseable_value_refusal` ("The provided value must be within the range of a 64 bit floating point number"), and the same value posted for the `Fractional` event-time feature is stored.

The declared type is always available and always one of the two: `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_feature_group.rs:539-561` refuses a group whose `EventTimeFeatureName` is not a declared feature ("EventTimeFeatureName: '{}' is not one of the FeatureDefinitions' names.") and one whose event-time feature type is outside `EVENT_TIME_FEATURE_TYPES`.

Where the lenient read is reached: `src/ops/update_record.rs:416-427`
```rust
let posted_secs = match posted_event_time.as_deref() {
    None => None,
    Some(at) => match crate::state::parse_event_time_secs(at) { ... }
```
and `src/state.rs:756-762` (the shared `prepare_record`, reached by `PutRecord` and each `BatchWriteRecord` entry).

Test coverage — nothing pins the cross-spelling acceptance. `tests/all/update_record_undefined_feature.rs:58-61` ties the epoch spelling to the `Fractional`-declared feature:
```
/// The same instant in epoch seconds, the spelling a `Fractional` event-time feature takes
/// ("Fractional: EventTime feature values must be a Unix timestamp in seconds",
/// `EventTimeFeatureName`).
const EVENT_TIME_SECS: &str = "2051222400";
```
and its groups post each spelling to the matching type (`scalar(EVENT_TIME_FEATURE, "String")` with `EVENT_TIME` at lines 85/287, `scalar(OTHER_EVENT_TIME_FEATURE, "Fractional")` with `EVENT_TIME_SECS` at lines 98/297). The suites that post both spellings interchangeably (`tests/all/feature_group_default_ttl.rs:288-294`, `tests/all/update_record_partial_update.rs:386-392`) register groups with `feature_definitions: Vec::new()` (`feature_group_default_ttl.rs:71`, `update_record_partial_update.rs:85`), i.e. no declared type to hold the value against, so a type-aware check leaves them unchanged.

## Steps to Reproduce

1. Register (or create through the SageMaker control plane) a feature group whose `EventTimeFeatureName` is `seen_at` and whose `FeatureDefinitions` declare `seen_at` with `FeatureType: "Fractional"`, plus `sku: String` as the record identifier — the pairing `tests/all/update_record_undefined_feature.rs:95-99` uses.
2. `PUT /FeatureGroup/<group>` with `Record = [{"FeatureName":"sku","ValueAsString":"A1"}, {"FeatureName":"seen_at","ValueAsString":"2024-01-01T00:00:00Z"}]` — an ISO-8601 string for a `Fractional` column.
3. Observe HTTP 200: `unparseable_value` skipped the feature (`src/state/record_schema.rs:247-249`) and `parse_event_time_secs` accepted the ISO spelling.
4. `GET /FeatureGroup/<group>?RecordIdentifierValueAsString=A1` and observe `seen_at` served as `"2024-01-01T00:00:00Z"` — a non-numeric value for a `Fractional` feature.
5. Post the same ISO-8601 value for any other `Fractional` feature of the group (e.g. `{"FeatureName":"stock","ValueAsString":"2024-01-01T00:00:00Z"}`) and observe the 400 `ValidationError` "...must be within the range of a 64 bit floating point number", proving the two values of one type are judged differently.
6. `POST /FeatureGroup/<group>/Record` (UpdateRecord) with `Features` carrying `seen_at` as `"2024-01-01T00:00:00Z"` and observe the same acceptance through `src/ops/update_record.rs:416-427`.
7. Mirror case: declare `seen_at` as `FeatureType: "String"` and post `"1704067200"`; observe HTTP 200, though the quoted rule reserves Unix seconds for a `Fractional` event-time feature.
