// SPDX-License-Identifier: CC0-1.0

//! The error shapes this service's operations answer with, declared from the
//! crate's own Smithy model.
//!
//! WHY THEY LIVE HERE. Every one of them is a SERVICE-level error — the model binds
//! them to the service shape, so each operation inherits all of them rather than
//! declaring any — and the scaffold's type generator renders the shapes it reaches
//! from an operation's input, output and own error list, so a service-level error
//! shape is one no `types/<...>_types.rs` carries. They are modelled shapes all the
//! same, so they are declared the way every other modelled shape in this crate is:
//! `#[smithy_macros::smithy(shape = …)]` against the model file, which is what gives
//! each one its shape id, its member names, its error class and the HTTP status the
//! model states for it. Nothing about the wire is written out by hand.
//!
//! The module is reached through [`crate::service::types_local`] rather than through
//! `types/mod.rs`, because that file carries `@generated`: a model update rewrites it
//! listing exactly the modules the generator rendered, so a `mod` line added to it
//! does not survive one. An operation picks these names up with
//! `use crate::service::types_local::*;` beside its `use super::types::*;`.
//!
//! What each refusal CARRIES is not decided here: `crate::state` words every one of
//! them, and each operation's own error enum says which of its variants a verdict
//! travels in.
#![allow(unused_imports)]

use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-interconnect-interconnect.json");

/// "The request specifies a resource that does not exist on the server." Client
/// error, HTTP 404, with an OPTIONAL message.
#[smithy_macros::smithy(shape = "com.amazonaws.interconnect#ResourceNotFoundException")]
#[derive(Debug, Clone, Default)]
pub struct ResourceNotFoundException {
    pub message: Option<String>,
}

/// "The input fails to satisfy the constraints specified." Client error, HTTP 400,
/// with a `@required` message.
#[smithy_macros::smithy(shape = "com.amazonaws.interconnect#InterconnectValidationException")]
#[derive(Debug, Clone, Default)]
pub struct InterconnectValidationException {
    pub message: String,
}

/// "The request was denied due to incorrect client supplied parameters." Client
/// error, HTTP 400, with a `@required` message.
#[smithy_macros::smithy(shape = "com.amazonaws.interconnect#InterconnectClientException")]
#[derive(Debug, Clone, Default)]
pub struct InterconnectClientException {
    pub message: String,
}

/// "The request resulted in an exception internal to the service." SERVER error,
/// HTTP 500, with a `@required` message.
#[smithy_macros::smithy(shape = "com.amazonaws.interconnect#InterconnectServerException")]
#[derive(Debug, Clone, Default)]
pub struct InterconnectServerException {
    pub message: String,
}

/// "The requested operation would result in the calling principal exceeding their
/// allotted quota." Client error, HTTP 402, with an OPTIONAL message.
#[smithy_macros::smithy(shape = "com.amazonaws.interconnect#ServiceQuotaExceededException")]
#[derive(Debug, Clone, Default)]
pub struct ServiceQuotaExceededException {
    pub message: Option<String>,
}
