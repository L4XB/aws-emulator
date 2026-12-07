// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `get_log_object` operation.
//!
//! Hand-authored rather than generated: `GetLogObject`'s output member `fieldStream`
//! targets a `@streaming` union, so the op-stub generator emitted neither the operation
//! nor its shapes (`src/ops/SKIPPED_STUBS.md`).
//!
//! Only the REQUEST shape is declared, in full, so the framework's own deserializer fills
//! it from the awsJson body and `constraints::validate` checks it against the model's
//! `@length` traits — the request half is judged by the model, not by hand.
//! `GetLogObjectResponse`'s only member is the `@streaming` payload, so there are no
//! modelled response headers to serialize; beside it is the structure the output union's
//! `fields` member targets, which is what one resolved object's bytes are framed in
//! ([`crate::ops::get_log_object`]). The union itself is never constructed: an event is
//! framed by its member name, so only the member's target shape needs a Rust type.
//!
//! Each structure is declared exactly once across this service's `types/` modules, and
//! `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json");

/// `GetLogObjectRequest`: which large log object to stream, and whether its data
/// protection masking is lifted.
#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchlogs#GetLogObjectRequest")]
#[derive(Debug, Clone, Default)]
pub struct GetLogObjectInput {
    pub log_object_pointer: String,
    pub unmask: bool,
}

/// The `fields` member of `GetLogObjectResponseStream`: "the actual log data content
/// returned in the streaming response", which for a resolved large log object is the
/// portion of the record's field that object holds.
#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchlogs#FieldsData")]
#[derive(Debug, Clone, Default)]
pub struct FieldsData {
    pub data: Option<::aws_smithy_types::Blob>,
}
