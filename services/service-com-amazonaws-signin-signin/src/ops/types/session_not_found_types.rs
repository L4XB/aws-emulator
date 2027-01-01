// SPDX-License-Identifier: CC0-1.0

//! The `ResourceNotFoundException` a SESSION lookup serializes.
//!
//! One shape, two wire bodies. A refusal about a resource of the account's SignIn
//! resource-based policy, or about a console-authorization configuration, carries the
//! OAuth 2.0 `error` code beside `message` and is built from the shape declared in
//! `shared_types`. A refusal about a SESSION carries `message` alone: the sentence names
//! the member that addressed the session (`sessionArn`), and the recorded 404 of that
//! lookup carries no `error` member at all — a client deserializing it would otherwise
//! see a member the service never sends.
//!
//! The model marks both members `@required`, which leaves a `@required` member
//! non-`Option` and therefore always written, so the only way to keep one OFF the wire is
//! to declare it unsupported — which is what this module's copy of the shape does.
//!
//! This module is deliberately NOT glob-re-exported by `types/mod.rs`: both copies carry
//! the Rust name the operation error enums must use (`ResourceNotFoundException`, the name
//! of the shape), so two globs exporting it would make every use of the name ambiguous. An
//! operation that serializes this copy imports it by path, which shadows the glob.

#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-signin-signin.json");

/// `ResourceNotFoundException` as a session lookup puts it on the wire: `message` only.
///
/// `error` is declared unsupported, so it is absent from this shape's schema and from the
/// body the framework writes, rather than being filled with the OAuth 2.0 enum value that
/// belongs on the refusals which do carry the member.
#[smithy_macros::smithy(
    shape = "com.amazonaws.signin#ResourceNotFoundException",
    unsupported = ["error"]
)]
#[derive(Debug, Clone, Default)]
pub struct ResourceNotFoundException {
    pub message: String,
}
