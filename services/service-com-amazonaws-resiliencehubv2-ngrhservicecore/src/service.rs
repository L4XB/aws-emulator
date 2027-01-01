// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-resiliencehubv2-ngrhservicecore` service: how it claims requests and how it words the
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
//!   correctly. EDITED HERE: every modelled operation is served behind this service's
//!   front door, which refuses a value the request BODY carried in the words of the
//!   layer that read it (`front_door`, `body_refusal`) and hands every other request
//!   to the very operation the generated routing table names.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. EDITED HERE: the half of a request the door does not read —
//!   a value bound to the request LINE — is worded by `request_line_refusal`.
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

use aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};
use service_common::no_content_responses::without_content;
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

mod body_refusal;
mod front_door;
mod request_line_refusal;
mod schema_findings;

/// The wire error code this service refuses an invalid request with — the client-input
/// error its model declares for every one of its operations (`ValidationException`,
/// `@error("client")`, `@httpError(400)`), which is also the code the framework's own
/// default names for such a refusal. Restated beside the message because both seams that
/// word a refusal ([`Service::override_refusal`] and the front door's own report) replace
/// code and message together.
pub(crate) const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// Whether the request these `parts` came from matches this service's SigV4 signing name
/// AND the URI path space its own model publishes (`crate::ROUTE_PATH_SEGMENTS`, derived
/// from the model's `smithy.api#http` URIs at build time — every operation here is bound
/// under the single literal first segment `v2`).
///
/// `emulator_server::can_handle_based_on_route_key_and_path` is the agent-immutable owner
/// of that rule, and it is CALLED here rather than re-implemented: the request's route key
/// must match this service's signing name AND its first URI path segment must be one of
/// the segments passed, by exact segment equality. The shim is the same one
/// `appconfig`, `appconfigdata`, `ivs` and `ivsrealtime` use, and it keeps this crate's
/// dependency set — and so the workspace lock file every concurrent change rewrites —
/// untouched.
///
/// The helper takes a whole `http::Request` while [`Service::can_handle`] is handed only
/// the request's parts, so the two things it reads — the URI and the headers — are
/// re-presented to it as a bodiless request. It reads neither the body nor the method, so
/// nothing it decides on is missing.
fn claims_route_key_and_own_path(parts: &http::request::Parts) -> bool {
    let Ok(mut request) = http::Request::builder()
        .uri(parts.uri.clone())
        .body(bytes::Bytes::new())
    else {
        return false;
    };
    *request.headers_mut() = parts.headers.clone();
    emulator_server::can_handle_based_on_route_key_and_path(
        &request,
        crate::ROUTE_KEY,
        crate::ROUTE_PATH_SEGMENTS,
    )
}

/// The `com-amazonaws-resiliencehubv2-ngrhservicecore` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each served behind this
    /// service's front door and built from the SAME shared engine, so a door and the operation
    /// behind it read and write the one store ([`front_door`]). Keyed by the routing key the
    /// protocol resolves, and held on the service because [`Service::override_operation`]
    /// hands back a borrow of `self`.
    front_door: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            front_door: front_door::operations(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// The protocol this service answers modelled requests in: the model's own `restJson1`,
/// with the one framing correction `service-common`'s no-content module states — an answer
/// at HTTP 204 carries no body, where the serializer renders the empty JSON object for an
/// output structure that declares no member. The tag writes `TagResource` and
/// `UntagResource` are such operations.
///
/// Implemented on the service itself because the model-derived protocol it delegates to is
/// owned by the generated entry and reached by reference (`self.entry.protocol()`), and
/// [`Service::override_protocol`] hands back a borrow of `&self` — so there is one protocol
/// instance, the generated one, and no second routing table to drift from the model.
impl<Eng: Send + Sync + 'static> ServerProtocol for EmulatedService<Eng> {
    type Request = WireRequest;
    type Response = WireResponse;

    fn protocol_id(&self) -> &aws_smithy_schema::ShapeId {
        self.entry.protocol().protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a WireRequest) -> Result<&'a str, ProtocolError> {
        self.entry.protocol().routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a WireRequest,
        input_schema: &Schema,
    ) -> Result<Box<dyn aws_smithy_schema::serde::ShapeDeserializer + 'a>, ProtocolError> {
        self.entry
            .protocol()
            .deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn aws_smithy_schema::serde::SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<WireResponse, ProtocolError> {
        let response = self.entry.protocol().serialize_output(
            output,
            output_schema,
            operation_name,
            success_status,
        )?;
        // The status and every other header are the protocol's: only an answer that carries
        // no content is emptied of the body rendered for it.
        Ok(without_content(response))
    }

    fn serialize_error(
        &self,
        error: &dyn aws_smithy_schema::serde::SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<WireResponse, ProtocolError> {
        let response = self
            .entry
            .protocol()
            .serialize_error(error, error_schema, error_code, http_status)?;
        // Every modelled failure of this service carries its error envelope at a 4xx or
        // 5xx, so nothing here is emptied; the same call is made on both paths rather than
        // leaving one of them to answer differently.
        Ok(without_content(response))
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn aws_smithy_schema::serde::SerializableStruct,
        event_schema: &Schema,
    ) -> Result<WireResponse, ProtocolError> {
        self.entry.protocol().serialize_event_stream_message(
            event_type,
            is_exception,
            event,
            event_schema,
        )
    }
}

