Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 164d2ed0a63b6d1706dedef6784ad6db617876e9

# The customMetadata.{key} field reading is spelled twice in the search handler, and the two copies already disagree

_Filed: 2026-12-08T01:58:41Z_
_Operation: SearchDiscoverableRegistryRecords | Class: maintainability_

> _Note: this issue was identified against the code base at commit `164d2ed0a63b6d1706dedef6784ad6db617876e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

One rule — "a metadata-filter field name beginning with `customMetadata.` names the metadata key that follows the prefix" — is implemented twice in this crate's search handler, once in the admissibility check and once in the value lookup, and the two copies have already drifted from each other.

`validate_field_name` strips the prefix and requires a NON-EMPTY key; `field_value` strips the same prefix and accepts an EMPTY key, going on to look up `metadata.get("")`. So for the field name `"customMetadata."` the two copies disagree: the admissibility half refuses it, the lookup half would resolve a value for it. `field_value`'s own doc claims the opposite — that the names it resolves a value for "are exactly the names [`validate_field_name`] admits" — and that claim holds only for the record-field half, which the crate already collapsed into the one table lookup `record_field_value` (the fix for the already-closed issue "The set of filterable record fields is spelled twice in the search handler"). The custom-metadata half was left in two places.

No response changes today, because `validate_filter` walks the whole expression before any record is read, so the evaluation path never sees a field name the admissibility path refused. The defect is that the two readings of one rule can drift further — they already have — and the fix (one helper returning the key, `None` for an empty one, called by both) leaves every response and every existing test unchanged.

## Evidence

Copy 1 — the admissibility check, which requires a non-empty key (services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:927-934):
```
/// Whether `field` is one a metadata filter may name.
fn validate_field_name(field: &str) -> Result<(), String> {
    let custom_metadata_key = field
        .strip_prefix(CUSTOM_METADATA_PREFIX)
        .is_some_and(|key| !key.is_empty());
    if custom_metadata_key || record_field_value(field).is_some() {
        return Ok(());
    }
```

Copy 2 — the value lookup, which accepts an empty key (same file, :948-954):
```
fn field_value(record: &RegistryRecord, field: &str) -> Option<FilterValue> {
    if let Some(key) = field.strip_prefix(CUSTOM_METADATA_PREFIX) {
        let Some(Document::Object(metadata)) = record.custom_metadata.as_ref() else {
            return None;
        };
        return metadata.get(key).and_then(FilterValue::from_document);
    }
    let read = record_field_value(field)?;
```

The doc directly above copy 2 states the single-source rule the custom-metadata half breaks (same file, :945-947):
```
/// A record field is read through the same table that decides a filter may name it
/// ([`FILTERABLE_RECORD_FIELDS`]), so the names this resolves a value for are exactly the
/// names [`validate_field_name`] admits — which the walk applies before this is reached.
```
The record-field half does go through one place (`record_field_value`, same file, :576-581); only the `CUSTOM_METADATA_PREFIX` reading is duplicated — the prefix constant itself is declared once at :541.

Test coverage that must stay unchanged by the collapse: `search_applies_the_documented_metadata_filter_operators` (tests/all/discovery_read_path.rs:1267, which drives `customMetadata.environment` with `$eq`/`$ne`/`$in` and a native boolean), `a_metadata_filter_selects_on_the_stored_metadata_whatever_the_registry_declares` (tests/all/discovery_read_path.rs:2089), and `a_malformed_filter_is_refused_whatever_the_store_holds` (tests/all/discovery_read_path.rs:1496, which pins the 400 for a field name no filter may carry: `"filters": { "nope": { "$eq": "x" } }`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs and read `validate_field_name` (lines 927-939) and `field_value` (lines 948-957).
2. Observe both strip `CUSTOM_METADATA_PREFIX` (declared once at line 541) to decide the same thing, and that only the first copy rejects an empty key (`is_some_and(|key| !key.is_empty())`).
3. Take the field name `"customMetadata."`: the admissibility copy refuses it with "is not a filterable field", while the lookup copy would resolve it to `metadata.get("")` — the two copies answer the same question differently.
4. Compare with the record-field half of the same two functions, which both go through the single lookup `record_field_value` (lines 576-581) after the already-fixed issue "The set of filterable record fields is spelled twice in the search handler"; the custom-metadata half was not collapsed with it.
5. Note that `field_value`'s own doc (lines 945-947) asserts the names it resolves are exactly the names `validate_field_name` admits, which the empty-key divergence contradicts.
