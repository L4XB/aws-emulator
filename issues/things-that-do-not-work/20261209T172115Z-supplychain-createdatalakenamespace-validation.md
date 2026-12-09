Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 0eacd9234c9fdde7e1a8056a64190935ccf138e7

# Writes into an instance whose deletion was accepted are served and then silently discarded: only UpdateInstance asks the state gate the crate says refuses "a mutation"

_Filed: 2026-12-09T17:21:15Z_
_Operation: CreateDataLakeNamespace | Class: validation_

> _Note: this issue was identified against the code base at commit `0eacd9234c9fdde7e1a8056a64190935ccf138e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteInstance` does not remove an instance: it moves the record to `Deleting` and records when the removal falls due, and the crate documents that during that window "a mutation is refused by the state gate". But the gate (`InstanceRecord::is_active()` + `INSTANCE_NOT_ACTIVE_MESSAGE`) has exactly ONE caller in the whole crate — `UpdateInstance`. Every other write addressed to a live-but-`Deleting` instance asks only `instance_authorization::instance_refusal`, which tests existence alone (`store.instances.contains_key(instance_id)`) and therefore passes for an instance that is settling its deletion.

So `CreateDataLakeNamespace` — and the same way `CreateDataLakeDataset`, `CreateDataIntegrationFlow`, `UpdateDataLakeNamespace`, `UpdateDataLakeDataset`, `UpdateDataIntegrationFlow`, `SendDataIntegrationEvent`, `TagResource`/`UntagResource` — answers 200 for a request issued after the deletion was accepted, inserts the record, and the very next call that observes the store past `INSTANCE_DELETION_DELAY` runs `materialize_due_transitions` -> `remove_instance` -> `drop_instance_namespaces`, which throws that record away. The caller is told the create succeeded, can read the namespace back once, and then the namespace (and the tags it carried) is gone without the caller having deleted anything — while the sibling mutation on the same instance in the same window is refused 400 "Instance must be in Active state to perform this operation."

The defect is the inconsistency: one handler applies the crate's state gate and every other write to the same instance skips it, so one deletion window produces both a refusal and a silently-discarded success.

## Evidence

The crate's own statement of the rule, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:90-99 (`INSTANCE_DELETION_DELAY`):
```
/// because `Deleting` is a state the recorded service lets a caller OBSERVE: an instance
/// whose deletion has been accepted is still addressable while it settles — a read reports
/// it in `Deleting` and a mutation is refused by the state gate
/// ([`INSTANCE_NOT_ACTIVE_MESSAGE`]) rather than as a not-found — and only once the span
/// has passed does the record, and everything addressed by it, cease to exist.
pub const INSTANCE_DELETION_DELAY: Duration = Duration::from_secs(3);
```
and state.rs:69-78 (`INSTANCE_NOT_ACTIVE_MESSAGE`): "How this service refuses a call that asks to MUTATE an instance which is not in `Active` ... Stated once, here, so every operation gated on an instance's state states one sentence."

The only handler that asks it, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/update_instance.rs:179-190:
```
        // A mutation of an instance is served only while the instance is `Active`: an
        // instance still initializing, or already settling an accepted deletion, is
        // refused by the STATE machine (`ValidationException`, HTTP 400) rather than as a
        // not-found, because the instance does exist and nothing about it changes.
        if !record.is_active() {
```
A repo-wide grep for the gate finds that one caller only: `is_active|INSTANCE_NOT_ACTIVE_MESSAGE` matches state.rs:77, state.rs:97, state.rs:267 (the definition) and update_instance.rs:183,186 — nothing else.

The handler that skips it, src/ops/create_data_lake_namespace.rs:178-187 (existence only) and :261-264 (the insert):
```
        if let Some(message) =
            crate::service::instance_authorization::instance_refusal(&store, &input.instance_id)
        { ... }
...
        store.namespaces.insert(
            crate::state::namespace_key(&input.instance_id, &input.name),
            record,
        );
```
with `instance_refusal` testing existence alone, src/service/instance_authorization.rs:81-91: `if store.instances.contains_key(instance_id) { return None; }`.

The window the write lands in, src/ops/delete_instance.rs:184-190: "Accepting the deletion moves the instance to `Deleting` and records WHEN the removal falls due; the record and everything addressed by it stay in the store until then" -> `record.begin_deletion(now)`.

The silent discard, src/state.rs:1584-1592 (`materialize_due_transitions`) -> state.rs:1622-1630 (`remove_instance`), which calls `drop_instance_namespaces(instance_id)`: "Every other resource of this service is addressed by an `instanceId`, so none of them outlives the instance whose deletion removed it".

Test coverage: tests/all/instance_deletion_window.rs:377-446 pins the gate for `UpdateInstance` only ("RULE: a mutation of an instance is served only while the instance is `Active`", exercised with PATCH /api/instance/{id} in the `"while Deleting"` row). No test covers a data-lake, flow, event or tag write issued inside the same window.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. DELETE /api/instance/{instanceId} — 200, and the returned instance reports `state` = `Deleting`.
3. Immediately PATCH /api/instance/{instanceId} with {"instanceDescription":"x"} — 400 ValidationException "Instance must be in Active state to perform this operation." (the state gate).
4. Immediately PUT /api/datalake/instance/{instanceId}/namespaces/orders with {"description":"created during the deletion window"} — 200, a namespace record is inserted and GET of the same path answers 200 for it.
5. Wait longer than INSTANCE_DELETION_DELAY (3s) and call GET /api/datalake/instance/{instanceId}/namespaces/orders — 403 AccessDeniedException (the instance, and the namespace created with a 200, are gone), so the same window both refused a mutation and accepted one it then destroyed.
