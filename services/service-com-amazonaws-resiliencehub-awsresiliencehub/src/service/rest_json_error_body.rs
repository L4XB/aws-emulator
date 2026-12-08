// SPDX-License-Identifier: CC0-1.0

//! What the BODY of a failure this service answers carries, and the two seams it is carried
//! at.
//!
//! RULE: this service speaks `restJson1`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json")`
//! reports protocols `[restJson1]`), and that protocol names a failure's error SHAPE in the
//! [`super::error_type_locator::ERROR_TYPE_HEADER`] response header, so the body of a failure
//! carries the error shape's own modelled members and NOTHING else — no shape discriminator
//! member beside them.
//!
//! The consequence for THIS model: a 404 carries `ResourceNotFoundException`'s `message` and,
//! where the refusal attributes one, its `resourceId` and `resourceType`
//! (`smithy_query(query="shape",shape="ResourceNotFoundException")` declares exactly those
//! three); a 409 carries `ConflictException`'s same three; a 400 carries
//! `ValidationException`'s `message` alone.
//!
//! WHY it matters: a client generated from this model resolves the shape from the header and
//! cannot read an unmodelled member out of the body at all, so a discriminator there is a
//! member the model declares nowhere — a strict decoder rejects it, and anything that compares
//! or round-trips the error document against the modelled exception behaves differently here
//! than against the service. It also teaches callers to read the error code out of a body this
//! protocol does not carry it in.
//!
//! WHERE IT IS APPLIED. The framework's shared `restJson1` renderer writes the AWS JSON
//! family's discriminator into every JSON error body it renders
//! (`vendor/smithy-schema-server/src/rest_json.rs`), and that renderer is not this crate's to
//! change, so the body is corrected at the two seams this service owns over the answers it
//! writes — both of them the shared rule's, so this crate holds no codec of its own:
//!
//! * [`smithy_server_runtime::Service::override_protocol`] hands the dispatch walk
//!   [`ServedErrorBodyRestJson`], which serializes every modelled failure a HANDLER answers —
//!   every 404, 409 and 400 any of this service's operations raises;
//! * the generated definition is held in a [`ServedErrorBodyDefinition`], so the responses its
//!   own renderers write — a request naming no modelled operation, a transport failure
//!   detected up front, an authentication denial — carry the same body.
//!
//! ONE class is left as the framework writes it and cannot be reached from any service seam: a
//! refusal the dispatch walk renders BEFORE a handler runs (an absent `@required` member, a
//! value outside a modelled bound). That walk renders it from the protocol's pre-dispatch
//! ENVELOPE — a framework description of which protocol family states the failure, not a
//! response this crate is handed — and `override_refusal` chooses only the code and the
//! message inside it.
//!
//! Nothing else about an answer changes: the status, every header including the error-type
//! header, request deserialization and the whole SUCCESS path stay with the framework renderer
//! that owns them.

/// This service's wire codec: the model's own `restJson1`, with the error body this protocol
/// carries (see the module docs). Re-exported under the SHARED name, because there is no
/// per-service codec here: the codec, and the rule it applies, are
/// `service_common::rest_json_error_body`'s — the one place in the tree that owns them.
pub use ::service_common::rest_json_error_body::ServedErrorBodyRestJson;

/// The generated definition wrapper that carries the same error body on every response the
/// definition's OWN renderers write.
pub type ServedErrorBodyDefinition<D> =
    ::service_common::error_type_locator::ServedErrorBodyDefinition<D>;
