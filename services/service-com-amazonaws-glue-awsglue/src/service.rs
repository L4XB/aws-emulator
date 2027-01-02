// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-glue-awsglue` service: how it claims requests and how it words the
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
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. Glue states it in AWS's own constraint envelope at the
//!   member paths Glue's own API spells; see [`glue_constraint_refusal`].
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
//!
//! Below the seams, this file also holds the service-wide WORDING of the Data Catalog's
//! own refusal of a member value outside what the model admits ([`database_name_refusal`]
//! and the functions beside it): those members are judged by the operation that reads
//! them rather than by the framework boundary, and several operations declare the same
//! member, so the sentences live here once instead of once per operation. The OTHER
//! layer's refusal — the boundary's constraint envelope — is rendered here too
//! ([`glue_constraint_refusal`]), once for both paths that answer one.
//!
//! # The request a response names
//!
//! Every response AWS sends names the request it answered, and an SDK surfaces that name as
//! the call's response metadata — the value a caller correlates its own logs with the
//! service's by. This service's protocol (`awsJson1_1`) carries it in the `x-amzn-requestid`
//! response HEADER alone, wired at the two layers every response of this service passes
//! through:
//!
//! * the operation [`Service::override_operation`] hands the router — every one of them a
//!   wrapper from [`served_request_id`], which DECIDES the id before the request is served,
//!   because this service's refusals state it in their own words (see that module), and
//!   reports that same id on the answer — which covers a success, a modelled error, a
//!   refusal this file words itself and a constraint refusal raised while an operation was
//!   being served;
//! * [`RequestIdEnvelopeDefinition::header_only`], the definition wrapper
//!   [`Service::definition`] hands back, which covers a response NO operation produced: a
//!   routing failure, a transport failure detected up front, and a pre-dispatch
//!   authentication refusal — none of which carries a sentence of this service's own, so
//!   each is named by an id minted as it is rendered. That wrapper is itself wrapped in
//!   [`presigned_download_refusal::PresignedDownloadRefusalDefinition`], which answers a
//!   refused PRESIGNED LOG DOWNLOAD in the object store's own error document — the one class
//!   of request of this service that is no API call at all (see that module).
//!
//! Nothing else about a response changes: the status, the other headers and every byte of
//! the body stay as the renderer wrote them.

use presigned_download_refusal::PresignedDownloadRefusalDefinition;
use service_common::query_error_envelope::RequestIdEnvelopeDefinition;
use served_request_id::{ServedOperation, ServedTableOperation};
use service_common::validation::SubmittedEcho;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    Refusal, Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;

/// The PARTITION INDEX records of the Data Catalog's tables: state this service keeps beside
/// the catalog itself, whose source file lives with the rest of this service's state
/// (`src/state/partition_indexes.rs`, beside [`crate::state::catalog_encryption`]).
///
/// It is DECLARED from this file because this is the file the service owns and which is never
/// regenerated: `src/ops/` holds one file per operation, so a module declared by a file there
/// is read as an operation this service's model does not have, and `src/state.rs` — the state
/// module root — is already at the length this project keeps a source file to.
#[path = "state/partition_indexes.rs"]
pub mod partition_indexes;

/// The rules the zero-ETL integration PROPERTY operations share: how each of them reads its
/// `ResourceArn`, and the sentences they refuse one with. Six operations address a record by
/// that member, so the reading and the wording live in one file rather than in six.
///
/// Declared from here for the same reason [`partition_indexes`] is, and its source file sits
/// with the rest of this service's state.
#[path = "state/integration_properties.rs"]
pub mod integration_properties;

/// This service's statement of the modelled `@pattern` the framework's boundary DECLARES and
/// cannot APPLY: a value outside one is refused before any state is read, in the same wording
/// a clause about an expression that boundary DOES apply carries.
///
/// It sits in front of EVERY modelled operation (read in [`Service::override_operation`]),
/// because which members carry such an expression is a property of the MODEL rather than of
/// one operation.
pub mod declared_patterns;

/// The ONE request id each answer of this service names its request by: decided before the
/// request is served, so a refusal whose own sentence states that id and the response
/// reporting it cannot name two.
///
/// It sits in front of EVERY modelled operation (the wrappers [`Service::override_operation`]
/// hands back), because which answer carries such a sentence is the refusal's own fact rather
/// than any one operation's.
pub mod served_request_id;

/// The value half of a constraint refusal's clause: the bytes the caller submitted, however
/// long they were — restored for every operation this service does not word its own input
/// validation for, whose wrapper restores it itself.
///
/// It sits in front of EVERY modelled operation (read in [`Service::override_operation`]),
/// because a clause quoting the value the request carried is a property of the constraint
/// envelope rather than of any one operation.
pub mod quoted_values;

/// The DETAIL MEMBER the front end serving this service's business-metadata surface
/// carries beside the body it answered with: a refusal of an asset, an asset type, a business
/// glossary, a glossary term, a metadata form type or an attachment states its SENTENCE to a
/// client under the lowercase `message` that front end adds — the member an SDK reads an
/// error's text out of first — whichever form the catalog behind it wrote in the modelled one.
///
/// It sits in front of the operations of that surface it serves
/// ([`metadata_front_door::serves`], read in [`Service::override_operation`]
/// and again where a WRAPPED operation of it is served), because which front end answers for
/// an operation is a property of the operation rather than of the error set its model declares.
pub mod metadata_front_door;

/// This service's request-DESERIALIZATION layer: how a value whose JSON class the modelled
/// member it is bound to cannot be read from is refused — the protocol's own
/// `SerializationException` rather than the constraint validator's `ValidationException`,
/// which the framework would otherwise answer for both.
///
/// It sits in front of EVERY operation (read first in [`Service::override_operation`]), because
/// what it answers is a property of the protocol rather than of any one operation.
pub mod unreadable_values;

/// This service's AUTHORIZATION stage for a request that addresses a machine learning
/// TRANSFORM: whether IAM lets the caller perform the action it asks for on that transform,
/// decided before the request's own input is judged and before anything is looked up.
///
/// It WRAPS the layer [`Service::override_operation`] picked for the request, because the
/// decision belongs in front of every layer that answers a request's own input — which is what
/// orders it before the boundary walk.
pub mod ml_transform_authorization;

/// What every presigned DOWNLOAD this service hands an address out for has in common: how a
/// request is read as one of those addresses, and how the bytes at one are answered. Shared by
/// the routes below, which are claimed in [`Service::override_operation`].
pub mod presigned_downloads;

/// How a request on one of the presigned LOG DOWNLOAD addresses above is REFUSED: such an
/// address stands for an object of the object store, so a refusal of one is answered in that
/// store's own REST error document rather than in this service's API envelope.
pub mod presigned_download_refusal;

/// Serves the presigned address `GetSystemLogsForSession` hands out for a session's SYSTEM
/// LOG: the model binds no operation to that path, so the route is claimed in
/// [`Service::override_operation`] below rather than through the generated routing table.
pub mod session_system_logs;

/// Serves the presigned address `GetSystemLogsForJobRun` hands out for a job run's SYSTEM LOG,
/// claimed the same way and for the same reason as [`session_system_logs`].
pub mod job_run_system_logs;

/// Serves the presigned address `GetDashboardUrl` hands out for a session's Spark monitoring
/// DASHBOARD: the model binds no operation to that path either, so the route is claimed in
/// [`Service::override_operation`] below beside the system-log one.
pub mod session_dashboard;

/// The predefined worker types this service accepts, and the clause a value outside them is
/// refused with: the one statement of that value set, which several operations judge a
/// request against.
///
/// Declared from here for the same reason [`partition_indexes`] is, and its source file sits
/// with the rest of this service's state.
#[path = "state/worker_types.rs"]
pub mod worker_types;

/// The programming languages this service generates code in, and the clause a value outside
/// them is refused with: the one statement of that value set, which both code generators
/// judge a request against.
///
/// Declared from here for the same reason [`worker_types`] is, and its source file sits with
/// the rest of this service's state.
#[path = "state/script_languages.rs"]
pub mod script_languages;

/// The connection types a connection may be created with, and the clause a value outside them
/// is refused with: the one statement of that set, which every operation that reads a
/// connection's definition judges a request against — the model's own connectors plus the
/// CUSTOM ones this account registered, which no enumerated type can hold.
///
/// Declared from here for the same reason [`worker_types`] is, and its source file sits with
/// the rest of this service's state.
#[path = "state/connection_types.rs"]
pub mod connection_types;

/// The JSON path expressions this service admits where a request names one, and the clause a
/// value outside them is refused with: the one statement of that grammar, which is WIDER than
/// the expression the model declares for such a member.
///
/// Declared from here for the same reason [`worker_types`] is, and its source file sits with
/// the rest of this service's state.
#[path = "state/json_paths.rs"]
pub mod json_paths;

/// This service's HAND-AUTHORED type module: the shapes AWS answers with a member the model
/// snapshot does not declare, generated from the overlay model beside it.
///
/// Declared from here rather than from the `@generated` `types/mod.rs`, which a model update
/// rewrites with only the modules the generator rendered — see that module's own note.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

/// The `com-amazonaws-glue-awsglue` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with its three framework-level error renderers wrapped so a
    /// response no operation produced still names the request it answers. Identity, the
    /// protocol and the operations are the generated entry's untouched.
    entry: PresignedDownloadRefusalDefinition<
        RequestIdEnvelopeDefinition<crate::ServiceDefinition<Eng>>,
    >,
    /// One [`GlueInputValidation`] per operation whose own input validation this service
    /// words itself, keyed by the routing key the model names that operation by
    /// ([`Operation::NAME`], the key the generated routing table uses). Built once here,
    /// never per request; each entry is zero-sized, so this is a table of NAMES rather
    /// than a second set of operations — the operation that serves a request is still the
    /// one the generated table built from the shared engine.
    ///
    /// Each wrapper is composed inside [`ServedOperation::header`], so the refusal it words
    /// names the request it answered exactly as every other response of this service does,
    /// and names it with the id its own sentence may state.
    /// Each entry is additionally wrapped in [`ml_transform_authorization::Authorized`], the
    /// stage that decides whether IAM lets the caller act on the transform its request
    /// addresses: that decision belongs in FRONT of the input validation these wrappers word,
    /// so it wraps them rather than sitting beside them.
    input_refusals: HashMap<&'static str, Box<dyn ErasedOperation>>,
    /// Serves every OTHER modelled operation exactly as the generated routing table would,
    /// and names the request its response answers — to a caller IAM lets act on the transform
    /// its request addresses ([`ml_transform_authorization`]). Held, not built per request:
    /// `override_operation` hands back a borrow of it.
    request_id: ml_transform_authorization::Authorized<Eng>,
    /// Serves a download of the presigned address this service hands out for a session's
    /// system log. Claimed through [`Service::override_operation`], which hands it the
    /// requests it claims (see [`session_system_logs`]).
    session_system_logs: session_system_logs::SessionSystemLogsRoute<Eng>,
    /// Serves a download of the presigned address this service hands out for a job run's
    /// system log, claimed the same way (see [`job_run_system_logs`]).
    job_run_system_logs: job_run_system_logs::JobRunSystemLogsRoute<Eng>,
    /// Serves a fetch of the presigned address this service hands out for a session's Spark
    /// monitoring dashboard. Claimed the same way, and for the same reason, as
    /// [`Self::session_system_logs`] (see [`session_dashboard`]).
    session_dashboard: session_dashboard::SessionDashboardRoute<Eng>,
    /// Answers a request carrying a value outside an expression a member of it declares and
    /// the boundary validator cannot apply ([`declared_patterns`]). Held, not built per
    /// request, and composed inside the shared request-id report exactly as the wrappers
    /// above are; it is zero-sized, so this is a marker rather than a second set of
    /// operations.
    /// Wrapped in the authorization stage above it for the reason
    /// [`Self::input_refusals`]'s entries are.
    declared_patterns: ml_transform_authorization::Authorized<Eng>,
    /// Answers a request one of whose constraint clauses would otherwise carry the framework's
    /// own elision of the value it was sent ([`quoted_values`]). Held, not built per request, and
    /// composed inside the shared request-id report exactly as the wrappers above are; it is
    /// zero-sized, so this is a marker rather than a second set of operations.
    /// Wrapped in the authorization stage above it for the reason
    /// [`Self::input_refusals`]'s entries are.
    quoted_values: ml_transform_authorization::Authorized<Eng>,
    /// Serves the operations this service answers in the REST/JSON MEDIA TYPE
    /// ([`REST_JSON_MEDIA_TYPE_OPERATIONS`]) exactly as the generated routing table would,
    /// and reports the request id on the answer the same way [`Self::request_id`] does —
    /// with the response's media type additionally stated as that front end states it
    /// ([`with_stated_rest_json_media_type`]). Held for the same reason.
    rest_json_media_type: ServedTableOperation,
    /// Serves the operations of the BUSINESS-METADATA surface whose answers that front end
    /// carries out ([`metadata_front_door::serves`]) exactly as the generated routing table
    /// would, and reports the request id on the answer the same way [`Self::request_id`] does —
    /// with the stated sentence additionally carried in the member that surface's front end
    /// carries it in ([`with_stated_front_door_answer`]), which no handler can state because
    /// it is handed no response. Held for the same reason.
    metadata_front_door: ServedTableOperation,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: PresignedDownloadRefusalDefinition::wrapping(
                RequestIdEnvelopeDefinition::header_only(crate::ServiceDefinition::new(Arc::clone(
                    &engine,
                ))),
            ),
            input_refusals: authorized_input_refusals(
                &engine,
                glue_input_validation_table::<::engine::InMemoryEngine>(),
            ),
            declared_patterns: ml_transform_authorization::Authorized::new(
                Arc::clone(&engine),
                Box::new(ServedOperation::header(declared_patterns::DeclaredPatterns::<
                    ::engine::InMemoryEngine,
                >::new())),
            ),
            quoted_values: ml_transform_authorization::Authorized::new(
                Arc::clone(&engine),
                Box::new(ServedOperation::header(quoted_values::QuotedValues::<
                    ::engine::InMemoryEngine,
                >::new())),
            ),
            request_id: ml_transform_authorization::Authorized::new(
                Arc::clone(&engine),
                Box::new(ServedTableOperation::header()),
            ),
            rest_json_media_type: ServedTableOperation::new(with_stated_rest_json_media_type),
            metadata_front_door: ServedTableOperation::new(with_stated_front_door_answer),
            session_system_logs: session_system_logs::SessionSystemLogsRoute::new(Arc::clone(
                &engine,
            )),
            job_run_system_logs: job_run_system_logs::JobRunSystemLogsRoute::new(Arc::clone(
                &engine,
            )),
            session_dashboard: session_dashboard::SessionDashboardRoute::new(engine),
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
        // The router reads it through this one accessor. Do not edit the entry: what is
        // handed back is the shared `RequestIdEnvelopeDefinition`, which reads identity,
        // protocol and the routing table straight off that entry and adds the request-id
        // header to the three error renderers (see the module docs).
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
        // DESERIALIZATION precedes every later layer: a value whose JSON class the modelled
        // member it is bound to cannot be read from never becomes a value at all, so the
        // request is refused as the PROTOCOL's own marshalling failure before the boundary
        // walk reaches a constraint and before any handler reads or writes anything
        // ([`unreadable_values`]). Read for every operation, because the rule belongs to the
        // protocol and not to one operation; the cost is one read of the request's body,
        // which the layer pays only to decide this.
        if unreadable_values::refuses(self.definition(), req) {
            return Some(&unreadable_values::UNREADABLE_VALUES);
        }
        // The DOWNLOAD of a session's system log, which the generated table cannot serve: the
        // model binds no operation to that path, because the log is the artifact a
        // `GetSystemLogsForSessionResponse` member points at rather than an API call (see
        // [`session_system_logs`]).
        if self
            .session_system_logs
            .claims(req, self.entry.identity().signing_name())
            .is_some()
        {
            return Some(&self.session_system_logs as &dyn ErasedOperation);
        }
        // The DOWNLOAD of a job run's system log, which the generated table cannot serve for
        // the same reason (see [`job_run_system_logs`]).
        if self
            .job_run_system_logs
            .claims(req, self.entry.identity().signing_name())
            .is_some()
        {
            return Some(&self.job_run_system_logs as &dyn ErasedOperation);
        }
        // The FETCH of a session's Spark monitoring dashboard, which the generated table cannot
        // serve either: the dashboard is the artifact a `GetDashboardUrlResponse` member points
        // at rather than an API call (see [`session_dashboard`]).
        if self
            .session_dashboard
            .claims(req, self.entry.identity().signing_name())
            .is_some()
        {
            return Some(&self.session_dashboard as &dyn ErasedOperation);
        }
        // Serve the operations whose own input validation this service words itself
        // through their [`GlueInputValidation`] wrapper, so a request that leaves one of
        // those members ABSENT is refused in the operation's own modelled
        // `InvalidInputException` instead of the framework's refusal body — the same
        // answer an EMPTY name earns inside the handler, because the catalog's sentence
        // for the check covers both. The wrapper hands every request it does not refuse to
        // the generated operation in the routing table, which remains the only thing that
        // serves one.
        //
        // Keyed by the protocol's own routing key, so a request the model names no
        // operation for resolves to nothing here and keeps the framework's routing
        // failure.
        let key = self.entry.protocol().routing_key(req).ok()?;
        // A value outside an expression one of the operation's members declares and the
        // boundary validator CANNOT APPLY — the expressions this model spells a surrogate
        // range in, which the framework's engine does not compile and therefore treats as
        // satisfied ([`declared_patterns`]). Read for every modelled operation, because which
        // members carry one is the model's own fact; a request breaking none of them is
        // served exactly as it was before, by the layers below.
        if declared_patterns::refuses::<Eng>(key, self.entry.protocol(), req) {
            return Some(&self.declared_patterns as &dyn ErasedOperation);
        }
        if let Some(wrapper) = self.input_refusals.get(key) {
            return Some(&**wrapper);
        }
        // A clause whose value half the framework's own walk ELIDED — an AWS constraint clause
        // quotes the value the request carried, however long it was, and the wording seam is
        // handed the violations with that value already gone ([`quoted_values`]). Read for every
        // OTHER modelled operation: the operations above restore it inside their own wrapper, and
        // which members can carry such a value is the model's own fact rather than one
        // operation's. A request whose clauses already quote what was sent is not claimed, so it
        // is answered exactly as it was before.
        if quoted_values::refuses::<Eng>(key, self.entry.protocol(), req) {
            return Some(&self.quoted_values as &dyn ErasedOperation);
        }
        // The operations served by the front end that carries the catalog's stated SENTENCE
        // in its own member ([`metadata_front_door`]): the same service, through the same
        // generated routing table, with the one member of the body that front end adds stated
        // here rather than in the handler, which is handed no response to state it on. Read
        // AFTER the layers above, so a refusal one of THEM answers — the front end's own,
        // rendered before the request was passed on — keeps its own words.
        if metadata_front_door::serves(key) {
            return self
                .entry
                .inner()
                .routes(req)
                .then_some(&self.metadata_front_door as &dyn ErasedOperation);
        }
        // The operations served by the front end that answers in the REST/JSON media type
        // ([`REST_JSON_MEDIA_TYPE_OPERATIONS`]): the same service, through the same
        // generated routing table, with the one element of the envelope that front end
        // states differently stated here rather than in the handler, which is handed no
        // response to state it on.
        if REST_JSON_MEDIA_TYPE_OPERATIONS.contains(&key) {
            return self
                .entry
                .inner()
                .routes(req)
                .then_some(&self.rest_json_media_type as &dyn ErasedOperation);
        }
        // NOT a re-route: every other request is served by the operation this service's
        // own routing table names for it, through [`served_request_id::ServedTableOperation`]
        // — the one place every other operation's response passes, so no operation can
        // answer without naming the request it answered, and none can state in its words an
        // id its response does not report. A request the table does not
        // answer declines here exactly as it would there, leaving the router's
        // routing-error path (which names the request itself, through the definition
        // wrapper) unchanged.
        self.entry
            .inner()
            .routes(req)
            .then_some(&self.request_id as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. Glue states such a refusal in AWS's own constraint envelope, which
        // differs from the framework's default in two renderings this service does not
        // choose for itself ([`glue_constraint_refusal`]): the member path is the one
        // Glue's own API spells, and a `@pattern` is quoted without the anchoring pair
        // the model wraps it in. Both the code and the message come from there, so a
        // client never sees one layer's message under the other layer's code.
        glue_constraint_refusal(refusal)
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

// ---------------------------------------------------------------------------
// The media type the REST/JSON front end answers in
// ---------------------------------------------------------------------------

/// The media type the operations below carry their response in.
///
/// RECORDED: the rest of this service answers in its protocol's own media type
/// (`application/x-amz-json-1.1`, which the framework's awsJson renderer writes), and the
/// operations below answer in this one.
const REST_JSON_MEDIA_TYPE: &str = "application/json";

/// The operations this service answers in [`REST_JSON_MEDIA_TYPE`].
///
/// `SearchAssets` is bound to a REST ROUTE by the model (`@http POST /search-assets`, inert
/// under this service's awsJson1_1 protocol, which dispatches on `X-Amz-Target` instead), and
/// the recorded answer to it carries that route's media type rather than the protocol's —
/// the asset search is served by the front end that owns those routes. Stated per operation
/// and from the RECORDING, not derived from the route binding alone: the other operations
/// the model binds to a route are left answering the protocol's media type, which is what
/// their own recordings show.
///
/// The table is read AFTER [`EmulatedService::input_refusals`], so an operation this service
/// words its own pre-handler refusal for would keep the protocol's media type on that one
/// refusal; none of the operations below is in that table, so nothing of the kind arises
/// today.
const REST_JSON_MEDIA_TYPE_OPERATIONS: [&str; 1] = ["SearchAssets"];

/// A response of one of [`REST_JSON_MEDIA_TYPE_OPERATIONS`] as this service sends it: the
/// request id named exactly as on every other response of this service
/// (`service_common::query_error_envelope::with_request_id_header`, the one writer of that
/// report), and the media type the front end serving those operations states.
///
/// Nothing else about the response changes: the status, the other headers and every byte of
/// the body stay as the renderer wrote them.
fn with_rest_json_media_type(
    resp: aws_smithy_runtime_api::http::Response,
) -> aws_smithy_runtime_api::http::Response {
    in_rest_json_media_type(::service_common::query_error_envelope::with_request_id_header(
        resp,
    ))
}

/// The same response for an answer whose request id was DECIDED before it was served
/// ([`served_request_id`]): the decided id reported in the same header
/// (`service_common::query_error_envelope::with_stated_request_id_header`) rather than a second
/// one minted here, and the same media type stated.
fn with_stated_rest_json_media_type(
    resp: aws_smithy_runtime_api::http::Response,
    request_id: &str,
) -> aws_smithy_runtime_api::http::Response {
    in_rest_json_media_type(
        ::service_common::query_error_envelope::with_stated_request_id_header(resp, request_id),
    )
}

/// A response of an operation [`metadata_front_door::serves`] as this service sends
/// it: the request id reported exactly as on every other response of this service
/// (`service_common::query_error_envelope::with_stated_request_id_header`), and the document
/// the catalog answered carried in the member the front end serving that surface carries it in
/// ([`metadata_front_door::as_the_front_door_carries_it`]).
///
/// Nothing else about the response changes: the status, the headers and every other byte of
/// the body stay as the renderer wrote them, and a success is answered untouched.
fn with_stated_front_door_answer(
    resp: aws_smithy_runtime_api::http::Response,
    request_id: &str,
) -> aws_smithy_runtime_api::http::Response {
    metadata_front_door::as_the_front_door_carries_it(
        ::service_common::query_error_envelope::with_stated_request_id_header(resp, request_id),
    )
}

/// `resp` with the media type the REST/JSON front end states, and nothing else changed: the
/// one writer of that header, shared by the two reports above so they cannot state different
/// media types.
fn in_rest_json_media_type(
    mut resp: aws_smithy_runtime_api::http::Response,
) -> aws_smithy_runtime_api::http::Response {
    resp.headers_mut()
        .insert("content-type", REST_JSON_MEDIA_TYPE);
    resp
}

// ---------------------------------------------------------------------------
// How Glue states the boundary's constraint refusal
// ---------------------------------------------------------------------------

/// State `refusal` the way Glue states a constraint refusal, or `None` to keep the
/// framework's own wording.
///
/// The envelope is AWS's own and belongs to the shared renderer
/// (`service_common::validation_message::aws_validation_refusal_with`): HTTP 400
/// `ValidationException`, whose lowercase `message` carries
/// `N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
/// constraint: <requirement>`. Three things this service adds: the MEMBER PATH and the
/// ORDER an enumerated type's admissible value set is listed in, both in
/// [`as_glue_clauses_at`] — the path because Glue states the path of its own request model
/// ([`api_request_path`]), which spells the member carrying a resource definition for the
/// resource it carries, and the order because it is the one the layer in front of this
/// service enumerates its own table of those values in — and how a `@pattern` requirement
/// is QUOTED ([`glue_stated_pattern`]). Everything else — which refusals are restated, the
/// code, the envelope, the clause order and every other requirement — stays the shared
/// renderer's and the framework's, so two Glue refusal paths cannot drift apart.
///
/// Both paths that answer a boundary refusal in this service go through here: this
/// service's [`Service::override_refusal`], and the pre-handler wrapper at the end of this
/// file, which additionally restores each clause's echoed value to the bytes the caller
/// sent, groups a constraint broken by a list's elements at the list member and — for the
/// surfaces that answer one in Glue's own error class
/// ([`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`]) — carries the clause there. Only the wrapper
/// can do any of that: the refusal seam is handed the violations and neither the request nor
/// the operation, so a clause stated through `override_refusal` carries the shared renderer's
/// own code and whatever value half the violations reached it with. The VALUE a clause of this
/// path quotes is restored before the seam is asked, by the layer that holds the request
/// ([`quoted_values`]), so no refusal of this service quotes the framework's own elision of a
/// value past its echo ceiling.
fn glue_constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    ::service_common::validation_message::aws_validation_refusal_with(
        &as_glue_states_it(refusal),
        glue_stated_pattern,
    )
}

