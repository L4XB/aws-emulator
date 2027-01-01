// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-mgn-applicationmigrationservice` service: how it claims requests and how it words the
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
//!   correctly, or serve one through a front that answers ahead of the generated
//!   walk. THIS SERVICE USES IT: every operation that takes a pre-walk decision is
//!   served through [`before_the_walk`], which authorizes the account a request
//!   names before the body is validated, answers a query-string parameter outside
//!   its `@range` in the modelled `ValidationException`, and serves a request past
//!   the one modelled requirement this service does not apply.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. THIS SERVICE REWORDS IT: a request body whose member
//!   violates a modelled VALUE constraint is MGN's front-end `BadRequestException`,
//!   not the modelled `ValidationException`. See the inline note on that method.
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
//! ## How a failure names its error shape
//!
//! In two forms, which [`wire`] states: the bare shape NAME in the `x-amzn-errortype`
//! header a `restJson1` client resolves the shape from, and the fully qualified shape id in
//! the body's `__type`. [`ServerProtocol::serialize_error`] below is where both are stated,
//! that being the one place every modelled failure of this service passes through.
//!
//! ## How an answer that carries no content is framed
//!
//! The operations whose success carries no entity — the two tag mutations, whose output is
//! `smithy.api#Unit`, and the deletes, whose output structure declares no members —
//! conclude with `204 No Content`. The recorded AWS answers for those STATE the length
//! such a message has, `content-length: 0`, rather than leaving the framing header off, so
//! a client that closes the message out on an explicit zero length (or an intermediary that
//! re-frames it) reads the same message end the origin wrote.
//!
//! [`Service::override_protocol`] below therefore serves a protocol that is the model's own
//! in every respect except one: a `204` this service answers carries no body, whatever a
//! serializer rendered for it, and states `content-length: 0`. A response that carries
//! content is left exactly as the model's protocol rendered it. It is done there, at the
//! one place every modelled response of this service passes through, rather than per
//! operation.
//!
//! CAVEAT: a client reached over HTTP/1.1 does not see the header, because the HTTP writer
//! the vendored transport uses removes `content-length` from a `204` (RFC 9110 §15.3.5
//! forbids a body there) — that writer is below anything this crate decides. What this
//! service states is what the in-process front door (the inter-service callback path and
//! the SDK connector, both of which serve `dispatch`'s response unchanged) delivers, and is
//! pinned by `tests/all/empty_output_success_status.rs`.
//!
//! ## How an instant is carried
//!
//! Every `Timestamp` member of this model targets `smithy.api#Timestamp` with no
//! `@timestampFormat` (`smithy_query(query="shape",shape="Timestamp")`), so the model's own
//! `restJson1` writes each one as the epoch-seconds NUMBER that protocol defaults to — which
//! is what this service answers, through the protocol below, unchanged. What the service
//! decides is the GRANULARITY of that number: `crate::state::to_date_time`, the one
//! conversion every reported instant passes through, carries the millisecond the instant
//! fell in and nothing finer. `tests/all/network_migration_pipeline_progress.rs` pins the
//! wire form.

/// Whether IAM lets a request perform the action it asks for: the authorization step every
/// operation whose model declares `AccessDeniedException` runs ahead of this service's own
/// state, so an identity the account's policies do not grant the action to is refused
/// before the account-initialization gate and before every quota.
pub mod authorization;

/// The decisions this service takes about a request before the framework's own
/// deserialize -> validate -> handle -> serialize walk runs, and the front that takes them.
/// See that module's own docs.
mod before_the_walk;

/// The one modelled requirement this service does not apply on the wire: the narrower half of
/// the expression declared on `Cidr`. See that module's own docs.
mod unapplied_cidr_patterns;

/// How a failure of this service names its error SHAPE: the bare name in the error-type
/// header a `restJson1` client resolves the shape from, and the fully qualified shape id in
/// the body's `__type`. See that module's own docs.
mod wire;

