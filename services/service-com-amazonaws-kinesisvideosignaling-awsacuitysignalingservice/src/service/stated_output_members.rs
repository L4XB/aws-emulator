// SPDX-License-Identifier: CC0-1.0

//! WHICH members a SUCCESS document of this signaling endpoint states, and what it states for
//! one the service has no value for.
//!
//! # The rule
//!
//! A success body of this endpoint carries the output shape's own body members — every one of
//! them — and a member the service has no value for is stated as JSON `null` rather than left
//! out. Recorded behaviour is what fixes it: `SendAlexaOfferToMaster` is answered 200 with
//! `{"Answer": null}` for an offer no connected master peer answered, not with an empty
//! object, and `GetIceServerConfig` is answered with its own member in the same document
//! shape. An SDK reading such a document reports "no answer" for a key whose value is `null`
//! and substitutes nothing at all for a key the document does not carry, so dropping the key
//! loses the one fact the response is about: the offer was accepted and no peer answered it.
//!
//! The rule keys on the SHAPE, not on a member name or an operation: whatever this endpoint's
//! models declare as a body member of an output is stated, so two operations cannot answer
//! one absent value two ways. Members bound to the REQUEST/RESPONSE envelope rather than to
//! the JSON object (a header, the query string, the status code, the raw payload) are not
//! part of the document and are left exactly as the renderer wrote them, and so is every
//! nested shape inside a member that does carry a value.
//!
//! That rule is not this endpoint's alone, so the codec implementing it is the shared
//! [`service_common::stated_output_members`]'s and this module only states which codec this
//! service takes. [`StatedOutputRestJson`] is the protocol `service.rs` hands the dispatch
//! sequence through [`smithy_server_runtime::Service::override_protocol`], the one seam a
//! service owns over the documents it writes — `vendor/` is read-only, and the generated
//! serializer writes an absent optional member by writing NOTHING.
//!
//! Nothing else about a response changes: the status, the headers, the content type, a
//! modelled failure's envelope (what this endpoint's error bodies carry is
//! [`crate::service::rest_json_error_body`]'s, applied over the rendered response) and the
//! value of every member the service DID supply stay as the framework's own codec wrote them.

pub use service_common::stated_output_members::StatedOutputRestJson;