/// `GlueVersionString`'s own expression, as the model declares it
/// (`smithy_query(query="shape",shape="GlueVersionString")`): the shape
/// `CreateJob$GlueVersion` and `JobUpdate$GlueVersion` target. Named here because this
/// service PUBLISHES it exactly as declared ([`PUBLISHED_AS_DECLARED`]).
const GLUE_VERSION_PATTERN: &str = r"^((\w+\.)+\w+|auto)$";

/// The expression `AttachmentName` declares, as the model writes it
/// (`smithy_query(query="shape",shape="AttachmentName")`): the NAME a client gives one
/// attachment of an asset. Named here because the business-metadata catalog publishes its own
/// name expressions exactly as declared ([`PUBLISHED_AS_DECLARED`]).
const ATTACHMENT_NAME_PATTERN: &str = r"^[a-zA-Z][a-zA-Z0-9_]*$";

/// The expression `IterableFormName` declares, as the model writes it
/// (`smithy_query(query="shape",shape="IterableFormName")`): the NAME a client gives one
/// iterable form of an asset, optionally qualified by the namespace that defines it. See
/// [`ATTACHMENT_NAME_PATTERN`].
const ITERABLE_FORM_NAME_PATTERN: &str = r"^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$";

/// The expressions this service publishes as the model writes them, anchoring pair
/// included, keyed by the EXPRESSION — what is published belongs to the SHAPE, so it holds
/// for every member targeting it, in any operation.
///
/// Reference data about those shapes rather than something readable off the text: every form
/// is spelled `^…$` in the model, and this API's refusals are recorded quoting some of its
/// expressions as declared and the rest without that pair. The three below are the NAMES a
/// client chooses on the business-metadata catalog — a metadata form type, an attachment and
/// an iterable form of an asset — whose recorded clauses quote the expression whole, which is
/// also the rendering the surface's own check of a form type name states
/// (`crate::state::malformed_form_type_name_message`); the TEXT expressions that surface shares
/// with the rest of this service (`HashString` and its siblings, which every idempotency token
/// and description targets) are recorded without the pair, like the catalog's own.
const PUBLISHED_AS_DECLARED: [&str; 4] = [
    ATTACHMENT_NAME_PATTERN,
    crate::state::FORM_TYPE_NAME_PATTERN,
    GLUE_VERSION_PATTERN,
    ITERABLE_FORM_NAME_PATTERN,
];

/// One `@pattern` requirement as a clause of this service quotes the expression a value had
/// to satisfy: the expression this service publishes for the member's shape.
///
/// The rule and both renderings are the shared home's
/// (`service_common::validation::unanchored_unless_published_as_declared`), so nothing of
/// how an expression is requoted lives here: this file supplies only which of its own
/// expressions are published as the model declares them ([`PUBLISHED_AS_DECLARED`]). An
/// expression that is not one of those keeps the anchoring pair when what the pair encloses
/// carries an anchor of its OWN — an alternation of anchored branches is already a
/// whole-value expression, so dropping the pair would state a requirement of neither branch
/// — and loses it otherwise, which is what every other expression of this model does. The
/// CHECK always runs the model's pattern as written; only the quoting is decided here.
fn glue_stated_pattern(pattern: &str) -> String {
    ::service_common::validation::unanchored_unless_published_as_declared(
        pattern,
        &PUBLISHED_AS_DECLARED,
    )
}

/// [`glue_constraint_refusal`] for a caller holding the operation's INPUT SHAPE and the
/// REQUEST as well as the violations: the same refusal, with each clause's value half
/// additionally written the way the member's modelled TYPE is written
/// ([`in_floating_point_form`]), and with a constraint broken by a LIST's ELEMENTS stated at
/// the list member itself.
///
/// The element GROUPING is the shared one
/// (`service_common::validation_message::aws_validation_refusal_over_elements_quoting`): a
/// violation the framework's walk reports at `<list>.<position>.member` is stated at
/// `<list>`, with every requirement the element shape declares nested inside one
/// `Member must satisfy constraint: [ … ]` and the list the request carried quoted —
/// `quoted_collection` answers with that list, by the member path the clause is stated at.
/// Two offending elements, and two constraints of one element, are therefore ONE validation
/// error about one member. The set itself is read off the operation's own input shape, so a
/// requirement nested here reads exactly like one a reported member gets.
///
/// Both extra renderings need what the refusal seam is handed none of — the shape and the
/// request — so the pre-handler wrapper at the end of this file, which knows the operation it
/// serves and holds the bytes it was sent, is the path that states them. `stated_paths` is
/// the third thing only that wrapper can state: the member paths Glue's own request model
/// spells for the operation it serves ([`request_model_paths`]). Everything else is
/// [`glue_constraint_refusal`]'s.
fn glue_constraint_refusal_of(
    input_schema: &'static ::aws_smithy_schema::Schema,
    violations: &[Violation],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
    stated_paths: &dyn Fn(&str) -> Vec<String>,
) -> Option<Refused> {
    let stated: Vec<Violation> = in_floating_point_form(input_schema, violations);
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting(
        &as_glue_states_it_at(&Refusal::Invalid(stated), stated_paths),
        &[input_schema],
        glue_stated_pattern,
        quoted_collection,
    )
}

/// [`glue_constraint_refusal_of`] with the value half of every ungrouped clause DROPPED — the
/// rendering of a surface whose recorded clauses name the member and the requirement and quote
/// no value at all ([`CONSTRAINT_WITHHOLDING_THE_VALUE_OPERATIONS`]).
///
/// The drop is the shared renderer's own
/// (`service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding`),
/// so a clause that states no value reads exactly like one that does minus that half, and
/// everything else — the element grouping, the member paths, the requirement, the envelope and
/// the `@pattern` rendering — stays [`glue_constraint_refusal_of`]'s.
fn glue_constraint_refusal_of_withholding(
    input_schema: &'static ::aws_smithy_schema::Schema,
    violations: &[Violation],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
    stated_paths: &dyn Fn(&str) -> Vec<String>,
) -> Option<Refused> {
    let stated: Vec<Violation> = in_floating_point_form(input_schema, violations);
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding(
        &as_glue_states_it_at(&Refusal::Invalid(stated), stated_paths),
        &[input_schema],
        glue_stated_pattern,
        quoted_collection,
        |_| true,
    )
}

/// [`glue_constraint_refusal_of`], with the value half of every clause DROPPED — the
/// rendering of an operation whose recorded clauses name the member and the requirement and
/// quote no value ([`JSON_ENVELOPE_OPERATIONS`]).
///
/// The drop is the shared renderer's own
/// (`service_common::validation_message::aws_validation_refusal_withholding_with`), so a
/// clause that states no value reads exactly like one that does minus that half, and the
/// `@pattern` rendering is the same [`glue_stated_pattern`] every other path here states.
fn glue_constraint_refusal_withholding(
    input_schema: &'static ::aws_smithy_schema::Schema,
    violations: &[Violation],
    stated_paths: &dyn Fn(&str) -> Vec<String>,
) -> Option<Refused> {
    let stated = in_floating_point_form(input_schema, violations);
    ::service_common::validation_message::aws_validation_refusal_withholding_with(
        &as_glue_states_it_at(&Refusal::Invalid(stated), stated_paths),
        glue_stated_pattern,
        |_| true,
    )
}

/// `refusal` with every violation stated the way Glue states one ([`as_glue_clauses_at`]),
/// at the member paths the wire input shape spells ([`api_request_path`]).
fn as_glue_states_it(refusal: &Refusal) -> Refusal {
    as_glue_states_it_at(refusal, &|path| vec![api_request_path(path)])
}

