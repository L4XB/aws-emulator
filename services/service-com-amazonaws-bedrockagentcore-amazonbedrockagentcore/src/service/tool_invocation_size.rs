// SPDX-License-Identifier: CC0-1.0

//! How LARGE a tool-invocation request this endpoint reads at all.
//!
//! THE RULE: `InvokeCodeInterpreter` serves a request body of up to
//! [`MAX_TOOL_INVOCATION_BYTES`] INCLUSIVE — the recorded service serves a `writeFiles` call of
//! exactly that size and stores its file whole — and refuses one byte more BEFORE any tool runs,
//! with the front door's own verdict: HTTP 413 and the one sentence naming the cap it enforced
//! (`::service_common::front_door::content_length_exceeded_response`), under the text media type
//! and with no modelled error shape anywhere in it, because the layer ahead of the service
//! refused the call rather than the service itself.
//!
//! WHY A WRAPPER AND NOT A LINE IN THE HANDLER: the bound is on the request's own length, and a
//! handler is handed its deserialized INPUT — the bytes the caller sent are no longer there to
//! count. The wrapper around the operation is where the request still is, which is also where
//! the real service judges it: ahead of deserialization, of input validation and of the handler.
//! The one wrapper is the tree's shared one; this module only states the figure it enforces, the
//! way the memory write surface states its own ([`crate::service::memory_write_size`]).

/// The longest request body the tool-invocation route reads at all, in bytes.
///
/// RECORDED: a body of exactly 100,000,000 bytes is served and a body of 100,000,001 is refused,
/// so the bound is INCLUSIVE — the largest body served rather than a ceiling the body must stay
/// below. The model declares no such bound (`InvokeCodeInterpreter`'s members carry no `@length`
/// covering the whole request), so this is the recorded ceiling rather than a modelled one.
///
/// `pub` because it is the endpoint's own published figure: the suite that pins this rule sends
/// a body of exactly this many bytes.
pub const MAX_TOOL_INVOCATION_BYTES: usize = 100_000_000;
