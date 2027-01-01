// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-comprehendmedical-comprehendmedical-20181030` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Here it serves every modelled operation through the
//!   layer that reports an error's sentence in the member this model's error shapes
//!   declare (`error_message_member`), and answers the two questions that have to be
//!   asked of a request BEFORE the framework's walk begins — the encoding of the
//!   submitted text (`text_encoding`) and a body value nothing could be read from
//!   (`unreadable_values`) — without changing which operation is routed to.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;

/// How this service words a request the framework refused before any handler ran. The
/// wording lives there rather than in [`EmulatedService::override_refusal`] so every
/// constrained member of every operation is stated by ONE formatter.
pub(crate) mod validation;

/// The most clinical text each synchronous operation analyses, and the refusal of text
/// past it. One table, so the limit a handler enforces and the limit a boundary refusal
/// names cannot drift apart.
pub(crate) mod text_limit;

/// How this service refuses clinical text that is not valid UTF-8: the one question asked
/// of a request body before the framework's walk, and the modelled error it is answered
/// with.
mod text_encoding;

/// How this service refuses a request that names an asynchronous job it cannot find:
/// the modelled error shape, its one fixed sentence, and the status this service answers
/// that refusal with. One place, so no per-id job operation words it on its own.
pub(crate) mod job_refusal;

/// Which body member an error of this service reports its sentence in. The framework's own
/// pre-handler renderer writes a synthetic `message`, while this model's error shapes all
/// declare `Message`, so the one member every error body of this service carries is stated
/// there.
mod error_message_member;

/// How this service refuses a body value the modelled member it is bound to cannot be read
/// from: the other question that has to be asked before the framework's walk begins, because
/// the framework renders a codec failure and a constraint break in the same error class.
mod unreadable_values;

/// Every operation INPUT shape of this model, as the generated schema statics.
///
/// Read by [`unreadable_values`], which resolves the input shape of the operation a request
/// addressed out of this list BY NAME, so the members a body may carry, their wire names and
/// their modelled types are taken off the model rather than written down anywhere.
///
/// Regenerate with `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`, which names exactly these
/// statics. A shape missing from the list leaves every value bound to its members exactly as
/// the codec reads them.
const INPUT_SHAPES: &[&::aws_smithy_schema::Schema] = {
    use crate::ops::types as t;
    &[
        t::DESCRIBE_ENTITIES_DETECTION_V2_JOB_INPUT_SCHEMA,
        t::DESCRIBE_ICD10_CM_INFERENCE_JOB_INPUT_SCHEMA,
        t::DESCRIBE_PHI_DETECTION_JOB_INPUT_SCHEMA,
        t::DESCRIBE_RX_NORM_INFERENCE_JOB_INPUT_SCHEMA,
        t::DESCRIBE_SNOMEDCT_INFERENCE_JOB_INPUT_SCHEMA,
        t::DETECT_ENTITIES_INPUT_SCHEMA,
        t::DETECT_ENTITIES_V2_INPUT_SCHEMA,
        t::DETECT_PHI_INPUT_SCHEMA,
        t::INFER_ICD10_CM_INPUT_SCHEMA,
        t::INFER_RX_NORM_INPUT_SCHEMA,
        t::INFER_SNOMEDCT_INPUT_SCHEMA,
        t::LIST_ENTITIES_DETECTION_V2_JOBS_INPUT_SCHEMA,
        t::LIST_ICD10_CM_INFERENCE_JOBS_INPUT_SCHEMA,
        t::LIST_PHI_DETECTION_JOBS_INPUT_SCHEMA,
        t::LIST_RX_NORM_INFERENCE_JOBS_INPUT_SCHEMA,
        t::LIST_SNOMEDCT_INFERENCE_JOBS_INPUT_SCHEMA,
        t::START_ENTITIES_DETECTION_V2_JOB_INPUT_SCHEMA,
        t::START_ICD10_CM_INFERENCE_JOB_INPUT_SCHEMA,
        t::START_PHI_DETECTION_JOB_INPUT_SCHEMA,
        t::START_RX_NORM_INFERENCE_JOB_INPUT_SCHEMA,
        t::START_SNOMEDCT_INFERENCE_JOB_INPUT_SCHEMA,
        t::STOP_ENTITIES_DETECTION_V2_JOB_INPUT_SCHEMA,
        t::STOP_ICD10_CM_INFERENCE_JOB_INPUT_SCHEMA,
        t::STOP_PHI_DETECTION_JOB_INPUT_SCHEMA,
        t::STOP_RX_NORM_INFERENCE_JOB_INPUT_SCHEMA,
        t::STOP_SNOMEDCT_INFERENCE_JOB_INPUT_SCHEMA,
    ]
};

/// The `com-amazonaws-comprehendmedical-comprehendmedical-20181030` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Serve the operation the generated routing table names, through the layer that
        // reports an error's sentence in the `Message` member every error shape of this
        // model declares (see `error_message_member`, whose wrapper is
        // `service_common::restated_refusal`'s): the framework's own refusal renderer
        // writes that sentence under its synthetic `message` for every service, while this
        // service names one of its MODELLED error shapes as the code of every refusal.
        // The routing decision itself is NOT overridden — the key is resolved by the
        // model's own protocol — and a request the table cannot serve is declined here, so
        // the framework's routing-error path stays exactly as it was.
        //
        // The layer named here wraps that one with the ONE question that has to be asked
        // of the request BEFORE the walk: whether the body escapes an unpaired UTF-16
        // surrogate, which is text in no valid encoding and is the modelled
        // `InvalidEncodingException` of every synchronous text operation rather than a
        // codec failure (see `text_encoding`). Every other request it hands straight on.
        //
        // Asked ahead of both: whether the body carries a value whose JSON class the
        // modelled type of its member admits no reading of. Such a value was never
        // converted to anything, so the request never became an input and no constraint
        // was ever weighed — the protocol's own deserialization failure rather than the
        // constraint break the framework would render it as (see `unreadable_values`).
        if !::service_common::restated_refusal::routes(self.definition(), req) {
            return None;
        }
        if unreadable_values::refuses(self.definition(), req) {
            return Some(&unreadable_values::UNREADABLE_VALUES as &dyn ErasedOperation);
        }
        Some(&text_encoding::TEXT_ENCODING_CHECKED_OPERATION as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent required
        // member, or a value outside a declared bound) to let this service reword it. The
        // status is the 400 every such refusal of this service carries, so only the code
        // and the message change; both are chosen by `validation::refused`, the one
        // formatter this service states every refused request with, and which CODE it
        // names follows the layer that decided the refusal rather than the operation that
        // was called.
        validation::refused(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