/// [`as_glue_states_it`] at the member paths `stated_paths` spells, for the caller that knows
/// WHICH operation read the request ([`stated_refusal`]) and can therefore state the paths
/// Glue's own request model spells for it ([`request_model_paths`]).
///
/// One violation becomes one clause PER path that function answers, so a value the request
/// model carries in more than one place is stated — and counted by the envelope — once per
/// place. A function answering no path at all leaves the violation at the member the
/// framework's walk reported it at, which states the requirement rather than losing the
/// clause.
///
/// BOUNDED by the ceiling the shared renderer states a message's clauses under
/// (`service_common::validation::MAX_VIOLATIONS`), lazily, so a clause this restating adds
/// can never carry the violation list — nor the value each of its clauses holds a copy of —
/// past the number of clauses that renderer would state anyway. The ceiling is a constant of
/// that crate, so neither the work here nor the message is sized by the request.
fn as_glue_states_it_at(
    refusal: &Refusal,
    stated_paths: &dyn Fn(&str) -> Vec<String>,
) -> Refusal {
    match refusal {
        Refusal::Invalid(violations) => Refusal::Invalid(
            in_glue_clause_order(violations)
                .into_iter()
                .flat_map(|violation| as_glue_clauses_at(&violation, stated_paths))
                .take(::service_common::validation::MAX_VIOLATIONS)
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The members whose refusals state the `@length` FLOOR clause BEFORE the `@pattern` clause
/// the same value broke, by the member a clause names the value at.
///
/// WHICH order one member's clauses run in is not derivable from the constraint classes nor
/// from the shape the member targets: this front door states an upgrade analysis's identifier
/// floor ahead of its expression while every other member it refuses states the expression
/// first. So the member a clause names is the key, held here as data, with the
/// expression-first order as what every member not listed keeps; a member is listed only
/// where its OWN refusals are stated that way, and nothing is inferred from a neighbouring
/// member. Only the FLOOR moves: a value past the same member's ceiling is still stated as
/// outside the expression first, which is what the shared floor-first order means.
///
/// RECORDED: an upgrade analysis stopped by an identifier that is both shorter than the 39
/// characters its shape fixes and outside that shape's expression is refused with the length
/// clause first (`glue-job-upgrade-analysis-stop`).
const LENGTH_FLOOR_STATED_BEFORE_THE_EXPRESSION: &[&str] = &["analysisId"];

/// Whether the clauses about the value at `path` are stated with that member's `@length`
/// floor first.
///
/// The member is read as the validation path's LAST segment, so one member is stated the same
/// way wherever a request carries it — at the top level, inside a nested structure, or at a
/// list element's own index.
fn states_the_length_floor_first(path: &str) -> bool {
    let member = path.rsplit('.').next().unwrap_or(path);
    LENGTH_FLOOR_STATED_BEFORE_THE_EXPRESSION.contains(&member)
}

/// The violations of ONE refusal in the order this service states them: the members in the
/// order the walk that found them reported them, and within ONE member its `@pattern`
/// requirement before every bound on the value that expression describes — except at a member
/// of [`LENGTH_FLOOR_STATED_BEFORE_THE_EXPRESSION`], whose length floor is stated first.
///
/// Both orders are the shared ones
/// (`service_common::validation_message::in_pattern_first_order` and
/// `in_length_floor_first_order`), so nothing of either is spelled
/// here, and ONLY the order changes: each clause, its member path, the value it quotes and the
/// requirement it states stay whatever the caller handed over. It is applied to every report
/// this service renders — the ones the framework's boundary walk found
/// ([`as_glue_states_it_at`], which every refusal path here goes through) and the ones a
/// handler of the business-metadata surface builds for a member it judges itself
/// (`crate::state::stated_business_metadata_constraint`) — so a member that broke its
/// expression and a bound at once reads alike whichever layer answered it.
pub fn in_glue_clause_order(violations: &[Violation]) -> Vec<Violation> {
    let expression_first: Vec<Violation> =
        ::service_common::validation_message::in_pattern_first_order(violations)
            .into_iter()
            .cloned()
            .collect();
    if !violations
        .iter()
        .any(|violation| states_the_length_floor_first(&violation.path))
    {
        return expression_first;
    }
    // The listed members' clauses come from the OTHER order, computed once over the whole
    // refusal and then read for the member it is to state, so a listed member cannot be worded
    // differently from an unlisted one.
    let floor_first = ::service_common::validation_message::in_length_floor_first_order(violations);
    let mut stated: Vec<Violation> = Vec::with_capacity(violations.len());
    let mut grouped: Vec<String> = Vec::new();
    for violation in expression_first {
        if !states_the_length_floor_first(&violation.path) {
            stated.push(violation);
            continue;
        }
        // The whole member at its FIRST clause, in the order that member is stated in; its
        // later clauses were stated with it.
        if grouped.contains(&violation.path) {
            continue;
        }
        grouped.push(violation.path.clone());
        stated.extend(
            floor_first
                .iter()
                .filter(|clause| clause.path == violation.path)
                .map(|clause| (*clause).clone()),
        );
    }
    stated
}

/// The admissible values this service PUBLISHES for an enumerated type whose published set
/// is not the one the model declares: the model's own value set, and the set the service
/// states a refusal of that type with.
///
/// Reference data about the TYPE rather than something readable off the request: Glue's
/// front door holds its own table of a type's admissible values, and for `Language` that
/// table carries a value this model does not declare — the recorded refusal of a value
/// outside the type lists `SQL` beside the two the model declares
/// (`smithy_query(query="shape",shape="Language")` declares `PYTHON` and `SCALA`). Only the
/// SET a refusal states moves here; which values a member admits stays the model's, so a
/// request carrying a value the model does not declare is still refused.
const PUBLISHED_ENUM_VALUE_SETS: &::service_common::validation_message::StatedEnumValueSets<
    'static,
> = &[(&["PYTHON", "SCALA"], &["PYTHON", "SCALA", "SQL"])];

/// `violation` with the admissible value SET and its ORDER stated the way this service
/// publishes them, and nothing of its member path: the half of [`as_glue_clauses_at`] that
/// holds whichever path the clause is stated at, so one derivation serves both the path the
/// wire input shape spells ([`api_request_path`]) and the one Glue's own request model spells
/// ([`request_model_paths`]).
fn over_published_values(violation: &Violation) -> Violation {
    let published = ::service_common::validation_message::in_stated_enum_order(
        violation,
        PUBLISHED_ENUM_VALUE_SETS,
    );
    ::service_common::validation_message::in_hashed_enum_order(&published)
}

/// One violation as Glue's own clause states it, at every member path `stated_paths` spells
/// for the one the framework's walk reported, in the order it spells them: ONE clause per
/// path, each stating the same requirement about the same value, so a value Glue's own
/// request model carries in more than one place is stated once per place.
///
/// The value SET of an enumerated type is the one this service publishes
/// ([`PUBLISHED_ENUM_VALUE_SETS`]), listed in the order the layer in front of this service
/// enumerates its own table of those values
/// (`service_common::validation_message::in_hashed_enum_order` — the order of its own hash
/// table over the value texts, which is neither the model's declaration order nor
/// alphabetical). The published set is stated FIRST and the order taken over whatever set
/// came out of it, so one derivation orders every set this service lists: a type the model
/// declares whole is ordered exactly as before, and the one whose published set carries a
/// further value is ordered as the front door's table holds that same set.
///
/// The clause, the requirement and the envelope stay the shared renderer's and the
/// framework's: only the member path, the value SET and its ORDER move, so every Glue
/// refusal path words one constraint identically. A path function answering nothing leaves
/// the clause at the member the framework's walk reported, which is the fail-safe direction
/// — the requirement is still stated.
fn as_glue_clauses_at(
    violation: &Violation,
    stated_paths: &dyn Fn(&str) -> Vec<String>,
) -> Vec<Violation> {
    let stated = over_published_values(violation);
    let paths = stated_paths(&stated.path);
    if paths.is_empty() {
        return vec![stated];
    }
    paths
        .into_iter()
        .map(|path| Violation {
            path,
            ..stated.clone()
        })
        .collect()
}

/// `violations` with the value half of each clause about a FLOATING-POINT member of
/// `input_schema` written the way that type is written — a whole `150` as `150.0` — rather
/// than as the decimal expansion the framework's numeric rendering produces.
///
/// WHICH members are floating point is read off the MODEL
/// (`service_common::validation_message::floating_point_member_paths` over the operation's
/// own input shape), so a member added to the model reaches this with the model and nothing
/// is named by hand. The rendering itself is the shared one
/// (`service_common::validation_message::in_float_value_rendering`), so two services cannot
/// quote one double differently.
///
/// Read only when there is something to state, so a request that satisfies the model pays
/// nothing for it.
fn in_floating_point_form(
    input_schema: &'static ::aws_smithy_schema::Schema,
    violations: &[Violation],
) -> Vec<Violation> {
    let floating = ::service_common::validation_message::floating_point_member_paths(&[(
        "",
        input_schema,
    )]);
    violations
        .iter()
        .map(|violation| {
            ::service_common::validation_message::in_float_value_rendering(violation, |path| {
                floating.contains(path)
            })
        })
        .collect()
}

/// The suffix the WIRE spells a member carrying a resource definition with
/// (`CreateDatabaseRequest$DatabaseInput`, `CreateTableRequest$TableInput`), which Glue's
/// own request path does not carry.
const DEFINITION_MEMBER_SUFFIX: &str = "Input";

/// `path` as Glue's own API spells the member it names: a member that carries a RESOURCE
/// DEFINITION is named for the resource it carries, so `databaseInput.name` is stated as
/// `database.name` and the member a request addresses a resource by (`name`,
/// `databaseName`) is stated exactly as the framework's walk spells it.
///
/// A constraint message is the only place the server names the member a caller got wrong,
/// so the path is part of the rule rather than prose: a client that reads it to find its
/// own field has to be given a member its request model declares. Only the FIRST segment
/// is rewritten, because that is the one naming a member of the request itself; every
/// segment under it names a member of the definition, which both models spell the same
/// way.
fn api_request_path(path: &str) -> String {
    let mut segments = path.splitn(2, '.');
    let Some(member) = segments.next() else {
        return path.to_string();
    };
    let stated = member
        .strip_suffix(DEFINITION_MEMBER_SUFFIX)
        .filter(|resource| !resource.is_empty())
        .unwrap_or(member);
    match segments.next() {
        Some(under) => format!("{stated}.{under}"),
        None => stated.to_string(),
    }
}

/// What a spelling below stands one ELEMENT POSITION of a batch member in, counted from one
/// exactly as the framework's walk counts a list's positions.
const POSITION_PLACEHOLDER: &str = "{}";

/// One member of one operation as GLUE'S OWN REQUEST MODEL spells it, where that model
/// differs from the wire input shape this service is generated from.
struct RequestModelMember {
    /// The operation whose request model this is.
    operation: &'static str,
    /// The member as the framework's walk reports it, spelled the way that walk spells a
    /// violation path (lowerCamel, a nested member under its enclosing member).
    reported: &'static str,
    /// Every place that model carries the same value, in the order a report states them. A
    /// [`POSITION_PLACEHOLDER`] stands for one element position of [`Self::repeated_on`], so
    /// such a spelling states one clause per element the request carried there.
    stated: &'static [&'static str],
    /// The request's own LIST member whose elements a [`POSITION_PLACEHOLDER`] counts, and
    /// the empty name where no spelling carries one.
    repeated_on: &'static str,
    /// The most element positions a spelling is repeated over: the modelled `@length`
    /// MAXIMUM of [`Self::repeated_on`], which is the most elements that member admits, so a
    /// request carrying more than this broke that member's own bound and is refused about
    /// the member rather than about its elements. A MODEL constant, so how much work one
    /// restating does — and how many copies of the refused value the clauses hold — is never
    /// chosen by the request.
    at_most: usize,
}

/// The members Glue's own request model spells differently from the wire input shape, or
/// carries in more than one place.
///
/// RECORDED, per operation, for the reason [`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`] is:
/// what the layer in front of this service validates is its OWN request model and not the
/// wire shape, and how that model carries a value cannot be read off the wire shape — the
/// database a partition write addresses is carried on the partition definition the request
/// carries, and the batch forms carry it BOTH there and on the request itself, so a value
/// outside its bound is one clause per place. The spellings themselves follow this API's own
/// naming: a member carrying a resource DEFINITION is named for the resource it carries
/// (`partitionInput` as `partition`, the list of them as `partitions`, exactly as
/// [`api_request_path`] states the single ones), and the database a resource belongs to is
/// that resource's `namespaceName`.
const REQUEST_MODEL_MEMBERS: [RequestModelMember; 6] = [
    // The connection a call addresses is named by the connection's OWN name member, not by
    // the wire member the name travels in — the same member this service already states a
    // value-less one at (`crate::state::messages::entity_read_names_no_connection`).
    RequestModelMember {
        operation: "DescribeEntity",
        reported: "connectionName",
        stated: &["name"],
        repeated_on: "",
        at_most: 0,
    },
    RequestModelMember {
        operation: "ListEntities",
        reported: "connectionName",
        stated: &["name"],
        repeated_on: "",
        at_most: 0,
    },
    // The definition a connection test is handed inline is the CONNECTION's definition, so
    // the model names it for the resource it carries rather than for the operation.
    RequestModelMember {
        operation: "TestConnection",
        reported: "testConnectionInput",
        stated: &["connectionInput"],
        repeated_on: "",
        at_most: 0,
    },
    // The partition writes: the addressed database is carried on each partition the request
    // carries, and the batch forms carry it on the request as well. Each batch member admits
    // 100 elements — `PartitionInputList` and `BatchUpdatePartitionRequestEntryList`, both
    // `@length` max 100
    // (`smithy_query(query="shape",shape="PartitionInputList,BatchUpdatePartitionRequestEntryList")`).
    RequestModelMember {
        operation: "CreatePartition",
        reported: "databaseName",
        stated: &["partition.namespaceName"],
        repeated_on: "",
        at_most: 0,
    },
    RequestModelMember {
        operation: "BatchCreatePartition",
        reported: "databaseName",
        stated: &["partitions.{}.member.namespaceName", "databaseName"],
        repeated_on: "partitionInputList",
        at_most: 100,
    },
    RequestModelMember {
        operation: "BatchUpdatePartition",
        reported: "databaseName",
        stated: &["entries.{}.member.partition.namespaceName", "databaseName"],
        repeated_on: "entries",
        at_most: 100,
    },
];

/// Every member path `operation`'s own request model states the violation at `path` at, in
/// the order a report states them — and the wire shape's own path ([`api_request_path`])
/// for every member that model spells the same way, which is nearly all of them.
///
/// `positions` answers how many elements the request carried at a list member, so a spelling
/// repeated per element states one path per element the request really sent and none for a
/// batch that carried nothing. That count is CLAMPED to the element ceiling the member's own
/// model declares ([`RequestModelMember::at_most`]), so the paths one restating builds are
/// bounded by a model constant however many elements a request carries.
fn request_model_paths(
    operation: &str,
    path: &str,
    positions: &dyn Fn(&str) -> usize,
) -> Vec<String> {
    let (member, under) = match path.split_once('.') {
        Some((member, under)) => (member, Some(under)),
        None => (path, None),
    };
    let Some(spelled) = REQUEST_MODEL_MEMBERS
        .iter()
        .find(|spelled| spelled.operation == operation && spelled.reported == member)
    else {
        return vec![api_request_path(path)];
    };
    let mut stated: Vec<String> = Vec::new();
    for spelling in spelled.stated {
        match spelling.split_once(POSITION_PLACEHOLDER) {
            Some((ahead, behind)) => stated.extend(
                (1..=positions(spelled.repeated_on).min(spelled.at_most))
                    .map(|position| under_member(&format!("{ahead}{position}{behind}"), under)),
            ),
            None => stated.push(under_member(spelling, under)),
        }
    }
    stated
}

/// `stated` carrying the segments `under` the member it replaces, which name members of the
/// value that member holds and which both models spell the same way.
fn under_member(stated: &str, under: Option<&str>) -> String {
    match under {
        Some(under) => format!("{stated}.{under}"),
        None => stated.to_string(),
    }
}

/// The collections one request carried, keyed by the member path a clause quoting one is
/// STATED at rather than by the member the walk collected it under — so a clause Glue's own
/// request model names another member ([`request_model_paths`]) still quotes the collection
/// the request carried there.
///
/// EVERY path that function answers is keyed, so a collection stated at more than one place
/// is reachable from each of them rather than from the first alone.
///
/// Shared by the two layers that word a pre-handler refusal of this service, so neither can
/// key one request's collections differently from the other.
fn stated_collections(
    operation: &str,
    submitted_lists: &HashMap<String, String>,
    positions: &dyn Fn(&str) -> usize,
) -> HashMap<String, String> {
    let mut stated: HashMap<String, String> = HashMap::new();
    for (member, collection) in submitted_lists {
        let paths = request_model_paths(operation, member, positions);
        if paths.is_empty() {
            stated.insert(member.clone(), collection.clone());
            continue;
        }
        for path in paths {
            stated.insert(path, collection.clone());
        }
    }
    stated
}

/// How many elements ONE request carried at the list member `member`, read off the positions
/// that request's own walk reported: the highest position any collection it collected
/// (`lists`) or any violation it found sits under.
///
/// Read off the walk rather than from a second read of the request, so the count is the one
/// the violations were found against. A member nothing was reported under is `0`, which
/// states no clause at all rather than one about an element the request never sent. The
/// number is the REQUEST's, so a caller clamps it to a model constant before it sizes any
/// work ([`request_model_paths`]).
fn carried_positions(
    member: &str,
    lists: &HashMap<String, String>,
    echoed: &[(Violation, SubmittedEcho)],
) -> usize {
    if member.is_empty() {
        return 0;
    }
    let under = format!("{member}.");
    lists
        .keys()
        .map(String::as_str)
        .chain(echoed.iter().map(|(violation, _)| violation.path.as_str()))
        .filter_map(|path| {
            path.strip_prefix(&under)?
                .split('.')
                .next()?
                .parse::<usize>()
                .ok()
        })
        .max()
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// How the Data Catalog refuses an input value its own validation rejects
// ---------------------------------------------------------------------------
//
// Two layers refuse a Glue request, and the recordings say which one answers what. The
// cross-service constraint validator answers a value past a `@length` MAXIMUM or outside
// a `@range` — HTTP 400 `ValidationException`, whose lowercase `message` carries the
// "N validation error(s) detected: …" envelope — which this service states in AWS's own
// rendering of it ([`glue_constraint_refusal`]). On the few surfaces whose recordings show
// Glue's OWN class answering one, that very clause travels in the operation's modelled
// `InvalidInputException` instead ([`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`]) — the error
// changes, the sentence does not. Everything else below is GLUE's own input
// validation: a value outside an enum's value set, an ARN outside `GlueResourceArn`'s
// pattern, and a required name member supplied as null or empty. Each of those is the
// operation's own modelled `InvalidInputException` (HTTP 400, prose in the `Message`
// member the model declares), carrying the sentence this service words that check with.
//
// So the members Glue judges itself are taken off the centralized boundary walk
// (`skip_validation` on their input shapes in `src/ops/types/`) and judged by the
// operation that read them — except for the one refusal no handler can reach, which the
// wrapper at the end of this file answers.
//
// The SENTENCES live here, once, because several operations declare the same member: a
// refusal `GetTable` makes has to read exactly like the one `CreateTable` makes.

/// The sentence the catalog refuses a resource's OWN name member supplied as null or
/// empty with, for a database (`DatabaseInput$Name`, and the `Name` a database write
/// addresses).
///
/// RECORDED constant, and the whole message: it states both halves of the check at once
/// and names neither the operation nor a value — there is no value to name.
const DATABASE_NAME_NULL_OR_EMPTY: &str = "Database name cannot be equal to null or empty";

/// The same for a table's own name member (`TableInput$Name`, and the `Name` a table read
/// or write addresses). RECORDED constant, and the whole message.
///
/// `pub(crate)` because one path to this check is not the boundary's: a `CreateTable` that
/// describes its table through the open-table-format input alone is stored under the
/// request's own `Name`, and a create that describes one and names none is the same refusal,
/// stated by the handler that read it (`crate::ops::create_table`).
pub(crate) const TABLE_NAME_NULL_OR_EMPTY: &str = "Table name cannot be equal to null or empty";

/// The sentence the catalog refuses a `DatabaseName` — the member that addresses the
/// database a table operation works IN, rather than a database's own name — supplied as
/// null or empty with.
///
/// RECORDED constant, and a DIFFERENT sentence from [`DATABASE_NAME_NULL_OR_EMPTY`]: the
/// catalog states the parent reference as a requirement and a resource's own name as a
/// value it will not take, so the two are not one shared string.
const DATABASE_NAME_REQUIRED: &str = "Database name is required";

/// The sentence the catalog refuses a USER-DEFINED FUNCTION's own name member — the
/// `FunctionName` a function read, update or delete addresses one by — supplied as null or
/// empty with.
///
/// RECORDED constant, and the whole message: it states both halves of the check at once and
/// names neither the operation nor a value, exactly as the database's and the table's own
/// name members are refused ([`DATABASE_NAME_NULL_OR_EMPTY`], [`TABLE_NAME_NULL_OR_EMPTY`]).
const FUNCTION_NAME_NULL_OR_EMPTY: &str = "Function name cannot be equal to null or empty";

/// The sentence the catalog refuses a function DEFINITION whose `FunctionName` is the EMPTY
/// string with (`UserDefinedFunctionInput$FunctionName`).
///
/// RECORDED constant, and a DIFFERENT sentence from [`FUNCTION_NAME_NULL_OR_EMPTY`]: a
/// function is addressed by the PATH its catalog, its database and its own name spell, and an
/// empty component of that path is stated as the path's fault rather than as the member's — so
/// the sentence names no member at all. A definition carrying no name member whatsoever never
/// reaches it: the model requires none, so there is no violation to state and the create that
/// read the definition answers that one itself
/// (`crate::state::messages::FUNCTION_NAME_REQUIRED`).
const FUNCTION_PATH_NULL_OR_EMPTY: &str = "Some part of the path is null or an empty string.";

/// The sentence the catalog refuses a `ResourceShareType` outside the enum its member
/// targets with.
///
/// RECORDED template: fixed text plus ONE variable part, the value the request sent,
/// echoed exactly as sent — so a client reading the refusal sees which of its own values
/// the service would not take.
pub fn resource_share_type_not_valid(submitted: &str) -> String {
    format!("Resource share type {submitted} is not valid")
}

/// The sentence the catalog refuses an `AttributesToGet` entry that is no member of the
/// attribute enum its list targets with.
///
/// RECORDED constant, and the whole message: it names neither the entry the request sent
/// nor the set it had to come from, so one wording answers every such entry.
pub const ATTRIBUTE_NOT_VALID_TO_GET: &str = "Attribute name is not a valid attribute to get.";

/// The sentence the catalog refuses an `AttributesToGet` that does not name `NAME` with.
///
/// RECORDED constant, and the whole message: it names neither the attributes the request
/// sent nor the combinations the operation admits, so ONE wording answers every such list.
/// Every projected listing of a catalog resource shares it, because `NAME` is the
/// attribute each of them documents as required ("The request must include the `NAME`").
pub const ATTRIBUTES_TO_GET_MUST_CONTAIN_NAME: &str = "AttributesToGet must contain NAME.";

/// The sentence the catalog refuses an `AttributesToGet` supplied as the empty list with —
/// the list the member "doesn't accept".
///
/// RECORDED constant, and the whole message: it echoes nothing of the request, and names
/// the member the way the catalog's own validator spells it, so one wording answers the
/// empty list of every projected read.
pub const ATTRIBUTES_TO_GET_CANNOT_BE_EMPTY: &str = "If provided, attributesToGet cannot be empty.";

/// Whether `attributes` carries an entry that is no member of `admitted` — the
/// generated, model-derived value set of the enum the list's member targets
/// (`crate::ops::types::TABLE_ATTRIBUTES_VALUES` and its siblings), so a value added to
/// the model reaches this check with the model.
pub fn attribute_outside_set(attributes: &[String], admitted: &[&str]) -> bool {
    attributes
        .iter()
        .any(|attribute| !admitted.contains(&attribute.as_str()))
}

// ---------------------------------------------------------------------------
// The `@pattern` the framework boundary cannot apply
// ---------------------------------------------------------------------------

/// The expression `HashString` and `NameString` — the shapes nearly every Glue id and name
/// member targets — declare, as the model writes it
/// (`smithy_query(query="shape",shape="HashString")`).
pub const HASH_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$";

/// Whether `character` is one [`HASH_STRING_PATTERN`] admits.
///
/// The expression admits a tab and the three Unicode ranges it spells: U+0020..U+D7FF,
/// U+E000..U+FFFD, and the astral planes, which it writes as the UTF-16 surrogate pair
/// range `\uD800\uDC00-\uDBFF\uDFFF` and which a Rust `char` holds directly
/// (U+10000..U+10FFFF). So every other character is outside it: a control character below
/// U+0020 other than a tab — a newline, a carriage return — and the two non-characters
/// U+FFFE and U+FFFF.
fn is_modelled_text_character(character: char) -> bool {
    matches!(character,
        '\t' | '\u{0020}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// Whether `value` satisfies [`HASH_STRING_PATTERN`].
///
/// Which characters the expression admits is [`is_modelled_text_character`].
///
/// It is checked HERE, in the operation that reads the member, because the boundary
/// validator cannot: the framework's regex engine does not compile an expression spelling a
/// surrogate range, and a pattern it cannot compile admits every value
/// (`vendor/smithy-schema-server/src/constraints.rs`).
#[must_use]
pub fn is_modelled_hash_string(value: &str) -> bool {
    value.chars().all(is_modelled_text_character)
}

/// The expression `DescriptionString` — the shape every description member of this service
/// targets — declares, as the model writes it
/// (`smithy_query(query="shape",shape="DescriptionString")`): the ranges
/// [`HASH_STRING_PATTERN`] spells, plus the two line-break characters a description may
/// carry, which a name may not.
pub const DESCRIPTION_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// Whether `value` satisfies [`DESCRIPTION_STRING_PATTERN`].
///
/// Checked here for the reason [`is_modelled_hash_string`] states — the boundary validator
/// compiles neither expression — and the difference between the two is the line breaks: a
/// description may be written over several lines, and every other control character is
/// outside the expression just as it is outside a name's.
#[must_use]
pub fn is_modelled_description_string(value: &str) -> bool {
    value
        .chars()
        .all(|character| matches!(character, '\r' | '\n') || is_modelled_text_character(character))
}

/// The constraint refusal a value outside [`HASH_STRING_PATTERN`] earns at `member_path`,
/// or `None` for a value the expression admits.
///
/// AWS's own validation-error envelope over the one clause that fired, naming the value the
/// caller submitted, the member path it was sent at and the expression it had to satisfy —
/// built through [`glue_constraint_refusal`], so a clause this service states itself reads
/// exactly like one the boundary states for a pattern it CAN compile.
///
/// Which error a handler carries it in is the operation's own: the recordings show the
/// operations modelling `InvalidInputException` answering that, and the ones that do not
/// answering the framework's `ValidationException` channel.
#[must_use]
pub fn hash_string_pattern_refusal(member_path: &str, value: &str) -> Option<String> {
    if is_modelled_hash_string(value) {
        return None;
    }
    glue_constraint_refusal(&Refusal::Invalid(vec![Violation {
        path: member_path.to_string(),
        kind: ViolationKind::Pattern(HASH_STRING_PATTERN.to_string()),
        value: Some(value.to_string()),
        sensitive: false,
    }]))
    .map(|refused| refused.message)
}

// ---------------------------------------------------------------------------
// The members Glue states a requirement for in its own error
// ---------------------------------------------------------------------------
//
// The same layering as the catalog's name members above, over the OTHER members whose
// requirement Glue states itself: a request that carries no value at all for one of them —
// the member absent, or a collection member supplied EMPTY, which is the same "you gave me
// none" to the service — is the operation's own modelled `InvalidInputException` carrying
// Glue's sentence for that check, never the boundary's `ValidationException`.

/// The sentence `PutDataCatalogExportConfiguration` states its `ExportSetting` requirement
/// with.
///
/// RECORDED constant, and nothing in it comes from the request. The JSON envelope the
/// recording shows around it is not part of the sentence: that envelope is this operation's
/// own rendering of EVERY refusal of its input ([`JSON_ENVELOPE_OPERATIONS`]), so it is
/// applied in one place rather than baked into one message.
const EXPORT_SETTING_REQUIRED: &str = "ExportSetting is required.";

/// [`EXPORT_SETTING_REQUIRED`] as the `Message` of the write's refusal: the sentence inside
/// the JSON object this operation carries every refusal of its input in
/// ([`json_enveloped`]).
///
/// WHICH requests earn it is the write's own question rather than the boundary's: the setting
/// the sentence names is `ExportSetting`, the enumerated value each of the three export
/// members carries, and no member of the request shape is named for it — so whether the
/// request supplied one at all can only be answered where the three members are read
/// (`crate::ops::put_data_catalog_export_configuration`). The sentence and the envelope stay
/// here, with the rest of this service's refusal wording.
#[must_use]
pub fn export_setting_required_refusal() -> String {
    json_enveloped(EXPORT_SETTING_REQUIRED)
}

/// The sentence `StartDataQualityRulesetEvaluationRun` states its `RulesetNames`
/// requirement with.
///
/// RECORDED constant, and the whole message: it states the requirement as a count rather
/// than naming the member, so one wording answers both an absent list and an empty one —
/// which is exactly the pair of violations this check covers.
const AT_LEAST_ONE_RULESET_NAME: &str = "At least one ruleset name must be provided.";

/// The operations whose API states a missing required member as `<Member> is required for
/// <Operation>` ([`member_required_for`]): the TABLE OPTIMIZER family, every operation of
/// which addresses an optimizer by the same four `@required` members
/// (`CatalogId`, `DatabaseName`, `TableName`, `Type`).
///
/// The sentence names the member and the operation and nothing else, so it covers every
/// required member of every operation in the family rather than the one member a recording
/// happened to omit.
const MEMBER_REQUIRED_OPERATIONS: [&str; 5] = [
    "CreateTableOptimizer",
    "DeleteTableOptimizer",
    "GetTableOptimizer",
    "ListTableOptimizerRuns",
    "UpdateTableOptimizer",
];

/// The sentence [`MEMBER_REQUIRED_OPERATIONS`] state a requirement with: the member as the
/// MODEL spells it, then the operation that requires it.
///
/// RECORDED template: fixed text plus two variable parts, both read off the request's own
/// model — the member the request left out and the operation it called.
///
/// Reached from the family's BATCH read as well ([`crate::ops::batch_get_table_optimizer`]),
/// whose entries carry the same four members: the batch states a member one of its entries
/// gave it no value for in its own per-entry failure rather than at the request boundary — a
/// member of a list element is not a `@required` member of the request — so both state the one
/// requirement with the one sentence.
pub(crate) fn member_required_for(member: &str, operation: &str) -> String {
    format!("{member} is required for {operation}")
}

/// The sentence the WORKFLOW batch read states its `Names` requirement with.
///
/// RECORDED constant, and the whole message: it names the LIST SHAPE that member targets
/// (`WorkflowNames`, `smithy_query(query="operation",operation="BatchGetWorkflows")`) and the
/// operation as this API spells one in prose, and nothing of the request — there is no value to
/// name. It answers a request that named NO workflow either way the service reads one: the
/// member left out, and the member supplied as the empty list.
const WORKFLOW_NAMES_REQUIRED: &str = "WorkflowNames are required for batchGetWorkflows";

/// The operations whose API states a member they were given no value for as
/// `<parameter> is required` ([`parameter_required`]): the LINEAGE node read, whose
/// `Identifier` is the whole of its input.
///
/// RECORDED, per surface, for the reason [`MEMBER_REQUIRED_OPERATIONS`] is keyed by its own
/// family: which words a surface states a requirement in is that surface's, so it cannot be
/// read off the model. The lineage EVENT write is not among them — no recording words a
/// requirement of its own, so it keeps the boundary's constraint envelope.
const PARAMETER_REQUIRED_OPERATIONS: [&str; 1] = ["GetLineageNode"];

/// The MEMBERS whose requirement their own operation states that same way, where the rest of
/// that operation's members keep the boundary's constraint envelope: the `Identifier` the
/// business glossary's WRITE and DELETE address a glossary by.
///
/// Keyed by MEMBER, as [`UNWORDED_REQUIRED_MEMBERS`] is and for the same reason: a value-less
/// member NAMING THE RESOURCE the call addresses — which this service resolves before anything
/// else — is answered in that surface's own words, while another member of the same operation
/// (the glossary update's idempotency token among them) is recorded carrying the constraint
/// clause, so the layering cannot be read off the operation.
const PARAMETER_REQUIRED_MEMBERS: [(&str, &str); 2] =
    [("DeleteGlossary", "identifier"), ("UpdateGlossary", "identifier")];

/// Whether `operation` states the requirement of the member at `path` as
/// `<parameter> is required` — for every required member it has
/// ([`PARAMETER_REQUIRED_OPERATIONS`]), or for that one member alone
/// ([`PARAMETER_REQUIRED_MEMBERS`]).
fn states_the_parameter_requirement(operation: &str, path: &str) -> bool {
    PARAMETER_REQUIRED_OPERATIONS.contains(&operation)
        || PARAMETER_REQUIRED_MEMBERS
            .iter()
            .any(|(named, member)| *named == operation && *member == path)
}

/// The sentence [`PARAMETER_REQUIRED_OPERATIONS`] state a requirement with: the member the
/// request supplied no value for, then the requirement.
///
/// RECORDED template: fixed text after ONE variable part, the member, spelled as that surface's
/// API spells a PARAMETER (lowerCamel) — which is how the framework's walk spells a violation
/// path, so the member is read off the refusal rather than restated.
///
/// Reached from the business-metadata catalog's ASSET surface as well
/// ([`crate::state::asset_identifier_required_refusal`]), whose identifier members are resolved
/// rather than constraint-checked on the wire: a member of one of them carrying no value states
/// the same requirement, so both state it with this one sentence.
pub(crate) fn parameter_required(parameter: &str) -> String {
    format!("{parameter} is required")
}

/// A TOP-LEVEL violation path as the MODEL spells the member it names: the path's own
/// spelling with its first letter upper-cased, which is the inverse of the lowerCamel casing
/// the framework's walk applies to a member name
/// (`aws_smithy_schema_server::constraints::path::member`).
///
/// `None` for a path naming a member INSIDE another member: every segment under the first
/// is a member of a definition shape, and re-casing only the first letter of a dotted path
/// would spell half of it as the model does and half as the walk does. A nested omission is
/// therefore left to the boundary, which spells the whole path itself.
fn as_modelled_member(path: &str) -> Option<String> {
    if path.contains('.') {
        return None;
    }
    let mut characters = path.chars();
    let first = characters.next()?;
    Some(first.to_uppercase().chain(characters).collect())
}

// ---------------------------------------------------------------------------
// The members the SCHEMA REGISTRY holds to its own bounds, in its own error
// ---------------------------------------------------------------------------
//
// The same layering again, over the members the schema registry judges itself. The
// recordings show the registry answering a value outside one of these members' modelled
// bounds in the operation's own `InvalidInputException` — the error class its API models and
// a Glue client matches — and not in the cross-service `ValidationException`, which none of
// these operations declares. Each sentence is the registry's own
// (`crate::state::messages`), and every other violation of their inputs keeps the constraint
// envelope.

/// The schema-registry LISTINGS whose `MaxResults` the registry holds to its own range: the
/// three operations whose `MaxResults` targets `MaxResultsNumber`
/// (`smithy_query(query="operation",operation="ListRegistries,ListSchemas,ListSchemaVersions")`).
///
/// `QuerySchemaVersionMetadata` is NOT one of them: its `MaxResults` targets a different
/// shape with a different range (`QuerySchemaVersionMetadataMaxResults`, range 1..50), and no
/// recording words that member's refusal, so it keeps the boundary's envelope.
const SCHEMA_REGISTRY_LISTINGS: [&str; 3] = ["ListRegistries", "ListSchemas", "ListSchemaVersions"];

/// The member path a page size is refused at, as the framework's walk spells it.
///
/// `pub(crate)` because an operation that holds its own page size to a bound this service
/// publishes states the clause at the SAME member path the boundary's walk would have
/// (`crate::ops::get_security_configurations`): the path is the member as a parameter, and a
/// client reading it to find its own field has to be given one spelling.
pub(crate) const MAX_RESULTS_PATH: &str = "maxResults";

/// The bounds `MaxResultsNumber` declares (`@range(min: 1, max: 100)`), which the sentence
/// [`SCHEMA_REGISTRY_LISTINGS`] refuse a page size with states.
const MAX_RESULTS_MINIMUM: i64 = 1;
const MAX_RESULTS_MAXIMUM: i64 = 100;

/// The operations whose `SchemaDefinition` the registry holds to the `@length` its modelled
/// type declares: the three whose member targets `SchemaDefinitionString` (length 1..170000)
/// — `smithy_query(query="operation",operation="CreateSchema,RegisterSchemaVersion,CheckSchemaVersionValidity")`.
const SCHEMA_DEFINITION_OPERATIONS: [&str; 3] = [
    "CheckSchemaVersionValidity",
    "CreateSchema",
    "RegisterSchemaVersion",
];

/// The member path a `SchemaDefinition` is refused at, as the framework's walk spells it —
/// which is also the PARAMETER the registry's sentence names it by.
const SCHEMA_DEFINITION_PATH: &str = "schemaDefinition";

/// The members the registry holds to the `@length` of the type a registry and a schema set
/// are NAMED by (`SchemaRegistryNameString`, length 1..255), as the framework's walk spells
/// each — which is also the PARAMETER the registry's sentence names it by.
///
/// They are matched as the LAST segment of a violation path, because the same member is
/// carried both at the top of a request (`CreateRegistry$RegistryName`,
/// `CreateSchema$SchemaName`) and inside the wrapper a resource is addressed by
/// (`RegistryId$RegistryName`, `SchemaId$SchemaName`, `SchemaId$RegistryName`), and the
/// registry names the MEMBER either way.
const SCHEMA_REGISTRY_NAME_PATHS: [&str; 2] = ["registryName", "schemaName"];

/// Whether the registry holds the member `path` names to the `@length` the type it targets
/// declares, and therefore words a value outside it itself
/// ([`crate::state::messages::parameter_length_outside_range`]).
///
/// The set is the registry's own addressing and describing members: the names a registry and a
/// schema set are NAMED by ([`SCHEMA_REGISTRY_NAME_PATHS`]) and the DESCRIPTION either of them
/// carries, which targets `DescriptionString`
/// (`smithy_query(query="shape",shape="DescriptionString")`, length 0..2048) wherever this
/// surface declares one. What the sentence states is that the value was outside the length its
/// member admits, so it reads alike for every member of the set, and the member it names is
/// read off the refusal ([`named_member`]) rather than restated per operation.
fn is_registry_length_member(path: &str) -> bool {
    let member = named_member(path);
    SCHEMA_REGISTRY_NAME_PATHS.contains(&member) || member == DESCRIPTION_PARAMETER
}

/// The operations whose registry and schema NAMES the registry holds to that length itself:
/// the schema-registry operations that address a REGISTRY or a SCHEMA SET by one of
/// [`SCHEMA_REGISTRY_NAME_PATHS`], at the top of the request or inside the `RegistryId` or
/// `SchemaId` it addresses its resource by
/// (`smithy_query(query="operation",operation="GetRegistry,CreateSchema,…")`). The bound is
/// the shape's, so it holds for every member targeting it, and all of these operations model
/// the `InvalidInputException` the sentence is carried in.
///
/// The operations that address a schema VERSION's metadata (`PutSchemaVersionMetadata` and
/// its two siblings) are NOT among them, for the reason [`SCHEMA_REGISTRY_LISTINGS`] leaves
/// `QuerySchemaVersionMetadata` out of its own row: no recording words a bound of theirs, so
/// they keep the boundary's constraint envelope.
const SCHEMA_REGISTRY_NAME_OPERATIONS: [&str; 13] = [
    "CreateRegistry",
    "CreateSchema",
    "DeleteRegistry",
    "DeleteSchemaVersions",
    "GetRegistry",
    "GetSchema",
    "GetSchemaByDefinition",
    "GetSchemaVersion",
    "ListSchemas",
    "ListSchemaVersions",
    "RegisterSchemaVersion",
    "UpdateRegistry",
    "UpdateSchema",
];

/// The member a violation path names, which is its LAST segment: the path of a member
/// carried inside a wrapper is the wrapper's member and then its own
/// (`registryId.registryName`), and a refusal names the member rather than the path to it.
fn named_member(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The registry's own sentence for `violations`, or `None` when it words none of them — which
/// keeps the constraint validator's envelope.
///
/// Every violation of the set has to be one this function words, so a request that ALSO broke
/// a constraint the validator answers keeps that envelope rather than losing the clause to
/// this sentence; the first one states the refusal, as a service that checks its members one
/// at a time states it. What the registry words here is the REQUIREMENT a member's value was
/// outside of, whichever class states it — the bound of a page size, a definition or a name,
/// and the character set every member it reads is spelled from.
fn schema_registry_bound_message(operation: &str, violations: &[Violation]) -> Option<String> {
    if violations.is_empty()
        || !violations
            .iter()
            .all(|violation| outside_a_registry_bound(operation, violation))
    {
        return None;
    }
    violations
        .iter()
        .find_map(|violation| registry_bound_message(operation, violation))
}

/// Whether the registry words this violation itself ([`registry_bound_message`]).
fn outside_a_registry_bound(operation: &str, violation: &Violation) -> bool {
    registry_bound_message(operation, violation).is_some()
}

/// The registry's sentence for the ONE violation `violation` of `operation`, or `None` when
/// the registry states no bound of its own for that member and class.
fn registry_bound_message(operation: &str, violation: &Violation) -> Option<String> {
    match (violation.path.as_str(), &violation.kind) {
        // A page size outside the range the member's modelled type declares, stated with the
        // bounds and the value the request sent.
        (
            MAX_RESULTS_PATH,
            ViolationKind::MinValue(_) | ViolationKind::MaxValue(_),
        ) if SCHEMA_REGISTRY_LISTINGS.contains(&operation) => {
            Some(crate::state::messages::max_results_outside_range(
                MAX_RESULTS_MAXIMUM,
                MAX_RESULTS_MINIMUM,
                violation.value.as_deref().unwrap_or_default(),
            ))
        }
        // A schema definition outside the length the member's modelled type declares. The
        // sentence names the parameter and withholds the value, which for this member is a
        // document of up to the modelled maximum.
        (
            SCHEMA_DEFINITION_PATH,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_),
        ) if SCHEMA_DEFINITION_OPERATIONS.contains(&operation) => Some(
            crate::state::messages::parameter_length_outside_range(SCHEMA_DEFINITION_PATH),
        ),
        // A member the registry holds to the length the type it targets declares — a registry's
        // or a schema set's NAME, or the DESCRIPTION either of them carries
        // ([`is_registry_length_member`]) — past that length, stated with the member the
        // request carried it at. A member carrying NO value is the other layer's refusal (see
        // the block below), so only the maximum is worded here.
        (path, ViolationKind::MaxLength(_))
            if is_registry_length_member(path)
                && SCHEMA_REGISTRY_NAME_OPERATIONS.contains(&operation) =>
        {
            Some(crate::state::messages::parameter_length_outside_range(
                named_member(path),
            ))
        }
        // A member whose value is outside the EXPRESSION its modelled type declares — a name
        // carrying a character the type it is named by does not admit, a description carrying
        // one its own type does not. RECORDED: the registry answers this in the operation's
        // own class, exactly as it answers the bound above, so the two checks of one member
        // read as one API's — and it answers it for EVERY member it reads, which is why the
        // sentence is keyed by the registry's own operations and not by the member, where the
        // catalog surfaces keep the constraint validator's envelope for the same class.
        (path, ViolationKind::Pattern(_)) if is_schema_registry_operation(operation) => Some(
            crate::state::messages::parameter_value_not_valid(named_member(path)),
        ),
        _ => None,
    }
}

/// The operations that address a catalog RESOURCE by the path of catalog names leading to it,
/// rather than naming the Data Catalog an entity lives in: the read, the delete and the update
/// of one catalog, and the listing of a parent catalog's children.
///
/// What they share is that the id they take is a catalog NAME, so it is the catalog surface's
/// own ceiling for a name that such an id is held to ([`catalog_name_bound_message`]), not the
/// member's own modelled length.
const CATALOG_RESOURCE_OPERATIONS: [&str; 4] =
    ["DeleteCatalog", "GetCatalog", "GetCatalogs", "UpdateCatalog"];

/// The member paths those operations carry that catalog name at, as the framework's walk
/// spells each.
const CATALOG_RESOURCE_ID_PATHS: [&str; 2] = ["catalogId", "parentCatalogId"];

/// The catalog surface's own sentence for an id past the length it publishes for a name, or
/// `None` when the refusal is none of that — which keeps the constraint validator's envelope.
///
/// The id those operations take is a catalog NAME, and the surface holds a name to a ceiling
/// of its own ([`crate::state::CATALOG_NAME_PUBLISHED_MAX_CHARS`]) BEFORE the member's own
/// modelled length is reached: a NAME the boundary refuses for that length is past the
/// published ceiling as well, so the sentence that answers it is the surface's. A name between
/// the two bounds never reaches the boundary at all and is answered by the operation itself,
/// in the constraint report naming the catalog's own `name`
/// (`crate::state::messages::catalog_name_past_its_length`).
///
/// Every violation of the set has to be one this function words, exactly as
/// [`schema_registry_bound_message`] requires of its own, so a request that ALSO broke a
/// constraint the validator answers keeps that envelope.
///
/// A NAME of the path has to be the thing that is too long: the boundary's own maximum is over
/// the whole id (`CatalogIdString`, up to 255), so an id built from several short segments can
/// break it with every segment well inside the published ceiling. Such a request is no
/// statement about a catalog name at all and keeps the constraint envelope — the ceiling a
/// refusal names is one the request really crossed.
fn catalog_name_bound_message(operation: &str, violations: &[Violation]) -> Option<String> {
    if !CATALOG_RESOURCE_OPERATIONS.contains(&operation) || violations.is_empty() {
        return None;
    }
    violations
        .iter()
        .all(|violation| {
            matches!(violation.kind, ViolationKind::MaxLength(_))
                && CATALOG_RESOURCE_ID_PATHS.contains(&violation.path.as_str())
                && violation.value.as_deref().is_some_and(|submitted| {
                    crate::state::catalog_path_segment_past_the_published_length(submitted)
                        .is_some()
                })
        })
        .then(|| {
            crate::state::messages::catalog_name_past_published_maximum(
                crate::state::CATALOG_NAME_PUBLISHED_MAX_CHARS,
            )
        })
}

// ---------------------------------------------------------------------------
// The surfaces that judge the ADDRESS and the PAIR they were sent, in their own error
// ---------------------------------------------------------------------------
//
// The same layering twice more, over two surfaces that word a refusal of their own input: the
// statistics of ONE PARTITION, whose value list is an ADDRESS and is refused as one, and the
// metadata pairs of a schema VERSION, whose key and value that surface names as parameters of
// its own.

/// The operations that address the statistics of ONE PARTITION by the values naming it: the
/// read, the write and the delete of those statistics
/// (`smithy_query(query="operation",operation="GetColumnStatisticsForPartition,UpdateColumnStatisticsForPartition,DeleteColumnStatisticsForPartition")`).
///
/// What they share is the ADDRESS: the value list names the partition whose statistics the call
/// acts on, and the surface refuses a list that names no partition in the operation's own
/// `InvalidInputException` rather than in the constraint validator's envelope. The partition
/// READ and DELETE are NOT among them, for the reason [`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`]
/// is stated per operation: their recorded clauses state the element shape's whole requirement
/// set at the list member inside that envelope, so which of the two layers answers a value list
/// belongs to the surface reading it.
const PARTITION_STATISTICS_OPERATIONS: [&str; 3] = [
    "DeleteColumnStatisticsForPartition",
    "GetColumnStatisticsForPartition",
    "UpdateColumnStatisticsForPartition",
];

/// The member path those operations carry the partition's values at, as the framework's walk
/// spells it.
const PARTITION_VALUES_PATH: &str = "partitionValues";

/// The statistics surface's own sentence for a partition ADDRESS that names no partition at
/// all, or `None` when the refusal is none of that — which keeps the constraint validator's
/// envelope.
///
/// Two halves of one rule, told apart by WHAT the request left out: a missing member carries no
/// list at all ([`crate::state::PARTITION_VALUES_NULL_OR_EMPTY`]), and a list one of whose
/// values carries no characters is a list of values one of which is no value
/// ([`crate::state::PARTITION_VALUE_NULL_OR_EMPTY`]). The third half — a list supplied EMPTY —
/// breaks nothing the model declares, so it reaches the handler and is judged there
/// (`crate::state::partition_statistics_address_refusal`) from the same pair of sentences.
///
/// Every violation of the set has to be one this function words, exactly as
/// [`schema_registry_bound_message`] requires of its own, so a request that ALSO broke a
/// constraint the validator answers keeps that envelope rather than losing the clause.
fn partition_statistics_address_message(
    operation: &str,
    violations: &[Violation],
) -> Option<String> {
    if !PARTITION_STATISTICS_OPERATIONS.contains(&operation) || violations.is_empty() {
        return None;
    }
    if !violations
        .iter()
        .all(partition_address_supplies_no_value)
    {
        return None;
    }
    // The first violation states the refusal, as a service that checks its members one at a
    // time states it.
    violations
        .iter()
        .find_map(partition_address_sentence)
        .map(str::to_string)
}

/// Whether `violation` says the request supplied no partition ADDRESS at the member it names
/// ([`partition_address_sentence`]).
fn partition_address_supplies_no_value(violation: &Violation) -> bool {
    partition_address_sentence(violation).is_some()
}

/// The sentence for the ONE violation `violation`, or `None` when it is no statement about a
/// value-less partition address.
fn partition_address_sentence(violation: &Violation) -> Option<&'static str> {
    if !supplies_no_value(violation) {
        return None;
    }
    if ::service_common::validation::list_of_element(&violation.path) == Some(PARTITION_VALUES_PATH)
    {
        return Some(crate::state::PARTITION_VALUE_NULL_OR_EMPTY);
    }
    (violation.path == PARTITION_VALUES_PATH).then_some(crate::state::PARTITION_VALUES_NULL_OR_EMPTY)
}

/// The operations that address ONE metadata pair of a schema version by the wrapper carrying
/// it: the put and the remove
/// (`smithy_query(query="operation",operation="PutSchemaVersionMetadata,RemoveSchemaVersionMetadata")`).
///
/// `QuerySchemaVersionMetadata` is NOT among them: its `MetadataList` carries SEARCH pairs,
/// whose two members are each optional and name what to match rather than a pair to record, so
/// a value outside one of their expressions keeps the boundary's constraint envelope.
const SCHEMA_VERSION_METADATA_PAIR_OPERATIONS: [&str; 2] =
    ["PutSchemaVersionMetadata", "RemoveSchemaVersionMetadata"];

/// The member paths those operations carry the pair's two members at, as the framework's walk
/// spells each, beside the PARAMETER that surface names each by
/// ([`crate::state::METADATA_KEY_PARAMETER`] and its sibling).
const SCHEMA_VERSION_METADATA_PAIR_MEMBERS: [(&str, &str); 2] = [
    (
        "metadataKeyValue.metadataKey",
        crate::state::METADATA_KEY_PARAMETER,
    ),
    (
        "metadataKeyValue.metadataValue",
        crate::state::METADATA_VALUE_PARAMETER,
    ),
];

/// The metadata surface's own sentence for a pair member outside what the type it targets
/// admits, or `None` when the refusal is none of that — which keeps the constraint validator's
/// envelope.
///
/// Every violation of the set has to be one this function words, exactly as
/// [`schema_registry_bound_message`] requires of its own. Both checks the surface makes of a
/// pair member are worded here and named by the same parameter: the CHARACTER SET its value was
/// outside of, and the `@length` it was outside of — so one member's two refusals read as one
/// surface's.
fn metadata_pair_member_message(operation: &str, violations: &[Violation]) -> Option<String> {
    if !SCHEMA_VERSION_METADATA_PAIR_OPERATIONS.contains(&operation) || violations.is_empty() {
        return None;
    }
    if !violations
        .iter()
        .all(|violation| metadata_pair_sentence(violation).is_some())
    {
        return None;
    }
    // The first violation states the refusal, as a service that checks its members one at a
    // time states it.
    violations.iter().find_map(metadata_pair_sentence)
}

/// The sentence for the ONE violation `violation`, or `None` when it is about no member of a
/// metadata pair or no check that surface words.
fn metadata_pair_sentence(violation: &Violation) -> Option<String> {
    let parameter = metadata_pair_parameter(&violation.path)?;
    match violation.kind {
        ViolationKind::Pattern(_) => {
            Some(crate::state::metadata_parameter_not_valid(parameter))
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => Some(
            crate::state::metadata_parameter_length_outside_range(parameter),
        ),
        _ => None,
    }
}

/// The parameter the surface names the member at `path` by, or `None` for every other member.
fn metadata_pair_parameter(path: &str) -> Option<&'static str> {
    SCHEMA_VERSION_METADATA_PAIR_MEMBERS
        .iter()
        .find(|(member, _)| *member == path)
        .map(|(_, parameter)| *parameter)
}

// ---------------------------------------------------------------------------
// The enumerated members a surface states its own sentence for
// ---------------------------------------------------------------------------
//
// The same layering once more, over the members whose VALUE SET a surface words itself: the
// recordings show a value outside the set of the enumerated type one of these members targets
// answered in the reading operation's own `InvalidInputException`, carrying that surface's own
// sentence rather than the constraint validator's `Member must satisfy enum value set: [ … ]`
// clause. Keyed by the member, because the sentence names the TYPE it is about.

/// The member path `GetSchemaVersionsDiff` carries the kind of difference it is asked for at,
/// as the framework's walk spells it.
const SCHEMA_DIFF_TYPE_PATH: &str = "schemaDiffType";

/// The surface's own sentence for a value outside the value set of the enumerated type the
/// member at `path` of `operation` targets, or `None` when this service states no sentence of
/// its own for that member — which keeps the constraint validator's clause.
///
/// Every violation of the refusal has to be one this function words, exactly as
/// [`schema_registry_bound_message`] requires of its own, so a request that ALSO broke a
/// constraint the validator answers keeps that clause rather than losing it to one member's
/// sentence; the first violation states the refusal, as a service that checks its members one
/// at a time states it.
///
/// The value the sentence quotes is the value the REQUEST carried (`violations` reach this as
/// [`as_submitted`] restored them), under the ceiling every clause of this emulator quotes one
/// under, so no refusal is sized by the request.
fn enum_value_message(operation: &str, violations: &[Violation]) -> Option<String> {
    if violations.is_empty()
        || !violations
            .iter()
            .all(|violation| enum_value_sentence(operation, violation).is_some())
    {
        return None;
    }
    violations
        .iter()
        .find_map(|violation| enum_value_sentence(operation, violation))
}

/// The sentence for the ONE violation `violation` of `operation`, or `None` when this service
/// words no value set of its own there.
fn enum_value_sentence(operation: &str, violation: &Violation) -> Option<String> {
    match (operation, violation.path.as_str(), &violation.kind) {
        // The kind of difference between two schema versions: the registry states the
        // enumerated type by the name its API publishes for it and the value the request sent,
        // and lists no set at all.
        (
            "GetSchemaVersionsDiff",
            SCHEMA_DIFF_TYPE_PATH,
            ViolationKind::EnumValue(_),
        ) => Some(crate::state::messages::invalid_schema_version_diff_type(
            violation.value.as_deref().unwrap_or_default(),
        )),
        _ => None,
    }
}

/// Whether `operation` is one of the SCHEMA REGISTRY's own: the three listings, the three
/// definition operations and the ones that address a registry or a schema set by name — the
/// surface whose recordings show it wording its own input validation rather than leaving it to
/// the constraint validator.
///
/// Read off the three sets above rather than restated, so an operation added to one of them is
/// an operation of this surface.
fn is_schema_registry_operation(operation: &str) -> bool {
    SCHEMA_REGISTRY_LISTINGS.contains(&operation)
        || SCHEMA_DEFINITION_OPERATIONS.contains(&operation)
        || SCHEMA_REGISTRY_NAME_OPERATIONS.contains(&operation)
}

/// The PARAMETER the schema registry names a `Description` by in its own refusal sentence,
/// which is that member spelled as the registry's API spells a parameter.
const DESCRIPTION_PARAMETER: &str = "description";

/// The registry's own refusal of a `Description` carrying a character the type that member
/// targets does not admit ([`is_modelled_description_string`]), or `None` for one inside the
/// expression and for a request that carries none.
///
/// RECORDED: the registry answers this in the operation's own `InvalidInputException`,
/// carrying the same sentence it refuses a NAME outside its own character set with
/// ([`registry_bound_message`]) — so one API words one check once, over the member it is
/// about. It is asked in the operation that reads the member, for the reason
/// [`is_modelled_hash_string`] states: the boundary validator compiles neither expression,
/// and a pattern it cannot compile admits every value — for a member the pre-dispatch layer
/// over this crate's whole operation surface cannot reach ([`declared_patterns`] reaches the
/// positions an input SCHEMA names, which a member of a NESTED structure is not).
#[must_use]
pub fn registry_description_refusal(description: Option<&str>) -> Option<String> {
    description
        .filter(|description| !is_modelled_description_string(description))
        .map(|_| crate::state::messages::parameter_value_not_valid(DESCRIPTION_PARAMETER))
}

// ---------------------------------------------------------------------------
// The refusal the framework boundary would answer instead
// ---------------------------------------------------------------------------
//
// A member supplied as null or empty is GLUE's refusal, not the constraint validator's, but
// neither half of it can be made inside a handler: an ABSENT member is
// found while the request is being READ, so no input value ever exists to judge (the
// model makes such a member non-`Option` on the generated input struct), and an EMPTY one
// breaks the member's modelled `@length` minimum, which the boundary walk answers before
// any handler runs. Taking the member off that walk is not the answer either, because the
// SAME `@length` carries the maximum the validator does answer. So the wrapper below runs
// the framework's own boundary walk first, answers exactly those two violations in the
// operation's own error, and leaves every other violation — the `@length` maximum included
// — to the boundary.

/// `InvalidInputException`'s wire error code and its modelled `@httpError`
/// (`smithy_query(query="shape",shape="InvalidInputException")`), restated here because
/// this file renders that error itself rather than returning it from a handler.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// See [`INVALID_INPUT_EXCEPTION`].
const INVALID_INPUT_EXCEPTION_STATUS: u16 = 400;

/// The status the constraint validator's refusal carries, which this file renders itself
/// for a wrapped operation — the same 400 the framework's own boundary answers with
/// (`crate::scaffolded::SyntheticFault::ValidationException`).
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The operations whose own input validation Glue words itself, each wrapped so a member
/// the request supplied no value for is answered in the operation's own modelled error, and
/// so a constraint clause quotes the value the request carried in its modelled form, at the
/// member paths that operation's own request model spells.
///
/// Every operation the sentences above word a refusal for, plus every one whose CLAUSE this
/// file states something of its own in — the value a collection member's clause quotes, the
/// requirement set a list element's clause nests, the paths [`REQUEST_MODEL_MEMBERS`] spells
/// — because none of those can be stated from the refusal seam, which is handed the
/// violations and neither the request nor the operation. One added to either set is wrapped
/// by adding one line here, and one that needs neither is served straight from the generated
/// routing table.
fn glue_input_validation_table<Eng: Send + Sync + 'static>(
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut refusals: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    register_input_validation::<crate::ops::create_database::CreateDatabase<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_database::UpdateDatabase<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_database::GetDatabase<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_database::DeleteDatabase<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::create_table::CreateTable<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_table::UpdateTable<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_table::GetTable<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_tables::GetTables<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_table::DeleteTable<Eng>>(&mut refusals);
    // The USER-DEFINED FUNCTION surface, whose own name members the catalog refuses null or
    // empty in its own words ([`FUNCTION_NAME_NULL_OR_EMPTY`],
    // [`FUNCTION_PATH_NULL_OR_EMPTY`]).
    register_input_validation::<
        crate::ops::create_user_defined_function::CreateUserDefinedFunction<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::update_user_defined_function::UpdateUserDefinedFunction<Eng>,
    >(&mut refusals);
    register_input_validation::<crate::ops::get_user_defined_function::GetUserDefinedFunction<Eng>>(
        &mut refusals,
    );
    register_input_validation::<
        crate::ops::delete_user_defined_function::DeleteUserDefinedFunction<Eng>,
    >(&mut refusals);
    // The TABLE OPTIMIZER family, whose API states every required member it was given none
    // of as `<Member> is required for <Operation>` ([`MEMBER_REQUIRED_OPERATIONS`]).
    register_input_validation::<crate::ops::create_table_optimizer::CreateTableOptimizer<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::delete_table_optimizer::DeleteTableOptimizer<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::get_table_optimizer::GetTableOptimizer<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::list_table_optimizer_runs::ListTableOptimizerRuns<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::update_table_optimizer::UpdateTableOptimizer<Eng>>(
        &mut refusals,
    );
    // The catalog's export configuration and the data quality run start, whose own
    // requirement sentences sit beside the family's above.
    register_input_validation::<
        crate::ops::put_data_catalog_export_configuration::PutDataCatalogExportConfiguration<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::start_data_quality_ruleset_evaluation_run::StartDataQualityRulesetEvaluationRun<
            Eng,
        >,
    >(&mut refusals);
    // Judges no member of its own: wrapped so a clause about its FLOATING-POINT member
    // quotes the submitted value in that member's modelled form
    // ([`in_floating_point_form`]), which the refusal seam cannot do.
    register_input_validation::<
        crate::ops::update_column_statistics_task_settings::UpdateColumnStatisticsTaskSettings<Eng>,
    >(&mut refusals);
    // The SCHEMA REGISTRY operations whose own bounds it states itself
    // ([`schema_registry_bound_message`]): the three listings holding a page size to the
    // range its modelled type declares, and the three operations holding a `SchemaDefinition`
    // to that member's modelled length.
    register_input_validation::<crate::ops::list_registries::ListRegistries<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::list_schemas::ListSchemas<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::list_schema_versions::ListSchemaVersions<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::create_schema::CreateSchema<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::register_schema_version::RegisterSchemaVersion<Eng>>(
        &mut refusals,
    );
    register_input_validation::<
        crate::ops::check_schema_version_validity::CheckSchemaVersionValidity<Eng>,
    >(&mut refusals);
    // The rest of the SCHEMA REGISTRY, wrapped for the other bound it states itself: a
    // registry's or a schema set's NAME past the length the type they are named by declares
    // ([`SCHEMA_REGISTRY_NAME_OPERATIONS`]). The three listings and the three definition
    // operations above carry those members too, so they are already wrapped.
    register_input_validation::<crate::ops::create_registry::CreateRegistry<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_registry::GetRegistry<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_registry::DeleteRegistry<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_registry::UpdateRegistry<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_schema::UpdateSchema<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_schema::GetSchema<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_schema_by_definition::GetSchemaByDefinition<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::get_schema_version::GetSchemaVersion<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::delete_schema_versions::DeleteSchemaVersions<Eng>>(
        &mut refusals,
    );
    // The operations one of whose members they judge themselves and word with NOTHING
    // ([`UNWORDED_REQUIRED_MEMBERS`]).
    register_input_validation::<crate::ops::batch_stop_job_run::BatchStopJobRun<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::cancel_ml_task_run::CancelMLTaskRun<Eng>>(
        &mut refusals,
    );
    // The LINEAGE node read, which states the requirement of the identifier it addresses a node
    // by in its own words ([`PARAMETER_REQUIRED_OPERATIONS`]).
    register_input_validation::<crate::ops::get_lineage_node::GetLineageNode<Eng>>(&mut refusals);
    // Judges no member of its own: wrapped so a clause about its BATCH member quotes the
    // collection the request carried ([`as_submitted`]), which the refusal seam cannot state
    // because it is handed the violations and not the request.
    register_input_validation::<crate::ops::batch_delete_partition::BatchDeletePartition<Eng>>(
        &mut refusals,
    );
    // The custom entity type surface, for that same reason: each judges no member of its own,
    // and each carries a LIST member whose clause has to quote the list the request sent — the
    // context words a custom pattern carries among them.
    register_input_validation::<
        crate::ops::batch_get_custom_entity_types::BatchGetCustomEntityTypes<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::create_custom_entity_type::CreateCustomEntityType<Eng>,
    >(&mut refusals);
    // The surfaces that answer a modelled-constraint violation in their own modelled error
    // ([`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`]): the wrapper is the only layer that can
    // render that error, because the refusal seam hands back a code and a lowercase message
    // and nothing else.
    register_input_validation::<
        crate::ops::get_data_quality_result_v2::GetDataQualityResultV2<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::get_security_configuration::GetSecurityConfiguration<Eng>,
    >(&mut refusals);
    register_input_validation::<crate::ops::update_dev_endpoint::UpdateDevEndpoint<Eng>>(
        &mut refusals,
    );
    // The batch read of an asset's iterable form items, for the same reason: the business
    // catalog answers a value outside one of its own members' modelled constraints — the
    // iterable form name past its maximum among them — in the operation's modelled error,
    // carrying the validator's own clause.
    register_input_validation::<
        crate::ops::batch_get_iterable_forms::BatchGetIterableForms<Eng>,
    >(&mut refusals);
    // The CATALOG RESOURCE operations, whose id is a catalog NAME and is therefore held to the
    // ceiling the catalog surface publishes for one rather than to the member's own modelled
    // length ([`catalog_name_bound_message`]): that sentence is reachable only from here,
    // because the boundary answers the member's length before any handler runs.
    register_input_validation::<crate::ops::get_catalog::GetCatalog<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_catalogs::GetCatalogs<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_catalog::DeleteCatalog<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_catalog::UpdateCatalog<Eng>>(&mut refusals);
    // The further surfaces that answer a modelled-constraint violation in their own modelled
    // error ([`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`]): the security configuration write and
    // delete, the tag write, the development endpoint create and the catalog discovery write —
    // the last of which additionally quotes no value in its clauses
    // ([`CONSTRAINT_WITHHOLDING_THE_VALUE_OPERATIONS`]).
    register_input_validation::<
        crate::ops::create_security_configuration::CreateSecurityConfiguration<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::delete_security_configuration::DeleteSecurityConfiguration<Eng>,
    >(&mut refusals);
    register_input_validation::<crate::ops::tag_resource::TagResource<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::create_dev_endpoint::CreateDevEndpoint<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::put_catalog_discovery::PutCatalogDiscovery<Eng>>(
        &mut refusals,
    );
    // The business-metadata READS addressing a record by an IDENTIFIER, which answer a value
    // outside that member's modelled length in their own modelled error
    // ([`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`]) with the clause quoting no value at all
    // ([`CONSTRAINT_WITHHOLDING_THE_VALUE_OPERATIONS`]): neither is reachable from the refusal
    // seam, which hands back a code and a lowercase message and nothing else.
    register_input_validation::<crate::ops::get_asset_type::GetAssetType<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_form_type::GetFormType<Eng>>(&mut refusals);
    // The REST of the business-metadata catalog, for the same two reasons
    // ([`METADATA_CATALOG_OPERATIONS`]): every operation of that surface answers a
    // modelled-constraint violation in its own `InvalidInputException` with the value
    // withheld, and the glossary write and delete additionally state the requirement of the
    // `Identifier` they address a glossary by in that surface's own words
    // ([`PARAMETER_REQUIRED_MEMBERS`]).
    register_input_validation::<crate::ops::associate_glossary_terms::AssociateGlossaryTerms<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::create_glossary::CreateGlossary<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::create_glossary_term::CreateGlossaryTerm<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::delete_asset::DeleteAsset<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_attachment::DeleteAttachment<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::delete_form_type::DeleteFormType<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_glossary::DeleteGlossary<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::delete_glossary_term::DeleteGlossaryTerm<Eng>>(
        &mut refusals,
    );
    register_input_validation::<
        crate::ops::disassociate_glossary_terms::DisassociateGlossaryTerms<Eng>,
    >(&mut refusals);
    register_input_validation::<crate::ops::get_asset::GetAsset<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_glossary::GetGlossary<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::get_glossary_term::GetGlossaryTerm<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::list_asset_types::ListAssetTypes<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::list_form_types::ListFormTypes<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::list_glossaries::ListGlossaries<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::list_glossary_terms::ListGlossaryTerms<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::list_iterable_forms::ListIterableForms<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::put_asset::PutAsset<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::put_attachment::PutAttachment<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::put_form_type::PutFormType<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_asset::UpdateAsset<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_glossary::UpdateGlossary<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::update_glossary_term::UpdateGlossaryTerm<Eng>>(
        &mut refusals,
    );
    // The schema version DIFF, which words a value outside the set of the enumerated type its
    // own member targets ([`enum_value_message`]).
    register_input_validation::<crate::ops::get_schema_versions_diff::GetSchemaVersionsDiff<Eng>>(
        &mut refusals,
    );
    // The batch read of data quality evaluation runs, which answers the `RunIds` it will not
    // serve with the error class alone ([`UNWORDED_CONSTRAINT_MEMBERS`]).
    register_input_validation::<
        crate::ops::batch_get_data_quality_ruleset_evaluation_run::BatchGetDataQualityRulesetEvaluationRun<
            Eng,
        >,
    >(&mut refusals);
    // The operations addressing a batch of resources by a BOUNDED LIST of their names: each
    // judges no member of its own, and a clause about a list past that bound quotes the list
    // the request carried ([`as_submitted`]), which the refusal seam cannot state because it
    // is handed the violations and not the request.
    register_input_validation::<crate::ops::batch_delete_connection::BatchDeleteConnection<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::batch_get_crawlers::BatchGetCrawlers<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::batch_get_workflows::BatchGetWorkflows<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::batch_get_blueprints::BatchGetBlueprints<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::batch_get_dev_endpoints::BatchGetDevEndpoints<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::get_crawler_metrics::GetCrawlerMetrics<Eng>>(
        &mut refusals,
    );
    // The PARTITION operations addressing a partition by its VALUE LIST: a constraint one of
    // those values breaks is stated at the list member over the value shape's whole
    // requirement set, quoting the list the request carried
    // ([`glue_constraint_refusal_of`]) — which only this side of the walk can read back.
    register_input_validation::<crate::ops::delete_partition::DeletePartition<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::get_partition::GetPartition<Eng>>(&mut refusals);
    // The operations addressing the statistics of ONE PARTITION by that same value list
    // ([`PARTITION_STATISTICS_OPERATIONS`]): the list is the ADDRESS of the partition those
    // statistics belong to, and a list that names no partition at all earns the surface's own
    // sentence in the operation's modelled error ([`partition_statistics_address_message`]).
    register_input_validation::<
        crate::ops::delete_column_statistics_for_partition::DeleteColumnStatisticsForPartition<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::get_column_statistics_for_partition::GetColumnStatisticsForPartition<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::update_column_statistics_for_partition::UpdateColumnStatisticsForPartition<Eng>,
    >(&mut refusals);
    // The schema VERSION METADATA writes, which name the two members of the pair they address
    // as parameters of their own and refuse a value outside what either admits in that wording
    // ([`metadata_pair_member_message`]).
    register_input_validation::<
        crate::ops::put_schema_version_metadata::PutSchemaVersionMetadata<Eng>,
    >(&mut refusals);
    register_input_validation::<
        crate::ops::remove_schema_version_metadata::RemoveSchemaVersionMetadata<Eng>,
    >(&mut refusals);
    // The operations whose own request model spells a member of theirs differently from the
    // wire input shape, or carries it in more than one place ([`REQUEST_MODEL_MEMBERS`]): the
    // wrapper is the only layer that knows WHICH operation read the request and can therefore
    // state those paths.
    register_input_validation::<crate::ops::create_partition::CreatePartition<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::batch_create_partition::BatchCreatePartition<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::batch_update_partition::BatchUpdatePartition<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::describe_entity::DescribeEntity<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::list_entities::ListEntities<Eng>>(&mut refusals);
    register_input_validation::<crate::ops::test_connection::TestConnection<Eng>>(&mut refusals);
    // The RESOURCE POLICY surface, whose `ResourceArn` is declared `length 1..10240`: each
    // judges no member of its own, and a clause about a value past that length quotes the
    // WHOLE ARN the request carried ([`as_submitted`]) — which only this side of the walk can
    // read back, the boundary having kept its own elision of it.
    register_input_validation::<crate::ops::get_resource_policy::GetResourcePolicy<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::put_resource_policy::PutResourcePolicy<Eng>>(
        &mut refusals,
    );
    register_input_validation::<crate::ops::delete_resource_policy::DeleteResourcePolicy<Eng>>(
        &mut refusals,
    );
    refusals
}

/// Register one operation's wrapper under the key the model names that operation by, read
/// off the operation itself so the table cannot be keyed by a hand-typed name that drifts
/// from the model.
///
/// The wrapper is composed inside the shared request-id report, so the refusal it words
/// names the request it answered exactly as the generated operation's own answers do — and it
/// goes in behind a trait object ([`Wrapped`]), so that report is compiled once for the whole
/// table rather than once per operation.
fn register_input_validation<Op: Operation>(
    refusals: &mut HashMap<&'static str, Box<dyn ErasedOperation>>,
) {
    refusals.insert(
        Op::NAME,
        Box::new(ServedOperation::header(Wrapped(Box::new(
            GlueInputValidation::<Op>::new(),
        )))),
    );
}

/// The same table with every entry served only to a caller IAM lets act on the machine
/// learning transform its request addresses ([`ml_transform_authorization`]).
///
/// Wrapped here rather than inside [`register_input_validation`] so that building the table
/// stays one line per operation: the stage is a property of the REQUEST (which resource it
/// addresses) and not of any one operation's input validation, and it has to sit in FRONT of
/// that validation, which is what wrapping each entry from outside gives.
fn authorized_input_refusals<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    table: HashMap<&'static str, Box<dyn ErasedOperation>>,
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    table
        .into_iter()
        .map(|(operation, wrapper)| {
            let authorized: Box<dyn ErasedOperation> = Box::new(
                ml_transform_authorization::Authorized::new(Arc::clone(engine), wrapper),
            );
            (operation, authorized)
        })
        .collect()
}

/// One wrapped operation behind a trait object.
///
/// The request-id report is generic over WHAT it wraps, so composing it around each
/// operation's own wrapper would compile that report once per operation. What it wraps here
/// is always the same thing — an operation served through [`GlueInputValidation`] — so the
/// wrapper goes in erased and the report is compiled once. Everything it does is the wrapped
/// operation's own.
struct Wrapped(Box<dyn ErasedOperation>);

impl ErasedOperation for Wrapped {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        self.0.run(svc, req, ctx)
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.0.auth_schemes()
    }
}

/// One modelled operation, served so that a request supplying no value for one of the
/// members whose requirement Glue states itself is answered in the operation's own modelled
/// `InvalidInputException` rather than in the framework's refusal body, which carries an
/// error code and a lowercase `message` and nothing else
/// (`smithy_server_runtime::Refused`) — and so that a constraint clause about any OTHER
/// member of it quotes the submitted value in that member's own modelled form.
///
/// Zero-sized: the wrapper holds no engine and no operation instance. It carries the
/// operation TYPE, which is all it needs — the input shape to read the request into and
/// the input `Schema` to read it against — and hands a request it does not refuse to the
/// one operation instance the generated routing table built from the shared engine. There
/// is therefore no second instance of any operation and no second store.
///
/// A request this wrapper does not refuse is READ TWICE, once here and once in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation. That cost is deliberate, bounded by the body limits the framework already
/// enforces, and paid only by the few operations the table above names.
struct GlueInputValidation<Op> {
    operation: PhantomData<fn() -> Op>,
}

impl<Op> GlueInputValidation<Op> {
    const fn new() -> Self {
        Self {
            operation: PhantomData,
        }
    }
}

impl<Op: Operation> ErasedOperation for GlueInputValidation<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        // Everything this wrapper does with the operation TYPE is read HERE — its name, its
        // input schema and the two walks that have to be generic over it — and the request is
        // then served by the one shared body below. So wrapping another operation costs a
        // name, a schema and two function pointers rather than another copy of that body,
        // which is what keeps the table above cheap to extend.
        stated_then_served(
            svc,
            req,
            ctx,
            Op::NAME,
            Op::INPUT_SCHEMA,
            refusing_violations_of::<Op>,
            submitted_lists_of::<Op>,
        )
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names (the generated table's instance), which is what the model bakes
    /// them on, so wrapping an operation cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// The framework's own boundary walk over ONE operation's input, as a function this file can
/// hand to a body that is not generic over that operation ([`stated_then_served`]).
///
/// The walk that renders a MAP as the entries it holds, because a clause of this service
/// stated at a map-valued member quotes the map the request carried
/// (`service_common::validation::refusing_violations_with_mapped_echoes`): the framework's own
/// echo for a collection is how many entries it held, which no caller sent. The LISTS that walk
/// also offers are read where they are needed instead ([`submitted_lists_of`]), so this hands
/// back only the echoed violations and the two walks stay one function pointer each.
///
/// One LEAF value is collected up to the ceiling this service states for the longest member its
/// own model declares ([`quoted_values::MAX_QUOTED_VALUE`]) rather than up to the shared crate's
/// own, so a clause about a value past a bound this model declares above that crate's ceiling
/// still quotes the value whole. Every other bound on what a clause may quote stays the shared
/// walk's.
fn refusing_violations_of<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &aws_smithy_runtime_api::http::Request,
) -> Vec<(Violation, SubmittedEcho)> {
    ::service_common::validation::refusing_violations_with_mapped_echoes_quoting_up_to::<Op>(
        protocol,
        req,
        quoted_values::MAX_QUOTED_VALUE,
    )
    .0
}

/// The LISTS one operation's request carried, as the same kind of function
/// ([`submitted_request_lists`]).
fn submitted_lists_of<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &aws_smithy_runtime_api::http::Request,
) -> HashMap<String, String> {
    ::service_common::validation::submitted_request_lists::<Op>(protocol, req)
}

