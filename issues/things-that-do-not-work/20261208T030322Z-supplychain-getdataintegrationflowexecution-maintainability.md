Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 62f81b42d1306d5de8b5e54e188247b8195c7f59

# The hand-written "wire shape schema + codec" rule is implemented four times in src/ops/types, and the copies have already drifted

_Filed: 2026-12-08T03:03:22Z_
_Operation: GetDataIntegrationFlowExecution | Class: maintainability_

> _Note: this issue was identified against the code base at commit `62f81b42d1306d5de8b5e54e188247b8195c7f59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate reports four structures whose wire form differs from the on-disk model's member list, so each one's `Schema`, `SerializableStruct` and `DeserializableStruct` is written out by hand instead of derived. The SAME emission rule — one `M_<MEMBER>` member schema per member with its wire name and index, a member the model does not declare given a shape id in `com.amazonaws.supplychain.recorded` and appended LAST, the `SCHEMA` listing them in that order, a `*_SCHEMA` static, and the serialize/deserialize pair that writes a `@required` member always and an optional one only when present — is spelled out FOUR separate times, in `flow_wire.rs`, `flow_execution_wire.rs`, `instance_wire.rs` and `event_load_wire.rs`.

`flow_wire.rs` already factored that rule into a macro family (`scn_shape_type!`, `scn_member_schema!`, `scn_write_member!`, `scn_read_member!`, `scn_write_present_member!`, `scn_member_value!`, `scn_schema_and_codec!`) and drives five structures through it from a member list. The other three modules cannot reach those macros — they are plain module-local `macro_rules!` with no `#[macro_export]`/`pub(crate) use` — so `flow_execution_wire.rs` declares a SECOND, narrower `member_schema!` macro under a verbatim copy of `flow_wire.rs`'s own doc sentence, and `instance_wire.rs` and `event_load_wire.rs` write every member schema, every write and every read out longhand. `const NAMESPACE` and `const RECORDED_NAMESPACE` are likewise declared once per module.

The copies have already drifted in their documentation: `instance_wire.rs` opens by calling `Instance` "the one structure of this service whose WIRE form carries members the on-disk model does not declare", which its three sibling modules contradict (`DataIntegrationFlow` carries `managedBy`/`triggerOptions`, each dataset end carries `datasetId`/`datasetType`, and `DataIntegrationFlowExecution` carries `arguments`). `DataIntegrationFlowExecutionWire` is exactly the case `scn_schema_and_codec!` was written for — a modelled shape plus one recorded member appended last — and it is hand-rolled anyway, so a change to how a recorded member is emitted has to be made in four places and can land in some but not others.

The fix is to lift the macro family out of `flow_wire.rs` into one module of its own (extending it with the one case it cannot yet express, a wholly recorded shape whose own `SCHEMA` sits in `RECORDED_NAMESPACE`, which is why `DataIntegrationFlowTriggerOptions` is hand-written 240 lines below the macro in the same file) and express the other three shapes through it. Every byte on the wire, every status and every message stays exactly as it is.

## Evidence