/// How a request PARAMETER outside the range the model declares for it is refused: the
/// service's own modelled `ValidationException`, which the framework's refusal renderer
/// cannot carry. See that module's own docs.
mod ranged_query_parameters;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};
use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The error code MGN's REST front end answers a request body that fails the model's
/// member value constraints with.
///
/// `BadRequestException` is NOT a shape in this service's model
/// (`smithy_query(query="shape",shape="BadRequestException")` finds nothing): it is the
/// code the REST front end in front of every MGN operation emits for a body that fails
/// model validation, before any operation's own modelled errors are reachable. It is
/// discriminating — a client branches on it to tell "this request is malformed" from the
/// modelled 400s an operation raises itself (`ValidationException` for a rule the handler
/// checks, `UninitializedAccountException` for account state) — so the refusal the
/// framework makes ahead of the handler must carry it rather than `ValidationException`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The message that front end states a body-validation failure with.
///
/// The front end validates the body against the model and reports no member path and no
/// submitted value, so the sentence is a constant rather than a rendering of the
/// violations: a caller is told the body is invalid, not which member failed. (The
/// requirement this pins is the 400 status and the `BadRequestException` code; this
/// wording is the one the recordings carry.)
const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// Whether `violation` is a VALUE that failed a constraint the model declares on its
/// member, as opposed to a member that was absent altogether.
///
/// Those are two different refusals: a value outside `@length` / `@pattern` / `@range` /
/// an enum's value set / `@uniqueItems` is a body the front end's model validation
/// rejects, whereas an absent `@required` member keeps the framework's modelled
/// `ValidationException` wording — nothing recorded says MGN answers absence with the
/// front-end code, so it is left alone.
///
/// [`ViolationKind`] is `#[non_exhaustive]`, so a class added upstream answers `false`
/// and keeps the framework's wording rather than being swept into the front-end code.
fn is_value_constraint(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_)
            | ViolationKind::MaxLength(_)
            | ViolationKind::MinValue(_)
            | ViolationKind::MaxValue(_)
            | ViolationKind::Pattern(_)
            | ViolationKind::EnumValue(_)
            | ViolationKind::UniqueItems
    )
}