/// How [`stated_then_served`] collects one request's violations: the operation's own walk
/// ([`refusing_violations_of`]), passed as a pointer so the body below is compiled ONCE for
/// every wrapped operation rather than once per operation.
type ViolationWalk = fn(
    &dyn ServerHttpProtocol,
    &aws_smithy_runtime_api::http::Request,
) -> Vec<(Violation, SubmittedEcho)>;

/// The same for the LISTS that request carried ([`submitted_lists_of`]).
type ListWalk =
    fn(&dyn ServerHttpProtocol, &aws_smithy_runtime_api::http::Request) -> HashMap<String, String>;

/// Serve one request of the operation named `operation`: refused in this service's own
/// wording where the boundary walk finds something this file states
/// ([`stated_refusal`]), and otherwise handed to the generated operation.
///
/// The ONE body behind [`GlueInputValidation`], shared by every operation the table above
/// wraps: everything that depends on the operation is passed in — its name, the input schema
/// a clause is stated against, and the two walks over its input.
fn stated_then_served<'r>(
    svc: &'r dyn Service,
    req: &'r aws_smithy_runtime_api::http::Request,
    ctx: &'r OperationContext<'r>,
    operation: &'static str,
    input_schema: &'static ::aws_smithy_schema::Schema,
    walk: ViolationWalk,
    lists: ListWalk,
) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
    Box::pin(async move {
        let started = std::time::Instant::now();
        // The protocol is read, used and dropped inside this one block:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
        // below would make this future non-`Send`.
        let refused = {
            let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
            // The framework's OWN boundary walk, collected through the shared half
            // every service that words its own pre-handler refusal uses — the
            // protocol's deserializer plus `constraints::validate` over the built
            // input — so this cannot find a different violation set from the sequence
            // that follows it. It additionally hands back how a clause can state each
            // violation's value, which only this side of the walk can do: the framework
            // elides a long value and summarises a COLLECTION as how many elements it
            // held, and AWS quotes the value the request carried ([`as_submitted`]).
            let echoed = walk(protocol, req);
            // The LISTS the request carried, which no violation holds: a constraint one of a
            // list's elements broke is stated at the list member quoting the whole list
            // ([`glue_constraint_refusal_of`]), and only this side of the walk can read it
            // back. Collected through the shared reading of the request
            // (`service_common::validation::submitted_request_lists`, which owns every bound
            // on what one clause may quote) and only for a request there is something to
            // state about, so a served request pays nothing for it.
            let submitted_lists = if echoed.is_empty() {
                HashMap::new()
            } else {
                lists(protocol, req)
            };
            // How many elements the request carried at one of its LIST members, for the
            // operations whose request model repeats a member on each element of a batch
            // ([`REQUEST_MODEL_MEMBERS`]): read off the positions this one walk already
            // reported rather than from a read of its own.
            let positions = |member: &str| carried_positions(member, &submitted_lists, &echoed);
            let stated_lists = stated_collections(operation, &submitted_lists, &positions);
            let quoted_collection = |collection: &str| stated_lists.get(collection).cloned();
            stated_response(
                operation,
                input_schema,
                protocol,
                &echoed,
                &quoted_collection,
                &positions,
            )
        };
        if let Some(response) = refused {
            // The row the framework sequence would have recorded for this request, so
            // a refused one is not a hole in the telemetry series.
            record_input_refusal(operation, ctx, started.elapsed());
            return response;
        }
        // Nothing to state: the request is served by the generated operation, which
        // runs the whole framework sequence (deserialize, validate, handle, serialize)
        // plus its telemetry over the same bytes. Reached through the routing table
        // rather than through `override_operation`, which would route straight back
        // here. What that operation answered is then carried as the front end serving its
        // surface carries it ([`metadata_front_door`]) — the refusal THIS wrapper rendered
        // above is the front end's own answer and is left in its own words, which is why the
        // member is put on here rather than around the whole wrapper.
        match svc.definition().routing_table().get(operation) {
            Some(served) => {
                let answered = served.run(svc, req, ctx).await;
                if metadata_front_door::serves(operation) {
                    return metadata_front_door::as_the_front_door_carries_it(answered);
                }
                answered
            }
            // Unreachable in practice: this wrapper is only reachable under the key
            // the generated table registered. Answer the framework's own
            // no-such-operation response rather than inventing one.
            None => svc.definition().routing_error_response(req),
        }
    })
}

