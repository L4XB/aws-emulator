// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-bedrockagentcore-amazonbedrockagentcore` service: how it claims requests and how it words the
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
//!
//! A sixth seam, `override_protocol`, is one this service DOES take: a timestamp member
//! this model declares `@timestampFormat("date-time")` on is an RFC 3339 string on this
//! wire rather than the epoch-seconds number the protocol defaults to, which the shared
//! correction supplies for the members [`date_time_members`] names.

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;

use crate::ops::create_event::CreateEvent;
use crate::ops::get_browser_session::GetBrowserSession;
use crate::ops::get_code_interpreter_session::GetCodeInterpreterSession;
use crate::ops::invoke_agent_runtime::InvokeAgentRuntime;
use crate::ops::invoke_agent_runtime_command::InvokeAgentRuntimeCommand;
use crate::ops::invoke_browser::InvokeBrowser;
use crate::ops::invoke_code_interpreter::InvokeCodeInterpreter;
use crate::ops::ingest_data::IngestData;
use crate::ops::invoke_harness::InvokeHarness;
use service_common::event_stream::EventStreamRoute;
use service_common::front_door;

/// The WORDS this service states a boundary refusal with — its own concern, kept out of
/// the seams below. `pub(crate)` because a handler that applies a constraint the request
/// boundary cannot report states it with the same words.
pub(crate) mod validation;

/// The request-DESERIALIZATION layer this service puts in FRONT of that wording: a body value
/// the modelled member it is bound to cannot be read from never became an input at all, so it
/// is refused as a coercion failure rather than as a constraint violation.
mod unreadable_values;

/// The modelled constraints that boundary cannot reach — a map's KEY, and a leaf inside a
/// map entry's VALUE — which the handlers whose input declares such a map apply themselves.
pub(crate) mod map_entry_constraints;

/// The constraint set a refusal states at a COLLECTION member when one of its ELEMENTS broke
/// a constraint: the element shape's whole declared set, read off this service's own model.
pub(crate) mod element_constraint_sets;

/// The bounds a memory-plane payload is held to that the request boundary does not apply: the
/// constraints a UNION's members declare, and the size one request may carry.
pub(crate) mod payload_bounds;

/// How LARGE a request the memory WRITE surface accepts, judged from the request itself
/// before anything reads it.
pub(crate) mod memory_write_size;

/// How LARGE a TOOL-INVOCATION request this endpoint reads at all, judged the same way and for
/// the same reason. Public because the figure it states is the endpoint's own published cap.
pub mod tool_invocation_size;

/// The ONE address of this service no modelled operation describes: the page a USER authorizes
/// an OAuth2 resource-token flow at, which `GetResourceOauth2Token` hands out in
/// `authorizationUrl`.
pub(crate) mod resource_token_auth_consent;

/// The one decision the identities CREDENTIAL surface takes ahead of the request walk: a call
/// that names no credential provider to speak for is refused as unauthorized, which no handler
/// of that surface could answer because the walk judges the member first.
pub(crate) mod resource_credential_provider_name;

/// How a request that does not name exactly one `BrowserAction` is refused: a union's ARITY is
/// decided while the request is read, so no handler of `InvokeBrowser` could state that rule.
pub(crate) mod browser_action_union;

/// The one modelled requirement this service does NOT apply to a request: the declared length of
/// a member carrying one of the HTTP exchange's own media types.
pub(crate) mod media_type_length;

/// Which timestamp members of this model declare the `date-time` form, which the shared
/// correction at [`Service::override_protocol`] is applied over. Public because the member
/// ids it names are a transcription of this model, which
/// `tests/all/date_time_wire_form.rs` re-derives from the shipped model file.
pub mod date_time_members;

/// The host-style endpoint this service is addressed by:
/// `bedrock-agentcore.<region>.amazonaws.com`.
///
/// Source: `smithy_query(query="service_info", model_path="services/\
/// service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/\
/// com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")` — `awsService.
/// endpointPrefix` is `bedrock-agentcore`, which here equals `sigv4Name`. Stated
/// anyway, and beside the claim it feeds, so the claim does not silently change meaning
/// if either name ever does.
///
/// `pub(crate)` because it is also what an address this service REPORTS for one of its
/// own resources is composed on (`crate::state::reported_endpoint_host`): the endpoint a
/// caller addresses this service at for a region and the endpoint a resource of that
/// region is reported on are the same endpoint.
pub(crate) const ENDPOINT_PREFIX: &str = "bedrock-agentcore";

