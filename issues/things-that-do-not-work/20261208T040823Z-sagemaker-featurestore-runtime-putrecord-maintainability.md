Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: ffe04f13df67a3ad1523a72caa6f8c20bde2ac1a

# The "replicate this write into the group's OfflineStore" guard-and-call is written out four times, once per writing handler

_Filed: 2026-12-08T04:08:23Z_
_Operation: PutRecord | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ffe04f13df67a3ad1523a72caa6f8c20bde2ac1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every write path of this crate decides, and then performs, the offline replication with the same two-part guard and the same six-argument call, copied verbatim into four handlers:

```
if crate::state::targets_offline_store(<the request's target_stores>) {
    if let Some(delivery) = definition.offline_store.as_ref() {
        crate::state::offline_store::replicate(
            ctx.callback(),
            &crate::state::request_region(ctx),
            <group name>,
            delivery,
            &<the row>,
            ::std::time::SystemTime::now(),
        ).await;
    }
}
```

The rule itself — "a write of this data plane is appended to the offline store when the request targets the OfflineStore and the control plane gave the group an `OfflineStoreConfig`, under that group's own delivery" — is stated once in prose (`state/offline_store.rs` module doc, `state::targets_offline_store`'s doc), but its IMPLEMENTATION lives four times: `put_record.rs:302-314`, `delete_record.rs:345-361`, `update_record.rs:531-532` + `551-563`, and `batch_write_record.rs:365-373` + `382-392`. Only the ROW differs between the copies (`OfflineRecord::of` vs `OfflineRecord::delete_marker`) and, for the batch, when the awaited write happens relative to the store guard.

That is four copies of one branch that can drift independently: a change to the condition (which group has somewhere to append to, which region/instant the object is keyed by) has to be made in four places, and a path that forgets one copy silently stops replicating while still answering 200 — the failure mode is invisible in the response, because the replication deliberately does not affect what the call answers its client (`offline_store.rs:221-224`).

The fix is to state the guard and the call once — e.g. one `crate::state::offline_store` entry point taking `(ctx, &definition, target_stores, &row)` that the three single-record handlers await directly and that `BatchWriteRecord` reuses for the rows it collected under its store guard — leaving every response byte and every existing test unchanged.

## Evidence

The rule, stated once in prose — services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/state/offline_store.rs:5-16:
```
//! "If a new record's EventTime is greater, the new record is written to both the
//! OnlineStore and OfflineStore. Otherwise, the record is a historic record and it is
//! written only to the OfflineStore" (`PutRecord`): so every whole-record write of this data
//! plane into a feature group the control plane gave an `OfflineStoreConfig` replicates that
//! record into the group's offline location, whether or not the online store took it. A
//! DELETION appends to the same location rather than ingesting ... A PARTIAL
//! update appends too
```
and services/.../src/state.rs:1066-1073:
```
/// Whether a `TargetStores` list includes the OfflineStore a record is replicated into.
///
/// Read the same way as [`targets_online_store`], for the same sentence: an absent list is
/// every store the feature group uses, so a request that names no `TargetStores` replicates
/// into the offline store of a group that has one.
pub fn targets_offline_store(target_stores: Option<&Vec<String>>) -> bool {
```

Copy 1 — services/.../src/ops/put_record.rs:302-314:
```
        if crate::state::targets_offline_store(input.target_stores.as_ref()) {
            if let Some(delivery) = definition.offline_store.as_ref() {
                crate::state::offline_store::replicate(
                    ctx.callback(),
                    &crate::state::request_region(ctx),
                    &key,
                    delivery,
                    &crate::state::offline_store::OfflineRecord::of(&definition, &input.record),
                    ::std::time::SystemTime::now(),
                )
                .await;
            }
        }
```

Copy 2 — services/.../src/ops/delete_record.rs:345-361:
```
        if crate::state::targets_offline_store(input.target_stores.as_ref()) {
            if let Some(delivery) = definition.offline_store.as_ref() {
                crate::state::offline_store::replicate(
                    ctx.callback(),
                    &crate::state::request_region(ctx),
                    &definition.name,
                    delivery,
                    &crate::state::offline_store::OfflineRecord::delete_marker(
                        &definition,
                        &identifier,
                        &input.event_time,
                    ),
                    ::std::time::SystemTime::now(),
                )
                .await;
            }
        }
```

Copy 3 — services/.../src/ops/update_record.rs:531-532 and 551-563:
```
            let offline_row = crate::state::targets_offline_store(input.target_stores.as_ref())
                .then(|| updated.project(None));
...
        if let Some(row) = offline_row {
            if let Some(delivery) = definition.offline_store.as_ref() {
                crate::state::offline_store::replicate(
                    ctx.callback(),
                    &crate::state::request_region(ctx),
                    &key,
                    delivery,
                    &crate::state::offline_store::OfflineRecord::of(&definition, &row),
                    ::std::time::SystemTime::now(),
                )
                .await;
            }
        }
```

Copy 4 — services/.../src/ops/batch_write_record.rs:365-373 and 382-392:
```
            if crate::state::targets_offline_store(entry.target_stores.as_ref()) {
                if let Some(delivery) = definition.offline_store.as_ref() {
                    offline_writes.push((
                        definition.name.clone(),
                        delivery.clone(),
                        crate::state::offline_store::OfflineRecord::of(definition, &entry.record),
                    ));
                }
            }
...
        for (group_name, delivery, record) in &offline_writes {
            crate::state::offline_store::replicate(
                ctx.callback(),
                region_ref,
                group_name,
                delivery,
                record,
                written_at,
            )
            .await;
        }
```

Test coverage that must stay unchanged by a consolidation: tests/all/offline_store_replication.rs:472 `an_ingested_record_is_replicated_into_the_offline_store_its_role_may_write`, :778 `a_batch_write_replicates_every_entry_including_a_historic_one`, :923 `every_deletion_the_service_accepts_appends_one_more_marker`, :1380 `an_accepted_update_is_replicated_into_every_store_the_request_targets`; tests/all/offline_store_object_visibility.rs:436 `an_ingested_record_is_a_non_empty_object_under_the_configured_prefix`, :607 `a_deletion_appends_the_deleted_record_marker_to_the_configured_prefix`; tests/all/offline_store_failed_replication_trace.rs:421 `every_offline_delivery_that_is_not_made_is_traced`; tests/all/batch_write_record_capacity_refusal.rs:421 `an_entry_reported_unprocessed_is_written_into_neither_store`, :588 `an_entry_the_online_store_does_not_take_is_still_replicated`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/put_record.rs and read lines 302-314: the guard `targets_offline_store(...) && definition.offline_store.as_ref()` plus the `offline_store::replicate(ctx.callback(), &request_region(ctx), <group>, delivery, &row, SystemTime::now())` call.
2. Read delete_record.rs:345-361, update_record.rs:531-532 + 551-563 and batch_write_record.rs:365-373 + 382-392: the same guard and the same call, with only the row (and, for the batch, the deferral) differing.
3. `grep -n 'targets_offline_store\|offline_store.as_ref\|offline_store::replicate' src/ops/*.rs` lists the guard in four handlers and the call in four handlers, while `crate::state` holds exactly one copy of each of the crate's other shared write rules (`undeclared_target_store`, `declared_ttl_seconds`, `effective_ttl_seconds`, `prepare_record`).
4. Change the condition in one copy only (for example, which instant the object is keyed by) and observe that the other three paths keep the old rule, with no test or response byte signalling the divergence, because `replicate`'s outcome is deliberately dropped by every caller (offline_store.rs:221-224).