/// The RESPONSE this service answers the pre-handler refusal `echoed` carries with, or `None`
/// when there is nothing to state — which leaves the request to the operation itself.
///
/// The ONE place a pre-handler refusal of this service is worded and serialized, so the two
/// layers that answer one — the wrapper above, and the layer that states the expressions the
/// boundary cannot apply ([`declared_patterns`]) — cannot word or render one differently:
/// which error carries the refusal is [`stated_refusal`]'s decision, and the body is
/// [`serialized_refusal`]'s rendering of it in the protocol the request is served in.
fn stated_response(
    operation: &'static str,
    input_schema: &'static ::aws_smithy_schema::Schema,
    protocol: &dyn ServerHttpProtocol,
    echoed: &[(Violation, SubmittedEcho)],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
    positions: &dyn Fn(&str) -> usize,
) -> Option<aws_smithy_runtime_api::http::Response> {
    match stated_refusal(
        operation,
        input_schema,
        echoed,
        quoted_collection,
        positions,
    ) {
        // Glue's own refusal, in the operation's own modelled error: a member
        // it was given no value for, or — for an operation that reports every
        // refusal of its input that way — the constraint envelope inside that
        // operation's JSON envelope. The `Message` member carries the sentence
        // the API states for the check, and nothing where the API states none
        // ([`UNWORDED_REQUIRED_MEMBERS`]).
        Some(StatedRefusal::Modelled(message)) => serialized_refusal(
            operation,
            protocol,
            &crate::ops::types::InvalidInputException {
                message,
                from_federation_source: None,
            },
            &crate::ops::types::SCHEMA_INVALID_INPUT_EXCEPTION,
            INVALID_INPUT_EXCEPTION,
            INVALID_INPUT_EXCEPTION_STATUS,
        ),
        // Every other violation is the constraint validator's, and is stated
        // the way AWS states one: the envelope and clauses the shared renderer
        // owns, over the restored values above, at the member paths Glue's own
        // API spells and in the member's own modelled form
        // ([`glue_constraint_refusal_of`]).
        Some(StatedRefusal::Constraint { code, message }) => serialized_refusal(
            operation,
            protocol,
            &crate::scaffolded::ValidationException::new(message),
            &crate::scaffolded::VALIDATION_EXCEPTION_SCHEMA,
            &code,
            VALIDATION_EXCEPTION_STATUS,
        ),
        None => None,
    }
}

