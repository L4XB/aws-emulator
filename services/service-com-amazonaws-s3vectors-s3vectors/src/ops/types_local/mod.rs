// SPDX-License-Identifier: CC0-1.0

//! This service's HAND-AUTHORED shapes: the modelled `ValidationException` and the
//! `ValidationExceptionField` it carries.
//!
//! WHY THIS MODULE EXISTS. `ValidationException` is one of the errors the model binds
//! to EVERY operation of this service (`smithy_query(query="digest")` lists it under
//! `common_errors`), and it is the shape every refusal of a bad request travels in —
//! `crate::service::validation` for a modelled constraint, `crate::state` for a rule a
//! handler enforces. The scaffold op-stub generator does not render it into
//! `src/ops/types/`: it renders only the per-operation error shapes, which for this
//! model do not include it, so the struct, the `ValidationExceptionField` it carries
//! and the `SCHEMA_VALIDATION_EXCEPTION` static each operation's generated error enum
//! references by name have to be declared by hand.
//!
//! WHY NOT IN `src/ops/types/`. Every file there carries `@generated`: a model update
//! rewrites it from the model, so a declaration added to `shared_types.rs` is dropped
//! by the next refresh and the crate stops building — which is exactly what happened to
//! the declarations this module now owns. This module is therefore a module DIRECTORY
//! of its own, which nothing generates and no refresh rewrites (the `src/ops/*.rs` scan
//! in `build.rs` never mistakes a directory for an operation).
//!
//! WHERE ITS `mod` LINE LIVES. In the rendered `src/ops/types/mod.rs`, which declares
//! this directory itself (`#[path = "../types_local/mod.rs"] mod local;`) and re-exports
//! it like every module it renders — so a handler's own `use super::types::*;` already
//! resolves these shapes. That is the ONLY declaration: compiling this file from a
//! second `mod` line elsewhere would give the crate two unrelated copies of every shape
//! below. `crate::service::types_local` is a re-export of this one instance, kept
//! because that is the name handlers, `crate::state` and `crate::service::validation`
//! reach these shapes by.
//!
//! Each shape is declared through the same `#[smithy_macros::smithy(shape = …)]` derive
//! the rendered modules use, against the same on-disk model, so the members, their wire
//! names and the schema statics are the model's own — nothing here restates the model.
//! A handler reaches these shapes with `use crate::service::types_local::*;` beside its
//! `use super::types::*;`.

// `#[smithy_macros::smithy(...)]` expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module — the same line every
// rendered type module and every handler carries.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-s3vectors-s3vectors.json");

/// "The requested action isn't valid." — HTTP 400, the error code `ValidationException`
/// (`smithy_query(query="shape", shape="ValidationException")`).
///
/// `message` is `@required`; `fieldList` is "a list of specific validation failures that
/// are encountered during input processing", the machine-readable half of the body a
/// client reads the failing input from.
#[smithy_macros::smithy(shape = "com.amazonaws.s3vectors#ValidationException")]
#[derive(Debug, Clone, Default)]
pub struct ValidationException {
    pub message: String,
    pub field_list: Option<Vec<ValidationExceptionField>>,
}

/// One entry of [`ValidationException::field_list`]: "a path about the validation
/// exception" and "a message about the validation exception", both `@required`
/// (`smithy_query(query="shape", shape="ValidationExceptionField")`).
#[smithy_macros::smithy(shape = "com.amazonaws.s3vectors#ValidationExceptionField")]
#[derive(Debug, Clone, Default)]
pub struct ValidationExceptionField {
    pub path: String,
    pub message: String,
}
