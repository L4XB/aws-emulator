// SPDX-License-Identifier: CC0-1.0

//! How this service's `restJson1` documents carry a member the answer has no value for.
//!
//! RULE: a document SES API v2 answers with NAMES the member it is a document of — a member
//! the service has no value for is written with JSON `null` rather than left out — so a
//! client can tell "the service stated nothing here" from "the service stated nothing at
//! all". Two documents are written that way, under the two rules that are each shared with
//! every other service of their class:
//!
//! * an ERROR document always carries the error shape's `message` member
//!   ([`service_common::error_message_member`], [`MessagePresentRestJson`]); and
//! * a SUCCESS body whose output shape declares a SINGLE body member states that member,
//!   whatever value it has ([`service_common::stated_output_members`],
//!   [`StatedOutputRestJson`] under [`StatedOutputs::OneMemberDocuments`]). Such a body IS
//!   that member: an answer that dropped it would name neither the member nor what the
//!   answer is about.
//!
//! Recorded behaviour is what fixes the second rule, and what fixes WHICH shapes it covers:
//! the recorded 200 for `GetConfigurationSetEventDestinations` on a configuration set holding
//! no event destination carries `EventDestinations` with a JSON `null` — not an empty array,
//! and not the empty object the generic serializer renders for an output it was handed no
//! member for. A shape declaring several members is left to the framework's own rendering,
//! which every recorded multi-member body of this service agrees with.
//!
//! [`SesDocuments`] is the codec `service.rs` hands the dispatch sequence through
//! [`smithy_server_runtime::Service::override_protocol`] — the one seam a service owns over
//! the documents it writes, `vendor/` being read-only and the generated serializer writing an
//! absent optional member by writing NOTHING. It is the success rule's codec over the error
//! rule's, so each rule is stated once and no handler, shape declaration or response
//! projection mentions the rendering at all.
//!
//! Everything else — routing, request deserialization, the status, `x-amzn-errortype`, and
//! the value of every member the service DID supply — is the framework's own `restJson1`
//! protocol, delegated to unchanged, byte for byte.

pub use service_common::error_message_member::MessagePresentRestJson;
pub use service_common::stated_output_members::{StatedOutputRestJson, StatedOutputs};

/// This service's codec: the success document of [`StatedOutputRestJson`] over the error
/// document of [`MessagePresentRestJson`].
pub type SesDocuments = StatedOutputRestJson<MessagePresentRestJson>;

/// Build it once, at service construction: `Service::override_protocol` hands back a borrow
/// of it and must never build one per request.
#[must_use]
pub fn ses_documents() -> SesDocuments {
    StatedOutputRestJson::over_one_member_documents(MessagePresentRestJson::new())
}