/// Serialize one refusal in the protocol the request is served in, or `None` when it will
/// not serialize — which leaves the request to the framework, refused in the framework's
/// own envelope. That is the very divergence this wrapper removes, so it is logged rather
/// than passed over silently.
///
/// `operation` is handed over rather than read off a type parameter, so the one body here is
/// shared by every wrapped operation instead of compiled once per operation: nothing in it
/// depends on the operation's own types. It is the operation's own name, which the layers that
/// hold one as the request's routing key pass straight through.
fn serialized_refusal(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    error: &dyn ::aws_smithy_schema::serde::SerializableStruct,
    error_schema: &::aws_smithy_schema::Schema,
    error_code: &str,
    http_status: u16,
) -> Option<aws_smithy_runtime_api::http::Response> {
    match protocol.serialize_error(error, error_schema, error_code, http_status) {
        Ok(response) => Some(response),
        Err(error) => {
            ::tracing::warn!(
                operation,
                %error,
                "this service's own refusal would not serialize; it falls back to the \
                 framework's own envelope"
            );
            None
        }
    }
}

/// Glue's own sentence for a request that supplied NO VALUE for one of `operation`'s
/// members whose requirement Glue states itself, or `None` for every other violation set —
/// which keeps the constraint validator's envelope.
///
/// Only a member the request gave no value for is answered here: absent, or a string or
/// collection supplied empty, which the service reads as the same omission
/// ([`supplies_no_value`]). A violation of any other class — a value PAST a member's
/// modelled maximum, a value outside a `@range` or an enum's value set — is left to the
/// boundary, which answers it in the constraint envelope the recordings show the validator
/// answering.
fn supplies_no_value_message(operation: &str, violations: &[Violation]) -> Option<String> {
    if !supplies_no_value_only(violations) {
        return None;
    }
    // The first violation states the refusal, as a service that checks its members one at a
    // time states it.
    violations
        .iter()
        .find_map(|violation| required_member_message(operation, &violation.path))
}