The factored rule, `services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/types/flow_wire.rs:185-198`:
```
/// The schema, the serializer and the deserializer for one structure, from the member list
/// given here: everything `#[smithy_macros::smithy(shape = ...)]` emits for a reported
/// shape, for a member list that may carry a member the on-disk model does not declare.
...
macro_rules! scn_schema_and_codec {
```
and its per-member helper, `flow_wire.rs:72-78`:
```
/// One member's schema, as the vendored codegen emits it: the member's shape id, its shape
/// type, its wire name and its index in the member list.
...
macro_rules! scn_member_schema {
```

The SECOND copy of that helper, with the same doc sentence verbatim — `flow_execution_wire.rs:159-162`:
```
/// One member's schema, as the vendored codegen emits it: the member's shape id, its shape
/// type, its wire name and its index in the member list.
macro_rules! member_schema {
    ($wire:literal, $ty:ident, $idx:literal) => {
```
used to hand-write `DataIntegrationFlowExecutionWire`'s ten member schemas and `SCHEMA` (`flow_execution_wire.rs:179-232`), its `serialize_members` (`:239-...`) and its `deserialize` (`:275-...`) — a modelled shape with one recorded member (`M_ARGUMENTS`, index 9, `com.amazonaws.supplychain.recorded#DataIntegrationFlowExecution$arguments`, `flow_execution_wire.rs:198-210`) appended last, which is precisely the shape `scn_schema_and_codec!` takes.

The THIRD copy, `instance_wire.rs:48-229` (thirteen longhand `Schema::new_member` blocks plus `SCHEMA`), `:236-279` (`serialize_members`) and `:281-372` (`deserialize`, a thirteen-arm `match member.member_index()`).

The FOURTH copy, `event_load_wire.rs:44-97` (`SCHEMA` + three member schemas), `:104-121` (`serialize_members`), `:123-159` (`deserialize`).

The duplicated preamble, word for word in three of the four — `flow_wire.rs:6-9`, `flow_execution_wire.rs:6-9`, `instance_wire.rs:6-9`:
```
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives a structure's
//! `Schema`, its serializer and its deserializer from the model's member list, and it admits
//! EXACTLY that list: a Rust field with no member behind it is a compile error, so a member
//! the service really reports but the on-disk model omits cannot be declared through the
```
and the per-module constants repeated: `flow_wire.rs:49` / `flow_wire.rs:53`, `flow_execution_wire.rs:42` / `:46`, `instance_wire.rs:43` / `:46`, `event_load_wire.rs:28` — all `const NAMESPACE: &str = "com.amazonaws.supplychain";` / `const RECORDED_NAMESPACE: &str = "com.amazonaws.supplychain.recorded";`.

The drift this has already produced — `instance_wire.rs:3-4`:
```
//! The schema and the codec for [`Instance`], the one structure of this service whose WIRE
//! form carries members the on-disk model does not declare.
```
against `flow_wire.rs:10-12`:
```
//! the derive at all. The flow read answers three such members — `managedBy` and
//! `triggerOptions` on the flow itself, and `datasetId`/`datasetType` on each dataset end of
//! its pipeline
```
and `flow_execution_wire.rs:10-11`:
```
//! A recorded flow-execution response carries one such member — `arguments`,
//! the arguments the run was carried out with
```

And the fifth, in-file copy: `flow_wire.rs:434-484` writes `DataIntegrationFlowTriggerOptions`' `M_TRIGGER_TYPE`, `SCHEMA`, `SerializableStruct` and `DeserializableStruct` by hand, 240 lines below the `scn_schema_and_codec!` macro declared at `flow_wire.rs:194` in the same module.

Test coverage that pins these projections and must stay green unchanged:
- `tests/all/flow_executions.rs:390` — "RULE: the read reports exactly the stored run — every member it holds, and nothing for …"
- `tests/all/data_integration_flows.rs:3303` — "RULE: a member the model does not declare is reported by exactly the reads whose recorded …"
- `tests/all/instance_domain_projection.rs:444` — "RULE: every operation answering an `Instance` reports the instance's domain label and …"
- `tests/all/data_integration_event_send.rs:581` — "RULE: an event type that names no target of its own is loaded into the dataset the …"

## Steps to Reproduce

1. Open `services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/types/flow_wire.rs` and read lines 55-258: the macro family `scn_shape_type!` / `scn_member_schema!` / `scn_write_member!` / `scn_read_member!` / `scn_write_present_member!` / `scn_member_value!` / `scn_schema_and_codec!`, which emits a reported shape's schema, serializer and deserializer from a member list, with `recorded(...)` for a member the model does not declare.
2. Note it is a plain module-local `macro_rules!` — no `#[macro_export]`, no `pub(crate) use` — so no sibling module in `src/ops/types/` can invoke it.
3. Open `flow_execution_wire.rs` and compare lines 159-161 with `flow_wire.rs:72-74`: the same doc sentence verbatim, above a second `member_schema!` macro; then read lines 179-232, 239-274 and 275-342, which re-implement the schema, the serializer and the deserializer for `DataIntegrationFlowExecutionWire` — a modelled shape plus one recorded member appended last, exactly `scn_schema_and_codec!`'s case.
4. Open `instance_wire.rs:48-372` and `event_load_wire.rs:44-159`: the same rule written out longhand a third and a fourth time, each with its own `NAMESPACE`/`RECORDED_NAMESPACE` constants.
5. Compare `instance_wire.rs:3-4` ("the one structure of this service whose WIRE form carries members the on-disk model does not declare") with `flow_wire.rs:10-12` and `flow_execution_wire.rs:10-11`, which name three more such structures: the copies have already drifted.
6. Read `flow_wire.rs:434-484`: `DataIntegrationFlowTriggerOptions` is hand-written in the same file as the macro, because the macro cannot yet place a wholly recorded shape's own `SCHEMA` in `RECORDED_NAMESPACE` — the one case the shared form has to grow to cover.