/// `ServerProtocol` requires `Debug`; the generated entry is not `Debug`, so this names the
/// protocol being served rather than the service's internals.
impl<Eng: Send + Sync + 'static> std::fmt::Debug for EmulatedService<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmulatedService")
            .field("protocol", &self.entry.protocol().protocol_id())
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every response a modelled operation of this service produces is serialized by the
        // protocol returned here: the model's own, with the one framing correction above —
        // an answer at a no-content status carries no body, which `TagResource`'s
        // members-less output structure would otherwise be rendered as `{}` for.
        Some(self)
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `resiliencehub` — a signing name it SHARES with the V1
        // Resilience Hub endpoint (`services/service-com-amazonaws-resiliencehub-\
        // awsresiliencehub`, `aws.auth#sigv4` name `resiliencehub`, the same
        // `endpointPrefix`). The router resolves a request's routing key from the SigV4
        // credential scope first, so both services see the same key, and claiming on the
        // signing name ALONE makes BOTH claim every request — which the router refuses as
        // `500 AmbiguousService` (in an awsJson envelope, which no restJson1 client can
        // parse) instead of serving either.
        //
        // AWS separates the two by API version in the URI path, which is what this claim
        // uses: this model is `restJson1` with every one of its operations bound under
        // the single literal first segment `v2` (`smithy_query(query="digest")`; how many
        // operations that is, is stated once, by the surface test below), so the
        // generated `ROUTE_PATH_SEGMENTS` is `["v2"]` and the claim is the route key AND
        // one of this model's own first path segments, leaving the V1 path space
        // (`/list-apps`, `/create-resiliency-policy`, …) to V1 alone.
        claims_route_key_and_own_path(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every modelled operation is served behind this service's front door, which refuses
        // a value the request's BODY carried in the words of the layer that read it
        // ([`front_door`], [`body_refusal`]) and hands every other request to the very
        // operation the generated table names. A request whose routing key this table cannot
        // resolve is declined, so the generated table answers it exactly as before.
        let operation = self.definition().protocol().routing_key(req).ok()?;
        self.front_door.get(operation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) that reached the operation
        // behind the door — which is the half of a request the door does not read: a value
        // bound to the REQUEST LINE, and the body classes the door's own report declines.
        //
        // This service states those in the envelope AWS words a refusal of its own with,
        // naming the member and the requirement it broke, with the two renderings its
        // recordings show ([`request_line_refusal`]). A value the request carried in its BODY
        // is not worded here at all: the door in front of the operation answered it in the
        // words of the validator that read it ([`body_refusal`]), so it never reaches this
        // seam.
        request_line_refusal::stated(refusal)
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

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that no wire test can see: that the
    //! hand-maintained list in [`front_door`] is the WHOLE surface.

    use super::*;

    /// The model that generated this crate, as it ships beside it. Read at test time rather
    /// than embedded: it is megabytes of JSON no non-test build needs.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-resiliencehubv2-ngrhservicecore.json";

    /// How many operations this service's model declares
    /// (`smithy_query(query="list_operations")`).
    ///
    /// Stated so the test below is a statement of this service's surface: a model that grows
    /// or shrinks fails here rather than quietly leaving a new operation outside the door.
    const MODELLED_OPERATIONS: usize = 82;

    /// RULE over the whole surface: every operation the MODEL declares is served behind this
    /// service's front door, under the same key the generated routing table is keyed by.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation added to the model and not to `serve_behind_the_door!` fails here — instead
    /// of silently falling back to the generated table, where a refused body would be worded
    /// by the seam that cannot tell a body value from a request-line one — and a key spelled
    /// differently from the generated table's fails here rather than silently never being
    /// reached by `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_behind_the_door() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert_eq!(
            operations.len(),
            MODELLED_OPERATIONS,
            "case the model's surface: expected {MODELLED_OPERATIONS} operations, got {}",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the door's key spelling is wrong"
            );
            assert!(
                service.front_door.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind the front door; \
                 this one is missing from the list in `front_door`, so a refused body of it \
                 would be worded by the seam behind the door instead"
            );
        }
    }
}