/// Whether the whole refusal says the request supplied NO VALUE for one or more members
/// ([`supplies_no_value`]) — the one condition the layering above turns on.
///
/// EVERY violation of the set has to be one of those, so a request that ALSO broke a
/// constraint the validator answers keeps the validator's envelope rather than losing that
/// clause to a sentence about an omission.
fn supplies_no_value_only(violations: &[Violation]) -> bool {
    !violations.is_empty() && violations.iter().all(supplies_no_value)
}

/// The members whose requirement Glue states itself but words with NOTHING: a request that
/// supplies no value for one is refused in the reading operation's own modelled
/// `InvalidInputException` (HTTP 400) and states no message at all, so the error CLASS is the
/// whole refusal and a client reading the typed error its modelled union carries sees
/// everything the service said.
///
/// Keyed by MEMBER, as the sentences above are, because that is what the recordings show: a
/// value-less member of ONE operation is answered in its own modelled error — the member
/// NAMING THE RESOURCE the call addresses, which this service resolves before anything else
/// — while another member of that same operation keeps the constraint validator's
/// `ValidationException`, so the layering cannot be read off the operation.
const UNWORDED_REQUIRED_MEMBERS: [(&str, &str); 2] = [
    ("BatchStopJobRun", "jobName"),
    ("CancelMLTaskRun", "transformId"),
];

/// Whether `operation` judges the member at `path` itself and words that check with nothing
/// ([`UNWORDED_REQUIRED_MEMBERS`]).
///
/// The member paths are the ones the model declares, spelled as the framework spells a
/// violation path, exactly as [`required_member_message`] spells them.
fn judged_without_a_message(operation: &str, path: &str) -> bool {
    UNWORDED_REQUIRED_MEMBERS
        .iter()
        .any(|(named, member)| *named == operation && *member == path)
}

/// The operations that state every refusal the PRE-HANDLER walk words for them in their own
/// modelled `InvalidInputException`, whose `Message` carries the refusal text inside a JSON
/// object of one member ([`json_enveloped`]) — and whose constraint clauses therefore
/// WITHHOLD the value the request submitted, which is what the recorded clauses of this
/// surface do.
///
/// RECORDED, per operation: the envelope is a property of the surface in front of the
/// operation and not of the constraint that fired, so a requirement this service states and
/// a modelled constraint the validator states reach a caller the same way.
const JSON_ENVELOPE_OPERATIONS: [&str; 1] = ["PutDataCatalogExportConfiguration"];

/// The operations that state a refusal of a MODELLED CONSTRAINT in their own modelled
/// `InvalidInputException` — HTTP 400, the clause in the `Message` member the model declares
/// for that error — rather than in the cross-service constraint validator's
/// `ValidationException` and its lowercase `message`.
///
/// RECORDED, per operation, for the reason [`JSON_ENVELOPE_OPERATIONS`] is: WHICH of the two
/// layers in front of this service answers a constraint violation is a property of the
/// SURFACE and not of the constraint that fired or of the error set an operation models —
/// every operation of this API models `InvalidInputException`, and most of them are still
/// recorded answering the validator's envelope — so it cannot be read off the model. The
/// CLAUSE itself is untouched: the envelope, the member path, the requirement and the quoted
/// value stay the shared renderer's ([`glue_constraint_refusal_of`]), so one constraint reads
/// alike whichever of the two errors carries it, and an operation added to this set is added
/// by one line here plus its line in [`glue_input_validation_table`].
const CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS: [&str; 8] = [
    "CreateDevEndpoint",
    "CreateSecurityConfiguration",
    "DeleteSecurityConfiguration",
    "GetDataQualityResultV2",
    "GetSecurityConfiguration",
    "PutCatalogDiscovery",
    "TagResource",
    "UpdateDevEndpoint",
];

/// The operations of this service's BUSINESS-METADATA CATALOG — its assets and their
/// attachments and iterable forms, its asset types, its metadata form types, its business
/// glossaries and their terms — whose whole input validation that surface answers in the
/// operation's own modelled `InvalidInputException` (HTTP 400, the clause in the `Message`
/// member the model declares), with the clause quoting NO VALUE at all.
///
/// The ONE list of that surface's operations: it is also what the front end serving the
/// catalog answers for ([`metadata_front_door::FRONT_DOOR_OPERATIONS`]), so the dialect a
/// refusal of the catalog is worded in and the front end it is carried out through cannot
/// disagree about which operations the catalog serves.
///
/// RECORDED, per surface, for the reason [`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`] is: which
/// of the two layers in front of this service answers a constraint violation, and how much of
/// the refused request its clause quotes, belong to the SURFACE and not to the constraint that
/// fired or to the error set an operation models — every operation of this API models
/// `InvalidInputException`, and most of them are still recorded answering the constraint
/// validator's `ValidationException` envelope. Named as the whole SURFACE rather than as the
/// operations one recording happens to cover: a request to any of them breaking one of its
/// members' modelled constraints is the same refusal, and the surface already states a check
/// it makes itself in exactly this dialect
/// (`crate::state::malformed_form_type_name_message`).
///
/// `SearchAssets` is NOT among them: it is served by the front end that answers in its own
/// media type ([`REST_JSON_MEDIA_TYPE_OPERATIONS`]), which is read after this layer, so a
/// refusal worded here would lose that front end's own envelope.
const METADATA_CATALOG_OPERATIONS: [&str; 26] = [
    "AssociateGlossaryTerms",
    "BatchGetIterableForms",
    "CreateGlossary",
    "CreateGlossaryTerm",
    "DeleteAsset",
    "DeleteAttachment",
    "DeleteFormType",
    "DeleteGlossary",
    "DeleteGlossaryTerm",
    "DisassociateGlossaryTerms",
    "GetAsset",
    "GetAssetType",
    "GetFormType",
    "GetGlossary",
    "GetGlossaryTerm",
    "ListAssetTypes",
    "ListFormTypes",
    "ListGlossaries",
    "ListGlossaryTerms",
    "ListIterableForms",
    "PutAsset",
    "PutAttachment",
    "PutFormType",
    "UpdateAsset",
    "UpdateGlossary",
    "UpdateGlossaryTerm",
];