/// The segments of `InvokeCodeInterpreter`'s modelled URI,
/// `/code-interpreters/{codeInterpreterIdentifier}/tools/invoke` (source:
/// `smithy_query(query="operation", operation="InvokeCodeInterpreter")`), stated beside
/// the one seam that reads them off a request line — the routing seam below, which runs
/// before any input is deserialized.
const CODE_INTERPRETERS_SEGMENT: &str = "code-interpreters";
/// See [`CODE_INTERPRETERS_SEGMENT`].
const TOOLS_SEGMENT: &str = "tools";
/// See [`CODE_INTERPRETERS_SEGMENT`].
const INVOKE_SEGMENT: &str = "invoke";

/// The segments of `InvokeHarness`'s modelled URI, `/harnesses/invoke` (source:
/// `smithy_query(query="operation", operation="InvokeHarness")`) — a URI with no label at
/// all, so the routing seam below matches both its segments literally. The harness the
/// invocation addresses travels as the `harnessArn` query parameter, which the input
/// deserializer reads.
const HARNESSES_SEGMENT: &str = "harnesses";

/// The first segment of `GetBrowserSession`'s modelled URI,
/// `/browsers/{browserIdentifier}/sessions/get` (source: `smithy_query(query="operation",
/// operation="GetBrowserSession")`), read by the same seam.
const BROWSERS_SEGMENT: &str = "browsers";
/// The segments of `InvokeAgentRuntimeCommand`'s modelled URI,
/// `/runtimes/{agentRuntimeArn}/commands` (source: `smithy_query(query="operation",
/// operation="InvokeAgentRuntimeCommand")`), whose runtime ARN is a label so the match is on
/// the method and on the segments around it.
const RUNTIMES_SEGMENT: &str = "runtimes";
/// See [`RUNTIMES_SEGMENT`].
const COMMANDS_SEGMENT: &str = "commands";
/// The last segment of `InvokeAgentRuntime`'s modelled URI,
/// `/runtimes/{agentRuntimeArn}/invocations` (source: `smithy_query(query="operation",
/// operation="InvokeAgentRuntime")`), read by the same seam: its runtime ARN is a label too, so
/// the match is on the method and on the segments around it.
const INVOCATIONS_SEGMENT: &str = "invocations";

/// The two trailing segments both SESSION READS share:
/// `/{family}/{identifier}/sessions/get` — `GetBrowserSession` and
/// `GetCodeInterpreterSession` (source: `smithy_query(query="operation",
/// operation="GetBrowserSession")` and the same for `GetCodeInterpreterSession`).
const SESSIONS_SEGMENT: &str = "sessions";
/// See [`SESSIONS_SEGMENT`].
const GET_SEGMENT: &str = "get";

/// Which of the two SESSION READS a request addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionRead {
    Browser,
    CodeInterpreter,
}

/// Which of the two session reads `path` addresses, by the URI its model binds, or `None`
/// for a path that addresses neither.
///
/// Read off the request LINE alone, deliberately. The session each read reports is named by
/// a `@required` `@httpQuery` member, and the framework's REST route matcher drops a route
/// whose required query bindings the request does not carry — the disambiguation an
/// overloaded (S3-class) route needs. This service overloads no route: no two operations of
/// its model bind one method and URI, so a read that names no session still addresses
/// exactly this operation. Naming it from the method and the URI is what lets the request
/// walk refuse the absent member as the modelled `ValidationException` it is, instead of
/// leaving the request bound to no operation — and so to no service — at all.
fn addressed_session_read(path: &str) -> Option<SessionRead> {
    let reads_a_session = service_common::nth_path_segment(path, 2) == Some(SESSIONS_SEGMENT)
        && service_common::nth_path_segment(path, 3) == Some(GET_SEGMENT)
        && service_common::nth_path_segment(path, 4).is_none();
    if !reads_a_session {
        return None;
    }
    match service_common::nth_path_segment(path, 0)? {
        BROWSERS_SEGMENT => Some(SessionRead::Browser),
        CODE_INTERPRETERS_SEGMENT => Some(SessionRead::CodeInterpreter),
        _ => None,
    }
}