/// The `com-amazonaws-mgn-applicationmigrationservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The front that takes this service's pre-walk decisions, one per operation that takes
    /// any of them — see [`before_the_walk`].
    front: std::collections::HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            front: front(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// One [`before_the_walk::BeforeTheWalk`] per operation that takes a pre-walk decision, keyed
/// by the operation's own `Operation::NAME` — the key the router resolves a request to, read
/// off the operation rather than spelled out, so an operation cannot be registered under a
/// key the router will not resolve.
///
/// Which operations are listed follows from the decisions themselves
/// ([`before_the_walk`] states each):
///
/// * every operation whose input declares the `accountID` member — the account a call acts on
///   is what the authorization decision is about, so the decision stands in front of each of
///   them. `ListImportErrors` and `ListManagedAccounts` are NOT among them: the `accountID`
///   their shapes carry is a member of what they REPORT, not of what they take
///   (`smithy_query(query="operation",operation="ListManagedAccounts,ListImportErrors")`);
/// * `DescribeVcenterClients`, the only operation whose model binds a `@range` member to the
///   query string (see `ranged_query_parameters::is_ranged_query_member`);
/// * `CreateNetworkMigrationDefinition` and `UpdateNetworkMigrationDefinition`, the only two
///   whose input can carry a member targeting `Cidr` — through a target network or a CIDR
///   mapping — and so the only two that can be asked to serve a request past the one
///   requirement this service does not apply.
fn front(
    engine: &Arc<::engine::InMemoryEngine>,
) -> std::collections::HashMap<&'static str, Box<dyn ErasedOperation>> {
    // The one engine every crate that mounts this service names, spelled once so the
    // operation lists below read as they did when this constructor was generic.
    type Eng = ::engine::InMemoryEngine;
    let mut front: std::collections::HashMap<&'static str, Box<dyn ErasedOperation>> =
        std::collections::HashMap::new();
    macro_rules! stand_in_front_of {
        ($($op:ty),+ $(,)?) => {
            $(
                front.insert(
                    <$op as smithy_server_runtime::Operation>::NAME,
                    Box::new(before_the_walk::BeforeTheWalk::<$op, Eng>::new(
                        Arc::clone(engine),
                        None,
                    )) as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    // The same, for an operation that can also be asked to serve a request PAST the walk: it
    // carries one instance of itself for that, built from the same shared engine, so the
    // request is served by the operation's own handler over the one shared store.
    macro_rules! stand_in_front_of_serving_past_the_walk {
        ($($op:ty),+ $(,)?) => {
            $(
                front.insert(
                    <$op as smithy_server_runtime::Operation>::NAME,
                    Box::new(before_the_walk::BeforeTheWalk::<$op, Eng>::new(
                        Arc::clone(engine),
                        Some(Box::new(before_the_walk::ServedPastTheWalk(
                            <$op>::new(Arc::clone(engine)),
                        ))),
                    )) as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    stand_in_front_of_serving_past_the_walk![
        crate::ops::create_network_migration_definition::CreateNetworkMigrationDefinition<Eng>,
        crate::ops::update_network_migration_definition::UpdateNetworkMigrationDefinition<Eng>,
    ];
    stand_in_front_of![
        crate::ops::archive_application::ArchiveApplication<Eng>,
        crate::ops::archive_wave::ArchiveWave<Eng>,
        crate::ops::associate_applications::AssociateApplications<Eng>,
        crate::ops::associate_source_servers::AssociateSourceServers<Eng>,
        crate::ops::change_server_life_cycle_state::ChangeServerLifeCycleState<Eng>,
        crate::ops::create_application::CreateApplication<Eng>,
        crate::ops::create_remote_source_action::CreateRemoteSourceAction<Eng>,
        crate::ops::create_wave::CreateWave<Eng>,
        crate::ops::delete_application::DeleteApplication<Eng>,
        crate::ops::delete_job::DeleteJob<Eng>,
        crate::ops::delete_remote_source_action::DeleteRemoteSourceAction<Eng>,
        crate::ops::delete_source_server::DeleteSourceServer<Eng>,
        crate::ops::delete_wave::DeleteWave<Eng>,
        crate::ops::describe_job_log_items::DescribeJobLogItems<Eng>,
        crate::ops::describe_jobs::DescribeJobs<Eng>,
        crate::ops::describe_source_servers::DescribeSourceServers<Eng>,
        crate::ops::describe_vcenter_clients::DescribeVcenterClients<Eng>,
        crate::ops::disassociate_applications::DisassociateApplications<Eng>,
        crate::ops::disassociate_source_servers::DisassociateSourceServers<Eng>,
        crate::ops::disconnect_from_service::DisconnectFromService<Eng>,
        crate::ops::finalize_cutover::FinalizeCutover<Eng>,
        crate::ops::get_launch_configuration::GetLaunchConfiguration<Eng>,
        crate::ops::get_launch_configuration_defaults::GetLaunchConfigurationDefaults<Eng>,
        crate::ops::get_replication_configuration::GetReplicationConfiguration<Eng>,
        crate::ops::list_applications::ListApplications<Eng>,
        crate::ops::list_remote_source_action_invocation_results::ListRemoteSourceActionInvocationResults<Eng>,
        crate::ops::list_remote_source_action_invocations::ListRemoteSourceActionInvocations<Eng>,
        crate::ops::list_remote_source_action_jobs::ListRemoteSourceActionJobs<Eng>,
        crate::ops::list_remote_source_actions::ListRemoteSourceActions<Eng>,
        crate::ops::list_source_server_actions::ListSourceServerActions<Eng>,
        crate::ops::list_waves::ListWaves<Eng>,
        crate::ops::mark_as_archived::MarkAsArchived<Eng>,
        crate::ops::pause_replication::PauseReplication<Eng>,
        crate::ops::put_source_server_action::PutSourceServerAction<Eng>,
        crate::ops::remove_source_server_action::RemoveSourceServerAction<Eng>,
        crate::ops::resume_replication::ResumeReplication<Eng>,
        crate::ops::retry_data_replication::RetryDataReplication<Eng>,
        crate::ops::start_cutover::StartCutover<Eng>,
        crate::ops::start_remote_source_action_job::StartRemoteSourceActionJob<Eng>,
        crate::ops::start_replication::StartReplication<Eng>,
        crate::ops::start_test::StartTest<Eng>,
        crate::ops::stop_replication::StopReplication<Eng>,
        crate::ops::terminate_target_instances::TerminateTargetInstances<Eng>,
        crate::ops::unarchive_application::UnarchiveApplication<Eng>,
        crate::ops::unarchive_wave::UnarchiveWave<Eng>,
        crate::ops::update_application::UpdateApplication<Eng>,
        crate::ops::update_launch_configuration::UpdateLaunchConfiguration<Eng>,
        crate::ops::update_launch_configuration_defaults::UpdateLaunchConfigurationDefaults<Eng>,
        crate::ops::update_remote_source_action::UpdateRemoteSourceAction<Eng>,
        crate::ops::update_replication_configuration::UpdateReplicationConfiguration<Eng>,
        crate::ops::update_source_server::UpdateSourceServer<Eng>,
        crate::ops::update_source_server_replication_type::UpdateSourceServerReplicationType<Eng>,
        crate::ops::update_wave::UpdateWave<Eng>,
    ];
    front
}

/// The status whose answer carries NO content, whatever a renderer wrote for it, and the
/// length such an answer states. See the module docs.
const NO_CONTENT_STATUS: u16 = 204;
const NO_CONTENT_LENGTH: &str = "0";

/// How an answer that carries no content is framed: with no body at all, and stating the
/// length it does have. See the module docs.
///
/// A response that carries content is untouched — it keeps the body the protocol rendered
/// and the framing that body already has — so this cannot reframe a modelled output or an
/// error envelope. The insert is FALLIBLE and ignored on failure: a decimal length is
/// always a valid header value, so it cannot fail today, and if it ever did the answer
/// would go out unframed rather than as a transport failure.
fn frame_empty_answer(response: &mut RtResponse) {
    if response.status().as_u16() != NO_CONTENT_STATUS {
        return;
    }
    // The empty JSON object a serializer renders for an output structure that declares no
    // members goes no further: this status has no content to carry it.
    *response.body_mut() = aws_smithy_types::body::SdkBody::empty();
    let _ = response
        .headers_mut()
        .try_insert("content-length", NO_CONTENT_LENGTH);
}

/// The protocol this service answers modelled requests in: the model's own, with the one
/// framing correction the module docs state.
///
/// Implemented on the service itself because the model-derived protocol it delegates to is
/// owned by the generated entry and reached by reference (`self.entry.protocol()`), and
/// [`Service::override_protocol`] hands back a borrow of `&self` — so there is one protocol
/// instance, the generated one, and no second routing table to drift from the model.
impl<Eng: Send + Sync + 'static> ServerProtocol for EmulatedService<Eng> {
    type Request = RtRequest;
    type Response = RtResponse;

    fn protocol_id(&self) -> &aws_smithy_schema::ShapeId {
        self.entry.protocol().protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a RtRequest) -> Result<&'a str, ProtocolError> {
        self.entry.protocol().routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a RtRequest,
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
    ) -> Result<RtResponse, ProtocolError> {
        let mut response = self.entry.protocol().serialize_output(
            output,
            output_schema,
            operation_name,
            success_status,
        )?;
        // The status and every other header are the protocol's: only an answer that
        // carries no content is emptied of the body rendered for it and framed.
        frame_empty_answer(&mut response);
        Ok(response)
    }

    fn serialize_error(
        &self,
        error: &dyn aws_smithy_schema::serde::SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        // The envelope is the model's protocol's own; what this service states is the FORM
        // each of the two places a failure names its error shape in carries — the fully
        // qualified shape id in the body, the bare shape name in the header (see [`wire`]).
        let rendered = wire::error_shape_id(error_schema, error_code);
        let mut response = self
            .entry
            .protocol()
            .serialize_error(error, error_schema, &rendered, http_status)?;
        wire::state_the_bare_shape_in_the_header(&mut response, &rendered);
        // Every modelled failure of this service answers a 4xx or 5xx carrying its error
        // envelope, so nothing on this path is emptied; the call is made on both paths
        // rather than leaving one of them framed differently from the other.
        frame_empty_answer(&mut response);
        Ok(response)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn aws_smithy_schema::serde::SerializableStruct,
        event_schema: &Schema,
    ) -> Result<RtResponse, ProtocolError> {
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
        // An operation that takes a decision ahead of the framework's own walk is served
        // through its front ([`before_the_walk`]): the account a request names is authorized
        // before the body is validated, a query-string parameter outside its range is refused
        // in this service's own `ValidationException`, and a request broken only by the one
        // requirement this service does not apply is served past the walk. Every other
        // request, and every request the front finds nothing to answer, resolves through the
        // generated routing table unchanged.
        let routing_key = self.routing_key(req).ok()?;
        self.front
            .get(routing_key)
            .map(::std::convert::AsRef::as_ref)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Every MGN operation sits behind a REST front end that validates the request
        // body against the model before the operation is reached: a member whose value
        // violates a modelled constraint — at any depth, in any operation — is refused
        // there with HTTP 400 and the code `BAD_REQUEST_EXCEPTION`, which is not one of
        // the operation's modelled errors. Both the code and the message are replaced
        // together, because that code is what a client branches on to separate a
        // malformed body from the modelled 400s a handler raises; the status (400)
        // belongs to the protocol and is the same either way.
        //
        // Everything else keeps the framework's wording: an absent `@required` member
        // (see [`is_value_constraint`]) and an authentication refusal, which is not an
        // input-constraint failure at all.
        //
        // A value carried in the QUERY STRING is not body validation and does not reach
        // here, and neither does a request whose `accountID` names no account this service
        // can resolve: [`before_the_walk`] answers both ahead of the walk — the first in the
        // modelled `ValidationException` this renderer cannot carry, the second in the 403
        // denial whose status it cannot state.
        match refusal {
            Refusal::Invalid(violations)
                if !violations.is_empty() && violations.iter().all(is_value_constraint) =>
            {
                Some(Refused {
                    code: BAD_REQUEST_EXCEPTION.to_string(),
                    message: INVALID_REQUEST_BODY.to_string(),
                })
            }
            _ => None,
        }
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own protocol, with the one framing correction the module docs
        // state: an answer that carries no content carries no body and states
        // `content-length: 0`, instead of leaving the framing header off. Everything
        // else — the routing key, the deserializer, every response that carries
        // content — is the generated entry's protocol, delegated to unchanged.
        Some(self)
    }
}