/// Whether `operation` carries a refusal of a MODELLED CONSTRAINT in its own modelled
/// `InvalidInputException` rather than in the constraint validator's `ValidationException`.
fn states_a_constraint_in_its_modelled_error(operation: &str) -> bool {
    CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS.contains(&operation)
        || METADATA_CATALOG_OPERATIONS.contains(&operation)
}

/// Whether a constraint clause of `operation` quotes NO VALUE at all
/// ([`CONSTRAINT_WITHHOLDING_THE_VALUE_OPERATIONS`]).
fn withholds_the_constraint_value(operation: &str) -> bool {
    CONSTRAINT_WITHHOLDING_THE_VALUE_OPERATIONS.contains(&operation)
        || METADATA_CATALOG_OPERATIONS.contains(&operation)
}

/// The operations whose constraint clauses quote NO VALUE at all: the clause names the member
/// and the requirement, `Value at '<member path>' failed to satisfy constraint: <requirement>`.
///
/// RECORDED, per operation, for the reason [`CONSTRAINT_IN_MODELLED_ERROR_OPERATIONS`] is: how
/// much of the refused request a clause quotes belongs to the SURFACE in front of the operation
/// and not to the constraint that fired or to the member's own shape — the same enumerated
/// value is quoted by one surface's clause and withheld by another's — so it cannot be read off
/// the model. Everything else about the clause is untouched
/// ([`glue_constraint_refusal_of_withholding`]). Read through
/// [`withholds_the_constraint_value`], beside the whole surface that withholds it
/// ([`METADATA_CATALOG_OPERATIONS`]).
const CONSTRAINT_WITHHOLDING_THE_VALUE_OPERATIONS: [&str; 1] = ["PutCatalogDiscovery"];

/// The members whose refusal of a MODELLED CONSTRAINT the reading operation answers with the
/// error CLASS alone: HTTP 400 `InvalidInputException` and no message at all, so the class is
/// the whole refusal.
///
/// Keyed by MEMBER, as [`UNWORDED_REQUIRED_MEMBERS`] is and for the same reason: the batch read
/// of data quality evaluation runs states no sentence for the `RunIds` it will not serve, while
/// it words a refusal of one ELEMENT of that list itself
/// (`crate::ops::batch_get_data_quality_ruleset_evaluation_run`), so the layering cannot be read
/// off the operation.
const UNWORDED_CONSTRAINT_MEMBERS: [(&str, &str); 1] =
    [("BatchGetDataQualityRulesetEvaluationRun", "runIds")];

/// Whether every violation of `violations` is at a member `operation` answers with the error
/// class alone ([`UNWORDED_CONSTRAINT_MEMBERS`]).
///
/// EVERY violation has to be one of those, exactly as the layers above require of their own, so
/// a request that ALSO broke a constraint this service words keeps that wording rather than
/// losing it to a refusal that says nothing.
fn unworded_constraint_only(operation: &str, violations: &[Violation]) -> bool {
    !violations.is_empty()
        && violations.iter().all(|violation| {
            UNWORDED_CONSTRAINT_MEMBERS
                .iter()
                .any(|(named, member)| *named == operation && *member == violation.path)
        })
}

/// `text` inside the JSON object [`JSON_ENVELOPE_OPERATIONS`] carry their refusals in.
///
/// Built with the JSON serializer rather than by formatting braces, so a sentence carrying a
/// quote or a backslash — a clause quoting a caller's own value — is escaped as JSON
/// requires and the envelope stays one well-formed object.
fn json_enveloped(text: &str) -> String {
    ::serde_json::json!({ "Message": text }).to_string()
}

/// How this service states ONE pre-handler refusal: in which error, and with what text.
enum StatedRefusal {
    /// The operation's own modelled `InvalidInputException` (HTTP 400, prose in the
    /// `Message` member the model declares) — carrying no `Message` at all for an operation
    /// whose API states none ([`UNWORDED_REQUIRED_MEMBERS`]).
    Modelled(Option<String>),
    /// The constraint validator's envelope, under the error code the shared renderer states
    /// for it.
    Constraint { code: String, message: String },
}

/// How `operation` states the refusal `violations` carry, or `None` when there is nothing to
/// state — which leaves the request to the operation itself.
///
/// Takes the operation's NAME and its input `Schema` as values rather than as a type
/// parameter, so one copy of this decision serves every wrapped operation
/// ([`GlueInputValidation`]).
///
/// The one place the two layers are chosen between, so a wrapped operation cannot word one
/// of them differently from another: Glue's own requirement sentence when the request
/// supplied no value for a member Glue states one for, then the modelled error WITHOUT a
/// sentence for a member Glue judges and words with nothing
/// ([`UNWORDED_REQUIRED_MEMBERS`]), then the schema registry's own
/// sentence for a member whose value is outside the bound that registry states itself
/// ([`schema_registry_bound_message`]), else the constraint envelope; and,
/// for an operation that reports every refusal of its input as its own error
/// ([`JSON_ENVELOPE_OPERATIONS`]), either of those inside that operation's JSON envelope.
///
/// The layer is chosen from the violations as the framework's walk recorded them — a
/// collection supplied EMPTY is the walk's own `0 items` summary, which is how an omission is
/// told from a value — and only the constraint clause then quotes the value the request
/// carried ([`as_submitted`]) and the list one of whose elements broke a constraint
/// (`quoted_collection`).
///
/// The operation is handed over as its NAME and its INPUT SHAPE rather than as a type
/// parameter, which is all of it this reads: so the one body here — the two layers, every
/// sentence and the whole clause rendering under them — is shared by every wrapped operation
/// instead of compiled once per operation.
///
/// Glue's own sentences are chosen by the member the framework's walk REPORTED, and only the
/// constraint clause is then stated at the member paths that operation's own request model
/// spells ([`request_model_paths`], which `positions` answers one batch member's element
/// count for): what a sentence of this service answers is decided by the member the request
/// carried, while what a clause NAMES is what the layer in front of this service names.
fn stated_refusal(
    operation: &str,
    input_schema: &'static ::aws_smithy_schema::Schema,
    echoed: &[(Violation, SubmittedEcho)],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
    positions: &dyn Fn(&str) -> usize,
) -> Option<StatedRefusal> {
    let stated_paths = |path: &str| request_model_paths(operation, path, positions);
    let violations: Vec<Violation> = echoed
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    // Every clause's value half as the request carried it, which is what a sentence quoting the
    // refused value states as well as what a constraint clause does — read once, so the two
    // layers below quote one value.
    let submitted = as_submitted(echoed);
    let own = supplies_no_value_message(operation, &violations)
        .or_else(|| schema_registry_bound_message(operation, &violations))
        .or_else(|| catalog_name_bound_message(operation, &violations))
        .or_else(|| partition_statistics_address_message(operation, &violations))
        .or_else(|| metadata_pair_member_message(operation, &violations))
        .or_else(|| enum_value_message(operation, &submitted));
    if JSON_ENVELOPE_OPERATIONS.contains(&operation) {
        let text = match own {
            Some(sentence) => sentence,
            // The value half is dropped: this surface's recorded constraint clauses name
            // the member and the requirement and quote no value at all.
            None => {
                glue_constraint_refusal_withholding(input_schema, &violations, &stated_paths)?
                    .message
            }
        };
        return Some(StatedRefusal::Modelled(Some(json_enveloped(&text))));
    }
    match own {
        Some(sentence) => Some(StatedRefusal::Modelled(Some(sentence))),
        // The same layering over a member this service judges and words with nothing: one
        // member of the set is enough to state the refusal, as a service that checks its
        // members one at a time states it, and that refusal is the error class alone.
        None if supplies_no_value_only(&violations)
            && violations
                .iter()
                .any(|violation| judged_without_a_message(operation, &violation.path)) =>
        {
            Some(StatedRefusal::Modelled(None))
        }
        // The same layering over a MODELLED CONSTRAINT the reading operation answers with the
        // error class alone ([`UNWORDED_CONSTRAINT_MEMBERS`]): the class is the whole refusal,
        // so no clause is rendered for it at all.
        None if unworded_constraint_only(operation, &violations) => {
            Some(StatedRefusal::Modelled(None))
        }
        None => {
            // How much of the refused value the clause quotes is the surface's own
            // ([`withholds_the_constraint_value`]); everything else about the clause — the
            // `@pattern` rendering included — is one rendering either way.
            let stated = if withholds_the_constraint_value(operation) {
                glue_constraint_refusal_of_withholding(
                    input_schema,
                    &submitted,
                    quoted_collection,
                    &stated_paths,
                )?
            } else {
                glue_constraint_refusal_of(
                    input_schema,
                    &submitted,
                    quoted_collection,
                    &stated_paths,
                )?
            };
            // Which ERROR the clause travels in is the surface's own: the operations
            // recorded answering a modelled-constraint violation in Glue's own error class
            // ([`states_a_constraint_in_its_modelled_error`]) carry the very same clause in
            // that error's `Message`, and every other operation keeps the constraint
            // validator's envelope under the code the shared renderer states for it.
            if states_a_constraint_in_its_modelled_error(operation) {
                return Some(StatedRefusal::Modelled(Some(stated.message)));
            }
            Some(StatedRefusal::Constraint {
                code: stated.code,
                message: stated.message,
            })
        }
    }
}

/// Every clause's value half as the request carried it: the WHOLE value where the framework's
/// walk stored its own elision of one, and the COLLECTION itself where that walk stored only
/// how many elements the collection held.
///
/// A constraint message is the only place the server reports the offending input back, and
/// AWS quotes it whichever shape it had — a list as its bracketed elements, a structure as
/// `<Shape>(<member>=<value>, …)` — so a clause about a LIST member states the list and not
/// the walk's `<n> items` summary, which no caller sent and which the shared renderer
/// therefore drops. Both restorings are the shared ones
/// (`service_common::validation_message::quoting_the_whole_submitted_value` and
/// `quoting_the_submitted_collection`), so nothing of how a value is rendered lives here; a
/// value the echo walk could not render keeps what the framework stored, which leaves the
/// clause as it is rather than losing it.
fn as_submitted(echoed: &[(Violation, SubmittedEcho)]) -> Vec<Violation> {
    echoed
        .iter()
        .map(|(violation, echo)| {
            let whole = ::service_common::validation_message::quoting_the_whole_submitted_value(
                violation.clone(),
                echo,
            );
            ::service_common::validation_message::quoting_the_submitted_collection(
                whole,
                echo.clone(),
            )
        })
        .collect()
}

/// Whether this violation says the request supplied NO value for the member: it carried
/// none at all, or carried one the member's modelled `@length` MINIMUM rules out as empty —
/// the empty string for a string member, and the empty list or map for a collection one,
/// which the framework's walk renders as `0 items` / `0 entries`
/// (`service_common::validation_message::list_item_count` and its sibling read those
/// renderings, so the two layers cannot disagree about which is which).
///
/// A value that merely breaks a different bound is not this refusal, so nothing else is
/// folded into it.
fn supplies_no_value(violation: &Violation) -> bool {
    match violation.kind {
        ViolationKind::MissingRequiredMember => true,
        ViolationKind::MinLength(_) => violation.value.as_deref().is_some_and(|stored| {
            stored.is_empty()
                || ::service_common::validation_message::list_item_count(stored) == Some(0)
                || ::service_common::validation_message::map_entry_count(stored) == Some(0)
        }),
        _ => false,
    }
}

/// Glue's sentence for the member at `path` of `operation` that the request supplied no
/// value for, or `None` when Glue states no requirement of its own for that member — which
/// leaves the refusal to the boundary.
///
/// The member paths are the ones the model declares, spelled as the framework spells a
/// violation path (lowerCamel, a nested member under its enclosing member).
fn required_member_message(operation: &str, path: &str) -> Option<String> {
    match (operation, path) {
        ("StartDataQualityRulesetEvaluationRun", "rulesetNames") => {
            Some(AT_LEAST_ONE_RULESET_NAME.to_string())
        }
        // The WORKFLOW batch read, which states the requirement of the batch itself: a request
        // that named no workflow addresses nothing, so it is refused rather than answered with
        // an empty batch.
        ("BatchGetWorkflows", "names") => Some(WORKFLOW_NAMES_REQUIRED.to_string()),
        // The CRAWLER batch read, which states that requirement as the COUNT of crawlers it
        // serves ([`crate::ops::batch_get_crawlers::REQUESTED_CRAWLERS_MINIMUM`]): a batch that
        // named none is outside that count, whether the member was left out or supplied as the
        // empty list, so one sentence answers the check wherever the count is judged — here for
        // the member the model requires, and in the operation itself for every count the
        // boundary admits.
        ("BatchGetCrawlers", "crawlerNames") => {
            Some(crate::state::messages::requested_crawlers_outside_range(
                crate::ops::batch_get_crawlers::REQUESTED_CRAWLERS_MINIMUM,
                crate::ops::batch_get_crawlers::REQUESTED_CRAWLERS_MAXIMUM,
            ))
        }
        _ if MEMBER_REQUIRED_OPERATIONS.contains(&operation) => {
            Some(member_required_for(&as_modelled_member(path)?, operation))
        }
        _ if states_the_parameter_requirement(operation, path) => Some(parameter_required(path)),
        // The CATALOG's own name sentences, which several operations share and which are
        // asked last: an operation stating its own requirement above states that one, and
        // the catalog's `databaseName` is not every surface's `DatabaseName`.
        _ => name_refusal_message(operation, path).map(str::to_string),
    }
}

/// The catalog's sentence for the name member at `path` of `operation`, or `None` when
/// `path` is no name member of the catalog's databases, tables and functions.
///
/// The member paths are the ones the model declares, spelled as the framework spells a
/// violation path (lowerCamel, a nested member under its enclosing member). Which sentence
/// a member takes is mostly a property of what it names rather than of the operation that
/// carries it: a resource's OWN name member is the one the catalog will not take null or
/// empty, the `DatabaseName` that addresses the database an operation works in is the one it
/// states as a requirement, and a bare `Name` is the own name of the resource that operation
/// addresses — which is what the operation's name says it is. The SURFACE decides where Glue
/// words one check two ways, which is why the function surface's own `databaseName` is asked
/// before the catalog's.
fn name_refusal_message(operation: &str, path: &str) -> Option<&'static str> {
    match path {
        // The USER-DEFINED FUNCTION surface addresses a function by the PATH its database and
        // its own name spell, so the database a function lives in is refused there as a value
        // the catalog will not take rather than as a requirement — Glue words this one refusal
        // per surface, as the sentences above already show.
        "databaseName" if operation.ends_with("UserDefinedFunction") => {
            Some(DATABASE_NAME_NULL_OR_EMPTY)
        }
        "databaseName" => Some(DATABASE_NAME_REQUIRED),
        "databaseInput.name" => Some(DATABASE_NAME_NULL_OR_EMPTY),
        "tableInput.name" => Some(TABLE_NAME_NULL_OR_EMPTY),
        // The user-defined function's own name, addressed by the request
        // ([`FUNCTION_NAME_NULL_OR_EMPTY`]) and stated inside the definition a write submits,
        // where an empty one is a component of the function's PATH
        // ([`FUNCTION_PATH_NULL_OR_EMPTY`]).
        "functionName" => Some(FUNCTION_NAME_NULL_OR_EMPTY),
        "functionInput.functionName" => Some(FUNCTION_PATH_NULL_OR_EMPTY),
        "name" if operation.ends_with("Database") => Some(DATABASE_NAME_NULL_OR_EMPTY),
        "name" if operation.ends_with("Table") => Some(TABLE_NAME_NULL_OR_EMPTY),
        _ => None,
    }
}

/// Record the refusal answered above as the operation row the framework sequence would
/// have recorded, so a request refused by the wrapper is not a hole in the telemetry
/// series: the classification of the error the wrapper renders, the same folded handle
/// (this service's signing name and the operation's own name), and the same
/// already-sanitized request metadata.
fn record_input_refusal(
    operation: &'static str,
    ctx: &OperationContext<'_>,
    latency: std::time::Duration,
) {
    record_refusal(
        ctx,
        operation,
        latency,
        INVALID_INPUT_EXCEPTION_STATUS,
        INVALID_INPUT_EXCEPTION,
    );
}

/// The operation row a refusal answered OUTSIDE the generated operation sequence is recorded
/// as, so no such refusal is a hole in the telemetry series: the classification of the error
/// that was rendered (`status` and `code`), the folded handle every row of this service
/// carries (its signing name and the operation's own name), and the already-sanitized request
/// metadata. Everything is gated on a client collecting, exactly as the framework gates it.
///
/// One writer, shared by the two seams of this service that answer such a refusal — the
/// pre-handler wrapper above ([`record_input_refusal`]) and the deserialization layer
/// ([`unreadable_values`]) — so a row one of them records cannot drift from the other's.
pub(crate) fn record_refusal(
    ctx: &OperationContext<'_>,
    operation: &str,
    latency: std::time::Duration,
    status: u16,
    code: &str,
) {
    if !emulator_telemetry::recording_active() {
        return;
    }
    let handle =
        emulator_telemetry::OperationHandle::folded(ctx.identity().signing_name_static(), operation);
    emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(emulator_telemetry::OperationFailure::classify(status, code)),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}