/// The `com-amazonaws-bedrockagentcore-amazonbedrockagentcore` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
///
/// Besides the generated entry it holds this service's three event-stream operations,
/// `InvokeCodeInterpreter`, `InvokeHarness` and `InvokeAgentRuntimeCommand`. None is in the
/// entry's routing table in a servable form: the generated `ErasedOperation` shim of an
/// operation whose output is a `@streaming` union declines the request (it cannot drive
/// `serialize_as_event_stream<P>` through an object-safe `run`), so each is held here
/// behind an [`EventStreamRoute`] and routed by [`EmulatedService::override_operation`] —
/// which the router consults FIRST, before the generated table.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The tool invocation, served behind this endpoint's own content-length cap for that
    /// route: a body past [`tool_invocation_size::MAX_TOOL_INVOCATION_BYTES`] is refused with
    /// the 413 naming that limit before any tool runs, which is read from the request and so
    /// cannot be judged by the handler.
    invoke_code_interpreter:
        front_door::ContentLengthCapped<EventStreamRoute<InvokeCodeInterpreter<Eng>>>,
    invoke_harness: EventStreamRoute<InvokeHarness<Eng>>,
    invoke_agent_runtime_command: EventStreamRoute<InvokeAgentRuntimeCommand<Eng>>,
    /// The agent INVOCATION, held here as well as in the entry's table because it is served in
    /// front of the framework's constraint walk: a media type outside the length its member
    /// declares is admitted, which that walk — which runs before any handler — would refuse.
    /// See [`media_type_length`].
    invoke_agent_runtime: media_type_length::WhateverTheMediaTypesLength<InvokeAgentRuntime<Eng>>,
    /// The two session reads, held here as well as in the entry's table because the route
    /// matcher cannot name them for a request that carries no `sessionId`
    /// ([`addressed_session_read`]).
    get_browser_session: GetBrowserSession<Eng>,
    get_code_interpreter_session: GetCodeInterpreterSession<Eng>,
    /// The address a user authorizes a resource-token flow at, which no modelled operation
    /// describes; see [`resource_token_auth_consent`].
    resource_token_auth_consent: resource_token_auth_consent::ResourceTokenAuthConsent<Eng>,
    /// The refusal the identities credential surface answers a call that names no credential
    /// provider with; see [`resource_credential_provider_name`].
    credential_provider_name_required:
        resource_credential_provider_name::CredentialProviderNameRequired,
    /// The two memory WRITES, held here as well as in the entry's table because each is
    /// served behind this endpoint's request-size stages, which are read from the request and
    /// so cannot be applied by a handler; see [`memory_write_size`]. The endpoint's own
    /// content-length cap is the tree's shared wrapper, stating the verdict the way this
    /// endpoint's recordings state it.
    create_event: front_door::ContentLengthCapped<CreateEvent<Eng>>,
    ingest_data: front_door::ContentLengthCapped<
        memory_write_size::SubmissionCapped<IngestData<Eng>>,
    >,
    /// The front that refuses an action naming other than exactly one `BrowserAction` member;
    /// see [`browser_action_union`]. It stands in FRONT of the generated `InvokeBrowser` and
    /// delegates every request it states nothing about to it.
    invoke_browser_action: browser_action_union::BrowserActionUnion<InvokeBrowser<Eng>>,
    /// This service's wire codec, built ONCE here because [`Service::override_protocol`]
    /// hands back a borrow of it: the model's own `restJson1`, with the `date-time` form
    /// supplied for the timestamp members this model declares it on
    /// ([`date_time_members`]).
    protocol: ::service_common::date_time_json::DateTimeRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let entry = crate::ServiceDefinition::new(Arc::clone(&engine));
        let invoke_browser_action = browser_action_union::BrowserActionUnion::serving(&entry);
        Self {
            entry,
            invoke_code_interpreter: front_door::ContentLengthCapped::new(
                EventStreamRoute(InvokeCodeInterpreter::new(Arc::clone(&engine))),
                tool_invocation_size::MAX_TOOL_INVOCATION_BYTES,
            ),
            invoke_harness: EventStreamRoute(InvokeHarness::new(Arc::clone(&engine))),
            invoke_agent_runtime_command: EventStreamRoute(InvokeAgentRuntimeCommand::new(
                Arc::clone(&engine),
            )),
            invoke_agent_runtime: media_type_length::WhateverTheMediaTypesLength::new(
                InvokeAgentRuntime::new(Arc::clone(&engine)),
            ),
            get_browser_session: GetBrowserSession::new(Arc::clone(&engine)),
            get_code_interpreter_session: GetCodeInterpreterSession::new(Arc::clone(&engine)),
            resource_token_auth_consent:
                resource_token_auth_consent::ResourceTokenAuthConsent::new(Arc::clone(&engine)),
            credential_provider_name_required:
                resource_credential_provider_name::CredentialProviderNameRequired,
            create_event: front_door::ContentLengthCapped::stating_nothing(
                CreateEvent::new(Arc::clone(&engine)),
                memory_write_size::MAX_REQUEST_BYTES,
            ),
            // A SUBMISSION of content for long-term extraction is bounded as a whole, which
            // an event is not; see [`memory_write_size`].
            ingest_data: front_door::ContentLengthCapped::stating_nothing(
                memory_write_size::SubmissionCapped::new(
                    IngestData::new(Arc::clone(&engine)),
                    payload_bounds::MAX_PAYLOAD_BYTES,
                    memory_write_size::SUBMITTED_PAYLOAD_MEMBER,
                ),
                memory_write_size::MAX_REQUEST_BYTES,
            ),
            invoke_browser_action,
            protocol: ::service_common::date_time_json::DateTimeRestJson::for_members(
                date_time_members::DATE_TIME_MEMBERS,
            ),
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
        // This service signs as `bedrock-agentcore` — a signing name it SHARES with the
        // AgentCore CONTROL plane
        // (`services/…-bedrockagentcorecontrol-amazonbedrockagentcorecontrol`), whose
        // endpoint is `bedrock-agentcore-control` while this one's is
        // `bedrock-agentcore`. The router resolves a request's routing key from its SigV4
        // credential scope first, so BOTH services see the key `bedrock-agentcore`:
        // claiming on the signing name alone makes each claim the other's traffic, and
        // the router — which refuses rather than guesses — answers `500 AmbiguousService`
        // for every AgentCore request, a code no AWS model carries.
        //
        // Nor can a path segment separate them: the two models publish the SAME first
        // segment for nine resource families (`/memories/…`, `/runtimes/…`,
        // `/browsers/…`, `/code-interpreters/…`, `/identities/…`,
        // `/capacity-providers/…`, `/harnesses/…`, `/payments/…`,
        // `/browser-profiles/…`), and they collide at deeper indexes too.
        //
        // What separates them is what AWS itself dispatches on: the endpoint host, then
        // the `restJson1` route. So this service claims a request whose routing key names
        // THIS endpoint and whose method + URI its OWN model binds a route for, by the
        // one rule `service-common` states for every service under a shared signing name.
        // The two models bind no identical method + URI pattern, so exactly one of them
        // claims every AgentCore request.
        //
        // Beside that rule stands the ONE route the framework's matcher cannot name from a
        // request alone: a session read whose `@required` `@httpQuery` `sessionId` the
        // request does not carry ([`addressed_session_read`]). Its method and URI are this
        // service's, so this service claims it and refuses the absent member, rather than
        // letting a request this model does bind be answered as an unknown service.
        if service_common::routes_to_any(
            parts,
            &[self.entry.identity().signing_name(), ENDPOINT_PREFIX],
        ) && parts.method == http::Method::GET
            && addressed_session_read(parts.uri.path()).is_some()
        {
            return true;
        }
        // And beside both, the ONE address of this service no modelled operation describes:
        // the page a USER authorizes an OAuth2 resource-token flow at, which this service
        // itself published in `authorizationUrl` and which neither model binds a route for. It
        // is opened by whatever browser, probe or test holds it, so a request to it that
        // carries no credential at all is claimed here too — the router's authentication
        // refuses it, rather than answering as an unknown service for a URL this service
        // handed out. See [`resource_token_auth_consent`].
        if resource_token_auth_consent::claimed(
            parts,
            &[self.entry.identity().signing_name(), ENDPOINT_PREFIX],
        ) {
            return true;
        }
        service_common::claims_modeled_route(
            parts,
            &[self.entry.identity().signing_name(), ENDPOINT_PREFIX],
            self.definition(),
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // DESERIALIZATION precedes everything else this seam decides: a body value the
        // modelled member it is bound to cannot be read from never becomes an input, so no
        // constraint of it was reached and no handler could run. Asked for every modelled
        // operation, because the rule belongs to the protocol rather than to one of them; a
        // request it has nothing to say about falls through to the routes below exactly as
        // before ([`unreadable_values`]).
        if unreadable_values::refuses(self.definition(), req) {
            return Some(&unreadable_values::UNREADABLE_VALUES as &dyn ErasedOperation);
        }
        // The three event-stream operations the generated routing table cannot serve: each
        // output member targets a `@streaming` union, so the generated shim declines the
        // request and this seam — which the router consults FIRST — hands it to the
        // hand-authored operation instead.
        //
        // Each is routed by the method and the URI the model binds it to: `POST
        // /code-interpreters/{codeInterpreterIdentifier}/tools/invoke`, whose identifier is
        // a label so the match is on the method and on the two segments after it, `POST
        // /harnesses/invoke`, which carries no label at all, and `POST
        // /runtimes/{agentRuntimeArn}/commands`, whose ARN is a label. Every other request,
        // including this service's other `@streaming` operations, still resolves through the
        // generated table and keeps answering the framework's "modeled but not served"
        // response rather than being half-served here.
        if req.method() != http::Method::POST.as_str() {
            // The address a user authorizes a resource-token flow at: opened with a `GET` (or
            // the `HEAD` that asks only what is there), and named HERE rather than answered
            // from `override_routing_error`, because the router verifies a request against
            // the schemes the NAMED operation declares before running it — so naming it is
            // what puts this surface behind the emulator's own authentication, which the
            // signature in the published address satisfies.
            if resource_token_auth_consent::ResourceTokenAuthConsent::<Eng>::serves(req) {
                return Some(&self.resource_token_auth_consent as &dyn ErasedOperation);
            }
            // The two session reads, which the route matcher cannot name for a request
            // carrying no `sessionId`: named here from the method and the URI, so the
            // request walk refuses the absent `@required` member as the modelled
            // `ValidationException` it is.
            if req.method() == http::Method::GET.as_str() {
                return match addressed_session_read(service_common::request_path(req.uri())) {
                    Some(SessionRead::Browser) => {
                        Some(&self.get_browser_session as &dyn ErasedOperation)
                    }
                    Some(SessionRead::CodeInterpreter) => {
                        Some(&self.get_code_interpreter_session as &dyn ErasedOperation)
                    }
                    None => None,
                };
            }
            return None;
        }
        let path = service_common::request_path(req.uri());
        // The two memory WRITES, served behind this endpoint's request-size stages: how large
        // a request may be is read from the request itself, which a handler — handed its
        // deserialized input — no longer has, so the judgement belongs ahead of dispatch. Only
        // a `POST` reaches here (the method gate above answered every other), so each write is
        // routed for the one method its model binds; the operation behind the wrappers is the
        // one the generated table would have named, so a request inside both stages is served
        // exactly as it would be without this ([`memory_write_size`]).
        if let Some(write) = memory_write_size::addressed_memory_write(path) {
            return Some(match write {
                memory_write_size::MemoryWrite::Event => {
                    &self.create_event as &dyn ErasedOperation
                }
                memory_write_size::MemoryWrite::Ingest => {
                    &self.ingest_data as &dyn ErasedOperation
                }
            });
        }
        // The user's own DECISION at that same address, which is a `POST` because it WRITES
        // the authorization the confirmation of the session then proves.
        if resource_token_auth_consent::ResourceTokenAuthConsent::<Eng>::serves(req) {
            return Some(&self.resource_token_auth_consent as &dyn ErasedOperation);
        }
        // A call of the identities CREDENTIAL surface that names no credential provider to
        // speak for: refused as unauthorized here, ahead of the walk that would otherwise
        // judge the member against the length and pattern its shape declares. Every other
        // request of those three paths resolves through the generated table.
        if resource_credential_provider_name::refuses_for_a_missing_provider_name(req) {
            return Some(&self.credential_provider_name_required as &dyn ErasedOperation);
        }
        let addresses_tool_invocation = service_common::nth_path_segment(path, 0)
            == Some(CODE_INTERPRETERS_SEGMENT)
            && service_common::nth_path_segment(path, 2) == Some(TOOLS_SEGMENT)
            && service_common::nth_path_segment(path, 3) == Some(INVOKE_SEGMENT)
            && service_common::nth_path_segment(path, 4).is_none();
        if addresses_tool_invocation {
            return Some(&self.invoke_code_interpreter as &dyn ErasedOperation);
        }
        let addresses_harness_invocation = service_common::nth_path_segment(path, 0)
            == Some(HARNESSES_SEGMENT)
            && service_common::nth_path_segment(path, 1) == Some(INVOKE_SEGMENT)
            && service_common::nth_path_segment(path, 2).is_none();
        if addresses_harness_invocation {
            return Some(&self.invoke_harness as &dyn ErasedOperation);
        }
        // The browser ACTION: `POST /browsers/{browserIdentifier}/sessions/invoke`, whose
        // identifier is a label so the match is on the method and on the two segments after it.
        // It is served through the front that states the `BrowserAction` arity rule, which
        // delegates to the generated operation for every request it has nothing to state about.
        let addresses_browser_action = service_common::nth_path_segment(path, 0)
            == Some(BROWSERS_SEGMENT)
            && service_common::nth_path_segment(path, 2) == Some(SESSIONS_SEGMENT)
            && service_common::nth_path_segment(path, 3) == Some(INVOKE_SEGMENT)
            && service_common::nth_path_segment(path, 4).is_none();
        if addresses_browser_action {
            return Some(&self.invoke_browser_action as &dyn ErasedOperation);
        }
        // The command invocation of an agent runtime, whose answer is the same kind of
        // `@streaming` union: `POST /runtimes/{agentRuntimeArn}/commands`, whose ARN is a
        // label so the match is on the method and on the segments around it.
        let addresses_runtime_command = service_common::nth_path_segment(path, 0)
            == Some(RUNTIMES_SEGMENT)
            && service_common::nth_path_segment(path, 2) == Some(COMMANDS_SEGMENT)
            && service_common::nth_path_segment(path, 3).is_none();
        if addresses_runtime_command {
            return Some(&self.invoke_agent_runtime_command as &dyn ErasedOperation);
        }
        // The agent INVOCATION of a runtime: `POST /runtimes/{agentRuntimeArn}/invocations`,
        // whose ARN is a label so the match is on the method and on the segments around it. It is
        // routed here rather than through the generated table because it is served in FRONT of
        // the constraint walk, which would refuse a media type outside the length its member
        // declares before any handler ran ([`media_type_length`]); a request that walk has
        // nothing to say about is handed on to the very same operation, so it is served exactly
        // as the generated table would have served it.
        let addresses_runtime_invocation = service_common::nth_path_segment(path, 0)
            == Some(RUNTIMES_SEGMENT)
            && service_common::nth_path_segment(path, 2) == Some(INVOCATIONS_SEGMENT)
            && service_common::nth_path_segment(path, 3).is_none();
        addresses_runtime_invocation.then_some(&self.invoke_agent_runtime as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // This service states a refusal of a value outside a modelled `@pattern`, a
        // modelled `@range` bound or an enumerated type's value set WITHOUT the value
        // that violated it, and keeps the framework's own wording for every other class —
        // the one choice a service makes here, which [`validation`] owns so the sentence
        // and the classes it covers live in one place.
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The codec is the model's own `restJson1` in every respect but one: a timestamp
        // member this model declares `@timestampFormat("date-time")` on is written as an
        // RFC 3339 string rather than as the epoch-seconds number the protocol defaults to,
        // and a date-time string a request carries for one is read back the same way. The
        // vendored codegen attaches no member-level format, so without this the form
        // depended on whether a shape's schema was hand-written — two members of one plane,
        // modelled alike, went out in different forms. Which members those are is
        // [`date_time_members`], a transcription of the model that
        // `tests/all/date_time_wire_form.rs` re-derives from the shipped model file; every
        // other timestamp member of this model declares no format and keeps the protocol's
        // own.
        Some(&self.protocol)
    }
}
