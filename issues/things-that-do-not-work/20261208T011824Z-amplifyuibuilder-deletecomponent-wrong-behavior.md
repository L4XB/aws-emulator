Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 826b89dcb0f53e9f5bc029dcc053d4ee94058237

# The four Unit output schemas claim `with_http` carries the modelled response status, while the call passes no status and the framework reads it from SUCCESS_STATUS

_Filed: 2026-12-08T01:18:24Z_
_Operation: DeleteComponent | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `826b89dcb0f53e9f5bc029dcc053d4ee94058237`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The four operations of this service whose output targets `smithy.api#Unit` — `DeleteComponent`, `DeleteForm`, `DeleteTheme` and `PutMetadataFlag` — each hand-write their output schema, and each carries the same two-sentence comment above it:

    // `with_http` carries this operation's modelled response status. Remove it and
    // the status falls back to the protocol default, so a modelled 204 answers 200.

Both sentences describe something the code under them does not do.

1. The call the comment is about passes NO status: `HttpTrait::new("DELETE", "/app/{appId}/environment/{environmentName}/components/{id}", None)` — the third argument is the `@http` code slot, and it is `None`. The model declares `code: 200, codeDefaulted: true` for both `DeleteComponent` and `PutMetadataFlag` (`smithy_query(query="operation", operation="DeleteComponent,PutMetadataFlag")`), so nothing of that modelled status reaches the schema.

2. The status the response actually carries comes from the operation's own `SUCCESS_STATUS` const, declared in the SAME file 70-odd lines below the comment. For a Unit output the vendored restJson1 serializer takes `collected.status_code.unwrap_or(success_status)`, where `collected.status_code` is only ever filled by an `@httpResponseCode`-bound member (none of these outputs has one), and the empty body is chosen from the shape id alone (`is_unit_shape` compares `smithy.api#Unit`). So removing the `with_http` chain call cannot move the status at all — the second sentence describes an outcome that is not reachable.

The crate's own generator states the opposite rule in as many words, and the other 24 outputs of this service follow it: the derive attaches `@http` only to a shape that is some operation's INPUT, and its comment says the status "is never attached to a shape at all". So this service's non-Unit outputs carry no `with_http` whatever and still answer their modelled 200, which is the control case for the claim.

The consequence is an editor's, not a client's: the comment points whoever has to change one of these statuses (or who is auditing why `SUCCESS_STATUS` exists) at an inert line, and it pins an `@http` trait onto an output shape as if it were load-bearing — in four places, so the wrong rule is stated four times. No response moves either way, which is why this is LOW.

## Evidence

The claim, written out four times — `src/ops/delete_component.rs:79-91`:
```rust
impl DeleteComponentOutput {
    // `with_http` carries this operation's modelled response status. Remove it and
    // the status falls back to the protocol default, so a modelled 204 answers 200.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    )
    .with_http(::aws_smithy_schema::traits::HttpTrait::new(
        "DELETE",
        "/app/{appId}/environment/{environmentName}/components/{id}",
        None,
    ));
```
The same comment and the same `None` status slot at `src/ops/delete_form.rs:80-91`, `src/ops/delete_theme.rs:81-92` and `src/ops/put_metadata_flag.rs:83-94`.

The status the same file actually answers with — `src/ops/delete_component.rs:157`:
```rust
    const SUCCESS_STATUS: u16 = 200u16;
```

What the framework does with a Unit output — `vendor/smithy-schema-server/src/rest_json.rs:230` and `:255`:
```rust
        let is_unit = crate::http_binding::is_unit_shape(output_schema);
...
            let status_code = collected.status_code.unwrap_or(success_status);
```
and `vendor/smithy-schema-server/src/http_binding.rs:40-43`, which decides the empty body from the shape id alone:
```rust
pub(crate) fn is_unit_shape(schema: &Schema) -> bool {
    let id = schema.shape_id();
    id.namespace() == "smithy.api" && id.shape_name() == "Unit"
}
```
Neither reads the output schema's `@http`.

The rule the crate's own generator states, `vendor/smithy-macros/src/lib.rs:2866-2874`:
```rust
    // Bake `method` + `uri` onto this shape's `Schema` only when it is the
    // INPUT of an operation. ... The success status is NOT baked here: it is an
    // operation fact (two operations may share one output shape yet return
    // different codes), carried on `Operation::SUCCESS_STATUS` and read from
    // there at serialize time — so an output shape gets no `@http` and the
    // status code is never attached to a shape at all. The code slot is left
    // `None`, which the schema reads as the unused default.
```
and the guard that implements it (`vendor/smithy-macros/src/lib.rs:2885-2887`): `if input_target != Some(shape_id) { continue; }` — so every macro-derived output of this service (e.g. `src/ops/types/list_components_types.rs:23-28`, `ListComponentsOutput`) carries no `with_http` and still answers 200.

The model gives these two operations no non-default code to carry: `smithy_query(query="operation", operation="DeleteComponent,PutMetadataFlag")` reports `"http": {... "code": 200, "codeDefaulted": true}` and `"output_shape": "Unit"` for both.

Test coverage of the behaviour that must not change: `tests/all/form_delete.rs:15` ("empty 200 (`DeleteFormResponse` targets `Unit`, so the status is the whole answer)") and `:408`; `tests/all/theme_deletion.rs:230-236`; `tests/all/response_front_door.rs:325` ("PutMetadataFlag: a Unit output on a write") and `:333` ("DeleteComponent: a Unit output"). Nothing anywhere pins the quoted comment.

## Steps to Reproduce

1. Open services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/ops/delete_component.rs at line 80 and read the comment: "`with_http` carries this operation's modelled response status. Remove it and the status falls back to the protocol default, so a modelled 204 answers 200."
2. Read the three lines it sits on (delete_component.rs:87-91): the third argument of `HttpTrait::new` — the `@http` code slot — is `None`, so no status is carried.
3. Read the same file at line 157: `const SUCCESS_STATUS: u16 = 200u16;` — the operation's status lives there.
4. Read vendor/smithy-schema-server/src/rest_json.rs:230 and :255: for a Unit output the serializer answers `collected.status_code.unwrap_or(success_status)`, and vendor/smithy-schema-server/src/http_binding.rs:40-43 decides the empty body from the shape id; neither consults the output schema's `@http`.
5. Read vendor/smithy-macros/src/lib.rs:2866-2887: the generator attaches `@http` only to an operation's INPUT shape and states that the status code "is never attached to a shape at all" — and confirm with src/ops/types/list_components_types.rs:23-28 that this service's other outputs carry no `with_http` yet answer 200.
6. Confirm the claim is repeated verbatim at src/ops/delete_form.rs:80-81, src/ops/delete_theme.rs:81-82 and src/ops/put_metadata_flag.rs:83-84.
