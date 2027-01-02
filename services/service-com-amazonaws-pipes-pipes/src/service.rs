// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-pipes-pipes` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE: the key and the handler stay the generated
//!   table's, but each modelled operation is served through [`FrontDoor`], which is where
//!   a refusal of the request BODY against the modelled input is worded — see "How a
//!   refused pipes request is worded".
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. EDITED HERE for the refusals the resource-tagging layer owns;
//!   see the inline note on that method.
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
//! # How a refused pipes request is worded
//!
//! Three layers answer a refused pipes request, and they do not answer alike.
//!
//! The FRONT DOOR validates the request's JSON BODY against the operation's modelled
//! input before the service sees it, and reports a value outside a modelled constraint as
//! the clause its body-schema validator states for that constraint class, in brackets:
//! `[ECMA 262 regex "<pattern>" does not match input string "<value>"]` for a `@pattern`,
//! `[string "<value>" is too long (length: <n>, maximum allowed: <max>)]` for a `@length`
//! maximum on a string, `[object has too many properties (found <n> but schema requires at
//! most <max>)]` for one on a map, `[numeric instance is lower than the required minimum
//! (minimum: <min>, found: <value>)]` — or its maximum mirror — for a number outside a
//! `@range`, and `[instance value ("<value>") not found in enum (possible values:
//! ["<first>","<second>"])]` for a value outside the set an enumerated member's shape
//! admits, which lists that set as the model declares it. The clause quotes the value the
//! CALLER submitted, which
//! is why the wording happens in [`FrontDoor`], per operation, where the request can be
//! re-read: the `override_refusal` seam is handed the violations alone, and the framework's
//! own violation carries an elided rendering of a long value.
//!
//! A value the request carries OUTSIDE that body — a `@httpLabel` in the URI, a
//! `@httpQuery` parameter — is in no body schema, so the front door has no clause for it
//! and names the member alone (`[tagKeys]`) when the value is EMPTY where the model
//! requires at least one character or element: an empty query value never becomes a
//! parameter at all. Everything else about such a member is the SERVICE's own refusal, with
//! one exception the service validates itself: the pipe NAME a request MINTS, whose
//! `@pattern` is reported
//! as this service's own `ValidationErrorFields` document naming the member as the control
//! plane spells it ([`PIPE_NAME_FIELD`]) — the same document `crate::state` builds for the
//! refusals its handlers state. A name a request RESOLVES is graded nowhere; see "A name
//! this service resolves rather than grades".
//!
//! # Which findings a refusal of SEVERAL values states, and in which order
//!
//! A request can break more than one rule, and the refusal states one clause per finding
//! inside one pair of brackets. Three rules decide which clauses and in what order, all of them
//! recorded behaviour and all of them applied in [`front_door_refusal`]:
//!
//! - a value the body states at one of its TOP-LEVEL members that the request got wrong HIDES
//!   every finding about a value nested inside one of the body's structures ([`nested_value`]),
//!   including the choice a union-valued member is: the refusal states the top-level findings
//!   alone. A request whose values are all nested is reported by every one of their findings;
//! - the findings are stated VALUE BY VALUE, the values in the order of the class each broke
//!   ([`value_order`], the choices first) and the findings about one value in theirs
//!   ([`finding_order`]);
//! - the one finding stated apart from the others about its value is the `@length` MINIMUM a
//!   top-level value is under, which comes after every other clause ([`minimum_stated_last`]).
//!
//! The resource-tagging layer in FRONT of the three ARN-addressed tagging operations owns
//! what a TAG may contain, and refuses a tag whose content breaks a published tag rule with
//! its own code — [`TAG_RULE_REFUSAL_CODE`], which no operation of this model declares,
//! because the layer is not the service. `crate::state::tag_refusal` states the same
//! sentences for the rules the handlers enforce themselves, so one tag rule is worded one
//! way whichever layer catches it. A rule the model states as a `@length` is reported as the
//! request-validation report that layer passes on, as the prose that report is, while a rule
//! the model states nowhere is the documented
//! sentence itself — see `crate::state::ADDED_TAGS_MEMBER` and `crate::state::tag_refusal`
//! for both. What such a report ECHOES is the value of the MEMBER — every tag the request
//! carried, in key order, whichever entry broke the rule ([`submitted_tags`]).
//!
//! # A value its member's expression does not account for
//!
//! A member's `@pattern` is a requirement about the REQUEST, and it is read the way the engine
//! AWS validates with reads it: the expression has to account for the WHOLE value, with a `.`
//! matching every character except a line terminator. So the dot repetition this model writes
//! for a description admits a value only while that value stays on ONE line
//! ([`single_line_values`]), and a description carrying a terminator is refused with the
//! front door's own `@pattern` clause, quoting the expression and the value.
//!
//! The framework's constraint walk reads that same text differently — it compiles the
//! expression and SEARCHES the value with it, and the tree's shared evaluation of an
//! expression compiles a `.` to reach a line terminator too
//! (`service_common::unapplied_patterns`, whose module header states why) — so the requirement
//! the model states for such a member reached no request: a value AWS refuses as invalid input
//! instead travelled into a handler and was stored on a pipe. Every OTHER expression of this
//! model names character classes of its own, and the walk's reading of those is left exactly as
//! it was.
//!
//! It is asked HERE, in [`FrontDoor`], for the reason the clauses above are: the requirement is
//! applied to the REQUEST, against the input schema of the operation the request named, and the
//! `override_refusal` seam is handed the violations alone.
//!
//! # An expression the constraint walk declares and never applies
//!
//! The same requirement goes unapplied one other way, and it is not a different rule: the
//! framework's constraint walk compiles a `@pattern` with an engine that has no LOOK-AROUND, and
//! treats an expression it cannot compile as satisfied. So a member whose modelled expression
//! carries a look-ahead is admitted whatever it holds, wherever that member sits — and this
//! model declares one inside a target's parameters, at a depth no member schema can name.
//!
//! [`outside_an_expression_the_walk_cannot_apply`] closes that gap for every position of the
//! request, by the tree's one statement of the rule
//! (`service_common::unapplied_patterns::unapplied_violations_everywhere`, whose module header
//! states why): the expression is the MODEL's own text, evaluated by a look-around-capable
//! engine and SEARCHED in the value exactly as the boundary searches the expressions it does
//! compile, so nothing about what an expression admits is decided here. The refusal is the same
//! `@pattern` clause every other expression of this model earns, quoting the expression and the
//! submitted value — restored from the request for a `@sensitive` member, as the clause above
//! restores one.
//!
//! # A name this service resolves rather than grades
//!
//! `PipeName` declares a `@length` maximum and a `@pattern`, and the model puts that shape
//! on the `Name` the URI carries for every operation that addresses ONE pipe and on the
//! `NamePrefix` that narrows a listing. Those two are not the same requirement.
//!
//! An operation that MINTS a pipe (`CreatePipe`) is bound by the shape: a name it would have
//! to store has to be one the shape admits, so the control plane grades it and words the
//! refusal itself ([`pipe_name_field`]).
//!
//! An operation that RESOLVES a pipe ([`NAME_ADDRESSED_LOOKUPS`]) is not: the label is handed
//! to the lookup as it arrived, and a name no pipe carries — including one the shape would
//! never have admitted — is reported ABSENT, the `NotFoundException` the handler states. The
//! name is resolved before the request body is graded, so such a name decides the answer
//! whatever else the request carries. The same holds for a LISTING's filter arguments
//! ([`LISTING_FILTER_PATHS`]): each is matched as a literal value against the stored pipes,
//! so one no pipe can match answers an empty page rather than a refusal.
//!
//! The walk that would refuse such a request is model-driven and runs inside the framework's
//! own sequence, so the only layer that can serve past it is this one:
//! `service_common::past_the_walk` is where the two steps live, shared with every other
//! service that has a requirement it does not apply.
//!
//! # How an answer that carries no content is framed
//!
//! An operation whose modelled output declares no member leaves its caller nothing to
//! parse, so it answers the no-content status (see `SUCCESS_STATUS` in
//! `src/ops/tag_resource.rs` and `src/ops/untag_resource.rs` — the only two outputs of this
//! model with no member). Both are a STRUCTURE rather than `smithy.api#Unit`
//! (`smithy_query(query="shape",shape="TagResourceResponse,UntagResourceResponse")`), and
//! the protocol's serializer renders such a structure as the empty JSON object: a body on
//! an answer that has none.
//!
//! [`Service::override_protocol`] below therefore serves a protocol that is the model's own
//! in every respect except one: a no-content answer this service renders carries no body at
//! all and states the length it does have, through
//! `service_common::no_content_responses::without_content`, which owns that framing for
//! every service. An answer that carries content — every reader's, every lifecycle writer's,
//! and every modelled failure's — is left exactly as the model's protocol renders it. It
//! happens at the one place every response of this service passes through rather than per
//! operation.
//!
//! An answer served over HTTP/1.1 reaches the client without that framing header: the HTTP
//! writer the vendored listener is built on drops `content-length` from a status that
//! cannot carry a body, which is below anything this crate decides.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};
use service_common::front_door::binds_to_body;
// The framing of an answer that carries no content, shared with every other service whose
// success is the no-content status. See "How an answer that carries no content is framed".
use service_common::no_content_responses::without_content;
// Serving a request past the framework's constraint walk, for the modelled requirements
// this service does NOT apply on the wire. See "A name this service resolves rather than
// grades".
use service_common::past_the_walk::served_past_the_walk;
use service_common::validation::{refusing_violations_with_echoes, SubmittedEcho, MAX_VIOLATIONS};
use service_common::validation_message::{
    array_too_long, array_too_short, enum_value_not_found, numeric_above_maximum,
    numeric_below_minimum, pattern_mismatch, string_too_long, string_too_short,
    submitted_collection, too_many_properties, SubmittedCollection,
};
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::sync::Arc;

// The expression grammar's own reading of a `.`, applied to the values this model declares one
// for. See "A value its member's expression does not account for".
mod single_line_values;

// What a value at a UNION-valued member has to be, for the positions of this model's requests
// that carry one: the framework's constraint walk reaches no value inside a union, so the
// choice is judged there, from the document the caller sent.
mod union_alternatives;

/// The error code the layer that fronts this service's tagging operations refuses a
/// broken tag rule with. No operation of this model declares it — the layer is not the
/// service — so a refusal worded with it cannot come from the modelled error enums; see
/// `crate::scaffolded::Scaffolded::BadRequest` for the handler-side channel.
const TAG_RULE_REFUSAL_CODE: &str = "BadRequestException";

/// The code and status every refusal [`FrontDoor`] words carries: the modelled
/// `ValidationException` (`com.amazonaws.pipes#ValidationException`, `@httpError(400)`),
/// which is the code the framework's own refusal channel names too — only the BODY differs.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The violation path of the pipe NAME: `Name` is a `@httpLabel` on every operation that
/// addresses one pipe, and the walk spells a member's path in lowerCamel.
const PIPE_NAME_PATH: &str = "name";

/// The member a refused pipe NAME is reported at. The wire member is `Name`; the control
/// plane's own validation reports it as the recorded refusal names it.
const PIPE_NAME_FIELD: &str = "PipeName";

/// The operations that ADDRESS one pipe by the `Name` label and resolve it against the
/// store, rather than minting it.
///
/// `CreatePipe` carries the same label and is NOT one of them: it mints the name it is
/// given, so the shape's form is a requirement of that request and the control plane grades
/// it ([`pipe_name_field`]). See "A name this service resolves rather than grades".
const NAME_ADDRESSED_LOOKUPS: &[&str] = &[
    "DeletePipe",
    "DescribePipe",
    "StartPipe",
    "StopPipe",
    "UpdatePipe",
];

/// The one operation whose arguments narrow a LISTING, and the violation paths of the
/// arguments that do the narrowing — each a value matched against what is stored.
///
/// `NextToken` and `Limit` are not among them: a token names a position in a walk THIS
/// service issued and a limit is the size of a page, neither a value compared against a
/// stored pipe. See "A name this service resolves rather than grades".
const LIST_PIPES: &str = "ListPipes";
const LISTING_FILTER_PATHS: &[&str] = &[
    "namePrefix",
    "desiredState",
    "currentState",
    "sourcePrefix",
    "targetPrefix",
];

/// The input members a TAG's own content arrives on, and the name request validation
/// reports a refused tag at for each.
///
/// `tagKeys` is bound ONLY by `UntagResource` (`smithy_query(query="digest")`), and its
/// content is reported at the member the tagging layer names the keys a write REMOVES. `tags`
/// is bound by `TagResource` AND by `CreatePipe`, and a [`Refusal`] carries no operation id —
/// which costs this layer nothing, because the tags a write INSTALLS are reported at one
/// member whichever write carried them.
const TAG_CONTENT_MEMBERS: &[&str] = &["tags", "tagKeys"];

/// The input member a violation is about: a `Violation::path` is DOTTED
/// (`tagKeys.1.member` for a list element, `tags.<key>` for a map value), so the member
/// is the path's first segment and not the whole path.
fn member_of(violation: &Violation) -> &str {
    violation.path.split('.').next().unwrap_or_default()
}

/// How a violation on one of [`TAG_CONTENT_MEMBERS`] is worded, or `None` when the
/// violation is not about ONE tag's content.
///
/// A violation at the member itself (`tags`, `tagKeys`) is about how MANY tags the
/// request carries — the collection's own `@length` — which is not a tag rule and keeps
/// the modelled wording. A violation one step inside it (a map VALUE, whose path segment
/// is the entry's key, or a list ELEMENT) is a tag whose content breaks the published
/// `TagKey`/`TagValue` bound, which is the layer's refusal to word.
///
/// `carried` is every tag the request sent, which is what the report echoes for a refused
/// MAP value — the value of the MEMBER, not only the entry that broke the rule, the same
/// echo `crate::ops::create_pipe` states for the rules it enforces itself. Empty where the
/// request cannot be re-read, which leaves the one entry the violation carries as the whole
/// echo.
fn tag_content_clause(
    violation: &Violation,
    carried: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    let (member, inside) = violation.path.split_once('.')?;
    let value = violation.value.as_deref().unwrap_or_default();
    match member {
        // `tags.<key>`: the VALUE sent for that key is outside `TagValue`'s bound. The
        // key is the rest of the path, which it contributes whole (a key may carry a
        // dot of its own). The member the
        // report names is the one the tagging layer validates the tags a write INSTALLS at,
        // whichever write carried them — the same member its refusal of a KEY names, so one
        // request's key and value are reported at one member.
        "tags" => {
            let shown = if carried.is_empty() {
                crate::state::echoed_tags(std::iter::once((inside, value)))
            } else {
                crate::state::echoed_tags(
                    carried
                        .iter()
                        .map(|(key, value)| (key.as_str(), value.as_str())),
                )
            };
            Some(crate::state::tag_refusal(
                crate::state::ADDED_TAGS_MEMBER,
                crate::state::TagViolation::ValueLength,
                &shown,
            ))
        }
        // `tagKeys.<position>.member`: that key is outside `TagKey`'s bound.
        "tagKeys" => Some(crate::state::tag_key_refusal(
            crate::state::REMOVED_TAG_KEYS_MEMBER,
            value,
        )),
        _ => None,
    }
}

/// Every tag the request sent, by key — the value of the tags member as a validation report
/// echoes it, read back from the request's own leaves so a long or `@sensitive` value is the
/// one the caller submitted rather than the walk's elision of it.
///
/// By KEY, which is the order `crate::ops::create_pipe` echoes the same member in, so one
/// request's tags are echoed one way whichever layer refuses them.
fn submitted_tags<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> std::collections::BTreeMap<String, String> {
    service_common::validation::submitted_request_leaves::<O>(protocol, req)
        .into_iter()
        .filter_map(|(path, value)| {
            let (member, key) = path.split_once('.')?;
            (member == TAG_CONTENT_MEMBERS[0]).then(|| (key.to_string(), value))
        })
        .collect()
}

/// The `com-amazonaws-pipes-pipes` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`FrontDoor`] so a request the front door refuses is worded the way that layer
    /// words one. Keyed by the routing key the protocol resolves — the key the generated
    /// table uses — and built from the SAME shared engine, so a wrapped operation reads
    /// and writes the one store.
    front_door: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`FrontDoor`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(FrontDoor::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut front_door = OperationRoutingTable::new();
        // EVERY modelled operation, so the front door's rule is applied by ONE code path
        // rather than per operation: an operation that binds nothing to the body
        // (`DescribePipe`, whose only member is its URI label) simply never has a body
        // violation to word, which the wrapper reads off its own input schema.
        wrap_operations!(
            front_door,
            engine,
            create_pipe::CreatePipe,
            delete_pipe::DeletePipe,
            describe_pipe::DescribePipe,
            list_pipes::ListPipes,
            list_tags_for_resource::ListTagsForResource,
            start_pipe::StartPipe,
            stop_pipe::StopPipe,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_pipe::UpdatePipe,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            front_door,
        }
    }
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

    fn protocol_id(&self) -> &::aws_smithy_schema::ShapeId {
        self.entry.protocol().protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a RtRequest) -> Result<&'a str, ProtocolError> {
        self.entry.protocol().routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a RtRequest,
        input_schema: &::aws_smithy_schema::Schema,
    ) -> Result<Box<dyn ::aws_smithy_schema::serde::ShapeDeserializer + 'a>, ProtocolError> {
        self.entry
            .protocol()
            .deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn ::aws_smithy_schema::serde::SerializableStruct,
        output_schema: &::aws_smithy_schema::Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        // The status and every header are the protocol's: only an answer that carries no
        // content is emptied of the body rendered for a members-less output.
        Ok(without_content(self.entry.protocol().serialize_output(
            output,
            output_schema,
            operation_name,
            success_status,
        )?))
    }

    fn serialize_error(
        &self,
        error: &dyn ::aws_smithy_schema::serde::SerializableStruct,
        error_schema: &::aws_smithy_schema::Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        // Every modelled failure of this service carries its error envelope at a 4xx or a
        // 5xx, so nothing is emptied here; the same call is made on both paths rather than
        // leaving one of them to answer differently.
        Ok(without_content(self.entry.protocol().serialize_error(
            error,
            error_schema,
            error_code,
            http_status,
        )?))
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn ::aws_smithy_schema::serde::SerializableStruct,
        event_schema: &::aws_smithy_schema::Schema,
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

/// One modelled operation, served behind this service's front door (see "How a refused
/// pipes request is worded").
///
/// Nothing here re-implements a check: the violations come from the framework's own
/// machinery (the protocol's deserializer and `constraints::validate` over the built
/// input) through `service_common::validation`, which also restores each value echo to the
/// bytes the caller submitted, and the status and the error code are the modelled ones.
/// Only the SENTENCE is this layer's. A request it has no wording for is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error — including the refusals the handlers and
/// the tagging layer state.
///
/// The wrapper exists because the clause needs the REQUEST: it quotes the submitted value,
/// and it has to tell a BODY member from one bound to the URI or the query string, which
/// is read off this operation's own input schema. The `override_refusal` seam is handed the
/// violations alone, so neither is reachable there. The cost is DELIBERATE: a valid
/// request's body is read twice, once here and once in the operation's own sequence,
/// because the framework hands no already-built input to an operation.
///
/// `service_common::front_door::FrontDoor` is the same plumbing for the services whose
/// front door answers one FIXED sentence (`BadRequestException` / "Invalid request body"),
/// and this service cannot use it as it stands: the refusal here is the modelled
/// `ValidationException` whose body is BUILT from the violations. Giving that shared
/// wrapper a wording hook, and moving this service and the other copies onto it, is a
/// change to a module several services already depend on and is not this issue's to make —
/// which is why the clause builders this wrapper calls are in `service_common`
/// (`validation`, `validation_message`, `front_door::binds_to_body`) even though the
/// wrapper itself is here: the RULES are shared, only the plumbing is repeated.
struct FrontDoor<O> {
    operation: O,
}

impl<O> FrontDoor<O> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O> ErasedOperation for FrontDoor<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one block:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let decided = {
                let protocol = svc.definition().protocol();
                let mut violations = refusing_violations_with_echoes::<O>(protocol, req);
                // The requirement the walk reads differently from the engine AWS validates
                // with: a value whose member's expression accounts for it only while it stays
                // on ONE line. See "A value its member's expression does not account for".
                violations.extend(outside_the_single_line_class::<O>(protocol, req));
                // The requirement the walk DECLARES and never applies: a member whose modelled
                // expression that walk's engine cannot compile at all. See "An expression the
                // constraint walk declares and never applies".
                violations.extend(outside_an_expression_the_walk_cannot_apply::<O>(
                    protocol, req,
                ));
                // A request the walk refuses ONLY for a requirement this service does not
                // apply is not worded at all: it is served past the walk, by the handler
                // that owns the answer. Decided from the violations THIS door already read
                // rather than through `past_the_walk::only_unapplied_requirements`, which
                // would read the request a second time to collect the same set.
                if serves_past_the_walk(O::NAME, &violations) {
                    AtTheDoor::PastTheWalk
                } else {
                    // The document the caller SENT carries the one thing the framework's
                    // constraint walk cannot reach: the value at a UNION-valued member, which
                    // the walk sees as a variant rather than as a position of its own (see
                    // [`union_alternatives`]).
                    let stated = front_door_refusal(O::INPUT_SCHEMA, &violations, req).map(
                        |exception| {
                            protocol
                                .serialize_error(
                                    &exception,
                                    &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                                    VALIDATION_EXCEPTION,
                                    VALIDATION_EXCEPTION_STATUS,
                                )
                                .unwrap_or_else(|error| {
                                    svc.definition().framework_error_response(error, req)
                                })
                        },
                    );
                    // The tagging layer's own refusal, worded HERE rather than in
                    // `override_refusal` because its clause echoes the tag's value and the
                    // validating walk withholds the value of a `@sensitive` member — which a
                    // tag's is — as it records the violation. This reading of the request is
                    // what still holds it.
                    let refused = stated.or_else(|| {
                        tag_rule_refusal(&violations, &submitted_tags::<O>(protocol, req)).map(
                            |stated| {
                                svc.definition().refusal_response(
                                    ::aws_smithy_schema_server::ProtocolError::Invalid(
                                        violations
                                            .iter()
                                            .map(|(violation, _)| violation.clone())
                                            .collect(),
                                    ),
                                    Some(stated),
                                    req,
                                )
                            },
                        )
                    });
                    match refused {
                        Some(response) => AtTheDoor::Refused(response),
                        None => AtTheDoor::Through,
                    }
                }
            };
            match decided {
                AtTheDoor::Refused(response) => return response,
                AtTheDoor::PastTheWalk => {
                    if let Some(response) =
                        served_past_the_walk(&self.operation, svc, req, ctx).await
                    {
                        return response;
                    }
                }
                AtTheDoor::Through => {}
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Every value of `req` whose member's expression does not ACCOUNT FOR it end to end, as
/// clauses for the refusal this door words — empty for a request whose values the framework's
/// constraint walk and this door read alike, which leaves that request, and every refusal the
/// walk itself states, exactly where they were.
///
/// Which positions of an operation's input declare such an expression is read off that
/// operation's own input schema by the tree's one statement of this rule
/// (`::service_common::unapplied_patterns::violations_outside_the_applied_class`), and which
/// values each expression admits is [`single_line_values`]'s — so neither a member nor an
/// expression is named here and a model refresh needs no edit.
///
/// The ECHO is restored from the request's own leaves for a `@sensitive` member, whose value
/// that walk withholds: this service's clause QUOTES the submitted value for every other rule
/// about such a member (a `Description` past its `@length` maximum states its text), so a
/// clause about its expression states it the same way. The leaves come from the same
/// deserializer the violations came from, so a clause can never quote a value the caller did
/// not send.
fn outside_the_single_line_class<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    let refused = service_common::unapplied_patterns::violations_outside_the_applied_class::<O>(
        protocol,
        req,
        single_line_values::admitted_values,
        &[],
    );
    if refused.is_empty() {
        return refused;
    }
    let submitted: std::collections::HashMap<String, String> =
        service_common::validation::submitted_request_leaves::<O>(protocol, req)
            .into_iter()
            .collect();
    refused
        .into_iter()
        .map(|(violation, echo)| match echo {
            SubmittedEcho::Unrendered => {
                let restored = submitted
                    .get(&violation.path)
                    .cloned()
                    .map_or(SubmittedEcho::Unrendered, SubmittedEcho::Rendered);
                (violation, restored)
            }
            echo => (violation, echo),
        })
        .collect()
}

/// Every value of `req` at a position whose member's modelled `@pattern` the framework's
/// constraint walk DECLARES and never applies, as clauses for the refusal this door words —
/// empty for a request whose values that walk and this door read alike, which leaves that
/// request, and every refusal the walk itself states, exactly where they were.
///
/// The gap and its one statement for the whole tree are
/// `::service_common::unapplied_patterns::unapplied_violations_everywhere`: that walk compiles
/// an expression with an engine that has no look-around and treats one it cannot compile as
/// satisfied, so a member declaring a look-ahead is admitted whatever it holds. The check is
/// the MODEL's own expression text, searched in the value exactly as the boundary searches the
/// expressions it does compile, at EVERY position of the built request — which is what reaches
/// the member this model declares one for inside a target's parameters. No member and no
/// expression is named here.
///
/// The ECHO is restored from the request's own leaves for a `@sensitive` member, whose value
/// that walk withholds, for the reason [`outside_the_single_line_class`] restores one: this
/// service's clause QUOTES the submitted value for every other rule about such a member. The
/// leaves come from the same deserializer the violations came from, so a clause can never quote
/// a value the caller did not send.
fn outside_an_expression_the_walk_cannot_apply<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    let refused =
        service_common::unapplied_patterns::unapplied_violations_everywhere::<O>(protocol, req);
    if refused.is_empty() {
        return Vec::new();
    }
    let submitted: std::collections::HashMap<String, String> =
        service_common::validation::submitted_request_leaves::<O>(protocol, req)
            .into_iter()
            .collect();
    refused
        .into_iter()
        .map(|violation| {
            let echo = submitted
                .get(&violation.path)
                .cloned()
                .map_or(SubmittedEcho::Unrendered, SubmittedEcho::Rendered);
            (violation, echo)
        })
        .collect()
}

/// What this service's front door decided about one request, before any handler ran.
enum AtTheDoor {
    /// Refused HERE, in the wording this layer owns.
    Refused(RtResponse),
    /// Served PAST the framework's constraint walk, because everything that walk found is a
    /// requirement this service does not apply — see "A name this service resolves rather
    /// than grades".
    PastTheWalk,
    /// Nothing for this layer to say: the framework's own sequence answers the request.
    Through,
}

/// Whether the walk's refusal of this request is one to serve PAST the walk: everything it
/// found is a requirement this service does not apply to the operation that carried it.
///
/// A set at the collecting ceiling may have stopped before a requirement the service DOES
/// apply, so it is refused rather than served — the fail-safe direction, the same one
/// `service_common::past_the_walk` takes.
fn serves_past_the_walk(operation: &str, refused: &[(Violation, SubmittedEcho)]) -> bool {
    if refused.is_empty() || refused.len() >= MAX_VIOLATIONS {
        return false;
    }
    if NAME_ADDRESSED_LOOKUPS.contains(&operation) {
        // A name the shape would never have admitted can name no stored pipe, so it decides
        // the answer whatever else the request carries: the lookup's own not-found path owns
        // the response, and the body's rules — which this service DOES apply — are moot
        // beside a pipe that cannot exist.
        return refused
            .iter()
            .any(|(violation, _)| violation.path == PIPE_NAME_PATH && unapplied_form(violation));
    }
    operation == LIST_PIPES
        && refused.iter().all(|(violation, _)| {
            LISTING_FILTER_PATHS.contains(&violation.path.as_str()) && unapplied_form(violation)
        })
}

/// Whether a violation is about the FORM a value takes — how long it may be, which
/// characters it may carry, which values it may be one of — rather than about the value
/// being there at all.
///
/// The form of a value this service resolves or matches is not a requirement of the request:
/// a value outside it simply matches nothing. Whether the value ARRIVED is a different rule
/// and keeps the refusal it has: a `@httpQuery` member sent empty never became a parameter,
/// which is the one thing the front door reports about a member outside the body.
fn unapplied_form(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MaxLength(_) | ViolationKind::Pattern(_) | ViolationKind::EnumValue(_)
    )
}

/// The tagging layer's refusal of a tag whose CONTENT breaks a published tag rule, or
/// `None` when this refusal is not that one.
///
/// The same decision [`Service::override_refusal`] takes — every violation has to be about
/// one tag's content, and the layer states the first rule the request broke — over the
/// violations as a reading of the REQUEST restores them: the clause echoes the tag's value,
/// and the validating walk withholds the value of a `@sensitive` member (a tag's value is
/// one) as it records the violation, so the restoration
/// ([`service_common::validation_message::quoting_the_whole_submitted_value`], which puts
/// back exactly what that walk would have stored) is what lets the clause state it.
fn tag_rule_refusal(
    refused: &[(Violation, SubmittedEcho)],
    carried: &std::collections::BTreeMap<String, String>,
) -> Option<Refused> {
    if refused.is_empty()
        || !refused
            .iter()
            .all(|(violation, _)| TAG_CONTENT_MEMBERS.contains(&member_of(violation)))
    {
        return None;
    }
    let message = refused
        .iter()
        .filter_map(|(violation, echo)| {
            // ONLY a withheld value is restored: everything else reaches here with the
            // value the framework's own walk stored — already elided at that walk's
            // ceiling — which is the value this layer's recorded clause quotes.
            let stated = if violation.sensitive {
                service_common::validation_message::quoting_the_whole_submitted_value(
                    violation.clone(),
                    echo,
                )
            } else {
                violation.clone()
            };
            tag_content_clause(&stated, carried)
        })
        .next()?;
    Some(Refused {
        code: TAG_RULE_REFUSAL_CODE.to_string(),
        message,
    })
}

/// The `ValidationException` the front door answers one refused request with, or `None`
/// when it has no wording for it and the layers behind it answer instead.
///
/// The pipe NAME comes FIRST for the request that MINTS one: it is read from the request
/// URI before a body is parsed at
/// all, and the control plane validates it itself, so a request that gets its name wrong is
/// refused by that document whatever else it carries. Otherwise every violation has to be
/// one this layer states a clause for — a request carrying one it does not is left whole to
/// the framework's own wording rather than reported half in one voice and half in another.
///
/// A value that breaks SEVERAL of its member's constraints is reported by one finding per
/// constraint, the `@pattern` first: the expression states the whole form that value had to
/// take, and the `@length` maximum it is also past follows it. The findings about one value
/// stay TOGETHER, and the values follow the class of the first finding about each of them
/// ([`value_order`]), values that class ranks alike in the order the walk takes them
/// ([`walked_before`]).
fn front_door_refusal(
    input_schema: &::aws_smithy_schema::Schema,
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
) -> Option<crate::ops::types::ValidationException> {
    if let Some(field) = refused
        .iter()
        .find_map(|(violation, _)| pipe_name_field(violation))
    {
        return Some(crate::state::validation_error(vec![field]));
    }
    // A value that arrived EMPTY where the model requires at least one character or element
    // never became a parameter at all, so the front door reports that member and nothing
    // else about it: whatever ELSE the empty value fails (its pattern, say) is moot beside
    // the value not being there.
    let empty_members: Vec<&str> = refused
        .iter()
        .filter(|(violation, _)| {
            matches!(violation.kind, ViolationKind::MinLength(_))
                && !binds_to_body(input_schema, &violation.path)
        })
        .map(|(violation, _)| member_of(violation))
        .collect();

    // A value the body states at its TOP LEVEL that the request got wrong HIDES every finding
    // about a value nested inside one of the body's structures: the refusal states the
    // top-level findings alone. Recorded behaviour, from the refusal of a request carrying
    // both a top-level member outside its expression and a value inside the parameter
    // structures outside its own — which states the top-level finding and nothing else — and
    // from the refusals of requests whose findings are all nested, which state every one of
    // them. See [`nested_value`] for which positions that covers.
    let hides_nested = refused
        .iter()
        .any(|(violation, _)| !nested_value(&violation.path) && binds_to_body(input_schema, &violation.path));

    // The body schema states one finding per constraint a value breaks, and lists the
    // findings of one refusal VALUE BY VALUE: every finding about one value together, in
    // their class order ([`finding_order`] — the minimum it is under, then the expression it
    // is outside, then the maximum it is past), and the values themselves in the order of the
    // class their FIRST finding is of ([`value_order`] — a value outside its numeric range or
    // past a length maximum, then one outside its expression, then one under a length
    // minimum). Two values that order ranks alike are stated in the order the validating walk
    // takes them: the members of one object by NAME and a collection's entries by index
    // ([`walked_before`]). The one finding stated apart from the others about its value is the
    // minimum a TOP-LEVEL value is under ([`minimum_stated_last`]).
    //
    // Placed as each value is met rather than by sorting the violations: this file is linked
    // into a binary at its reach limit, and a sort over them is a copy of the sort machinery.
    //
    // (the class the value's first finding is of, its path, the clauses about it)
    let mut stated: Vec<(usize, String, Vec<String>)> = Vec::new();
    // The clauses stated after every other one, whatever value they are about.
    let mut last: Vec<String> = Vec::new();
    let mut walked: Vec<&str> = Vec::new();
    for (met, _) in refused {
        let at = met.path.as_str();
        if walked.contains(&at) || (hides_nested && nested_value(at)) {
            continue;
        }
        walked.push(at);
        // Whether the value at this path is ALSO outside the expression its member declares,
        // which is what decides where a value under its minimum is ranked
        // ([`value_order`]).
        let outside_its_expression = refused.iter().any(|(violation, _)| {
            violation.path == at && matches!(violation.kind, ViolationKind::Pattern(_))
        });
        let stated_last = refused.iter().any(|(violation, _)| {
            violation.path == at && minimum_stated_last(input_schema, violation)
        });
        let broke = if stated_last {
            // The value is ranked by the MINIMUM it is under — with the values that broke a
            // bound, where a value whose only fault is being under one is ranked — even
            // though the clause about that minimum is stated last.
            UNDER_A_BOUND
        } else {
            refused
                .iter()
                .filter(|(violation, _)| violation.path == at)
                .min_by_key(|(violation, _)| finding_order(&violation.kind))
                .map_or(LAST_VALUE_CLASS, |(violation, _)| {
                    value_order(&violation.kind, outside_its_expression)
                })
        };
        let mut about: Vec<String> = Vec::new();
        for class in 0..=LAST_FINDING_CLASS {
            for (violation, echo) in refused {
                if violation.path != at || finding_order(&violation.kind) != class {
                    continue;
                }
                let moot = empty_members.contains(&member_of(violation))
                    && !matches!(violation.kind, ViolationKind::MinLength(_));
                if moot {
                    continue;
                }
                let stated_clause = clause(input_schema, violation, echo)?;
                if minimum_stated_last(input_schema, violation) {
                    last.push(stated_clause);
                } else {
                    about.push(stated_clause);
                }
            }
        }
        place(&mut stated, broke, at.to_string(), about);
    }
    // The CHOICES beside them: a value at a UNION-valued member that is none of the
    // alternatives the model declares for it is reported by the clause for that class, which is
    // stated AHEAD of every finding about a value ([`CHOICE_VALUE_CLASS`]) — a verdict about the
    // shape the request takes precedes every verdict about a value in it, wherever in the body
    // each of them sits. Such a value is judged from the document the caller sent, because the
    // constraint walk reaches nothing inside a union, so it can be the ONLY thing wrong with a
    // request: a refusal carrying just this clause is still a refusal. Every union of this
    // model sits inside a parameter structure, so a top-level finding hides this one too.
    if !hides_nested {
        for (at, about) in
            union_alternatives::unmatched_alternatives(submitted_document(req).as_ref())
        {
            place(&mut stated, CHOICE_VALUE_CLASS, at, vec![about]);
        }
    }
    let mut clauses: Vec<String> = Vec::new();
    for (_, _, about) in stated {
        for clause in about {
            if !clauses.contains(&clause) {
                clauses.push(clause);
            }
        }
    }
    // The clauses the validator states after every other one. See [`minimum_stated_last`].
    for clause in last {
        if !clauses.contains(&clause) {
            clauses.push(clause);
        }
    }
    if clauses.is_empty() {
        return None;
    }
    Some(crate::ops::types::ValidationException {
        // The clauses of one refusal, as the schema validator lists them. No `fieldList`:
        // the member-by-member list is what the SERVICE's own validation reports (see
        // `crate::state::validation_error`), and this refusal is not the service's.
        message: Some(format!("[{}]", clauses.join(", "))),
        field_list: None,
    })
}

/// Put the clauses `about` one value among the clauses `stated` about the others: after every
/// value whose own class ranks before this one's ([`value_order`]) and, among the values that
/// class ranks alike, after those the walk takes first ([`walked_before`]).
///
/// An insertion rather than a sort: this file is linked into a binary at its reach limit, and a
/// sort over the values is a copy of the sort machinery.
fn place(stated: &mut Vec<(usize, String, Vec<String>)>, broke: usize, at: String, about: Vec<String>) {
    let place = stated
        .iter()
        .take_while(|(ranked, seen, _)| {
            *ranked < broke || (*ranked == broke && walked_before(seen, &at))
        })
        .count();
    stated.insert(place, (broke, at, about));
}

/// Where the findings about ONE value sit among the findings about the OTHER values a refusal
/// is about: the class of that value's FIRST finding decides ([`finding_order`] says which of
/// its findings that is) — a value outside its numeric `@range`, past its `@length` MAXIMUM or
/// outside the set its type ENUMERATES, or merely under its `@length` MINIMUM first, then one
/// outside its `@pattern`, then one that is under its minimum AND outside that expression.
///
/// Recorded behaviour, from the refusals of requests two of whose values broke different
/// classes: a list entry past its maximum is stated before a path outside its expression, a
/// number under its range's minimum is stated before a name outside its expression, a value
/// outside its enumerated set is stated before an identifier outside its expression, and an
/// EMPTY list entry — under the minimum its member declares and outside that member's
/// expression both — is stated AFTER that same path, while a value whose ONLY fault is being
/// under a minimum its member declares, its member declaring no expression to be outside of, is
/// stated with the values that broke a bound — before a value past a `@length` maximum its own
/// member declares, where the walk reaches it first. So `outside_its_expression` is what splits
/// the two readings of a value under its minimum; it is the reverse of the order the findings
/// about ONE value take, which is why a value is ranked by its first finding rather than by all
/// of them. The two bounds of a numeric range rank alike, and a value outside an enumerated set
/// ranks with them, there being no recorded refusal that states one of those three beside
/// another.
fn value_order(kind: &ViolationKind, outside_its_expression: bool) -> usize {
    match kind {
        ViolationKind::MaxLength(_)
        | ViolationKind::MinValue(_)
        | ViolationKind::MaxValue(_)
        | ViolationKind::EnumValue(_) => UNDER_A_BOUND,
        ViolationKind::MinLength(_) if !outside_its_expression => UNDER_A_BOUND,
        ViolationKind::Pattern(_) => UNDER_A_BOUND + 1,
        ViolationKind::MinLength(_) => UNDER_A_BOUND + 2,
        _ => LAST_VALUE_CLASS,
    }
}

/// Where a value that broke a BOUND — a length maximum, either end of a numeric range, the set
/// its type enumerates, or a length minimum it is under with nothing else wrong with it — sits:
/// after the choices and before the values that are merely outside their expression.
const UNDER_A_BOUND: usize = CHOICE_VALUE_CLASS + 1;

/// The last class [`value_order`] states, which every class it does not name shares.
const LAST_VALUE_CLASS: usize = UNDER_A_BOUND + 3;

/// Where a value that is none of the alternatives its union declares sits among the other
/// values: FIRST, ahead of every value the validator judged against a constraint on the value
/// itself.
///
/// A union is judged as a CHOICE — which of the alternatives the instance IS — so that verdict
/// is about the shape the request takes at that position rather than about a value inside it,
/// and the validator states what it decided about the shape before what it decided about any
/// value: a request whose union value is none of its alternatives and whose number is under its
/// `@range` minimum is refused with the choice stated first, though the number sits at a path
/// the walk reaches earlier. So a choice outranks every class [`value_order`] states, wherever
/// in the body the value carrying it sits; two choices keep the walk's own order between them.
const CHOICE_VALUE_CLASS: usize = 0;

/// Whether the value at `path` sits INSIDE one of the body's structures or collections rather
/// than at a member of the body itself: the walk spells a path from the input's own members
/// down, so a value one of those members carries directly has a path of ONE segment and every
/// value below it has more.
fn nested_value(path: &str) -> bool {
    path.contains('.')
}

/// Whether this finding is the one the validator states AFTER every other finding of the
/// refusal, wherever the value it is about is ranked: the `@length` MINIMUM a value at a member
/// the body states at its TOP LEVEL is under.
///
/// Recorded behaviour, from the refusal of a request whose top-level member carried an empty
/// value beside another member's value outside its expression: both expressions are stated
/// first, the empty value's before the other's — so the empty value is ranked by the minimum it
/// is under, with the values that broke a bound ([`UNDER_A_BOUND`]) — and the minimum itself is
/// stated last of the three, apart from the other finding about its own value. A value nested
/// inside a structure or a collection keeps both of its findings together, in their class order
/// ([`finding_order`]), which is what [`value_order`] ranks it by.
///
/// A member outside the body is not this rule's: an empty value there never became a parameter
/// at all and is reported as the member alone, which is the front door's other reading of a
/// minimum (see [`front_door_refusal`]).
fn minimum_stated_last(input_schema: &::aws_smithy_schema::Schema, violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MinLength(_))
        && !nested_value(&violation.path)
        && binds_to_body(input_schema, &violation.path)
}

/// The document the caller SENT, for a request whose body is JSON text, read with its members
/// in the order that text declares them.
///
/// `None` for a body that is not readable as such a document (one that could not be replayed,
/// one that is not JSON text), which carries no union value to judge either. The body is read
/// HERE, in the layer that already re-reads the request to quote the values a clause states.
fn submitted_document(req: &RtRequest) -> Option<::service_common::ordered_json::Document> {
    let body = req.body().bytes()?;
    ::service_common::ordered_json::Document::read(::std::str::from_utf8(body).ok()?).ok()
}

/// Whether the validating walk takes the value at the path `earlier` BEFORE the one at `later`.
///
/// The walk reaches a value through the positions above it, so the two paths are compared
/// segment by segment from the outermost in: the first segment they differ at decides, an
/// object's members by their NAME and a collection's entries by their position, and a value
/// whose whole path is the start of the other's — a collection beside an entry of it — is taken
/// first. A segment is a member name as the walk spells one (the model's name with its first
/// character lowered), so the members of one object are taken in the order their names put
/// them.
fn walked_before(earlier: &str, later: &str) -> bool {
    for (one, other) in earlier.split('.').zip(later.split('.')) {
        if one == other {
            continue;
        }
        return match (one.parse::<usize>(), other.parse::<usize>()) {
            (Ok(one), Ok(other)) => one < other,
            _ => one < other,
        };
    }
    earlier.split('.').count() < later.split('.').count()
}

/// Where the finding for one constraint class sits among the findings about ONE value.
///
/// A value can break several constraints at once — a string under its `@length` minimum is
/// outside most expressions too, and one past its maximum often is as well — and the
/// body-schema validator states the finding for each: the minimum it is under first, then the
/// expression it is outside, then the maximum it is past. Recorded behaviour, from the
/// refusal of a value under both its minimum and its expression and from one outside both its
/// expression and its maximum. Every other class comes last, in the order the validating walk
/// found it, there being no recorded refusal that states one of them beside another finding
/// about the same value.
///
/// It orders the findings about one value only: WHERE those findings sit among the findings
/// about the other values is [`value_order`]'s.
fn finding_order(kind: &ViolationKind) -> usize {
    match kind {
        ViolationKind::MinLength(_) => 0,
        ViolationKind::Pattern(_) => 1,
        ViolationKind::MaxLength(_) => 2,
        _ => LAST_FINDING_CLASS,
    }
}

/// The last class [`finding_order`] states, so the walk over the classes covers every one.
const LAST_FINDING_CLASS: usize = 3;

/// The field a refused pipe NAME is reported as, or `None` when the violation is not one of
/// the name shape's own rules.
///
/// Reached only for a request whose name this service GRADES — `CreatePipe`, which mints the
/// name it is given; a request that RESOLVES a pipe by name never gets here, because its name
/// is not graded at all (see "A name this service resolves rather than grades").
///
/// One sentence per rule the shape states, each built from the violation rather than written
/// out — the expression for the `@pattern`, the bound for the `@length` maximum — so both
/// follow the model. A rule `PipeName` does not state keeps the framework's own wording.
fn pipe_name_field(violation: &Violation) -> Option<crate::ops::types::ValidationExceptionField> {
    if violation.path != PIPE_NAME_PATH {
        return None;
    }
    let stated = match &violation.kind {
        ViolationKind::Pattern(pattern) => {
            format!("Invalid pattern for pipe name. Pipe name should match pattern {pattern}.")
        }
        ViolationKind::MaxLength(max) => {
            format!("Invalid length for pipe name. Pipe name should be up to {max} characters.")
        }
        _ => return None,
    };
    Some(crate::state::validation_field(PIPE_NAME_FIELD, stated))
}

/// The clause the front door states for one violation, or `None` when it states none.
///
/// A member carried OUTSIDE the request body is in no body schema: the front door reads it
/// from the URI or the query string, where a value that is EMPTY where the model requires
/// at least one character or element never arrives as a parameter at all, and the refusal
/// names the member alone. Every other rule about such a member belongs to the service.
///
/// A BODY member is reported by the clause the body-schema validator states for the class
/// of constraint it broke, quoting the value the caller submitted — every one of those
/// sentences through `service_common::validation_message`, which is their home for the
/// whole tree. WHERE in the body the member sits is not part of that wording: a member
/// nested inside a structure (`targetParameters.inputTemplate`) breaks its own modelled
/// constraint and is reported by the same clause as a top-level one, because the schema
/// validator states the clause for the VALUE and the class, not for the path — but WHICH
/// SHAPE it is does decide the clause: a `@length` maximum states a string's own text and
/// length, a list's element counts and a map's property counts, each its own sentence. The
/// one
/// exception is a TAG's content, which the resource-tagging layer in front of this service
/// owns and words itself ([`tag_content_clause`]). A class that layer has no recorded
/// sentence for (a `@length` MINIMUM on a body map, an absent `@required`
/// member) keeps the framework's own wording rather than being given one here.
fn clause(
    input_schema: &::aws_smithy_schema::Schema,
    violation: &Violation,
    echo: &SubmittedEcho,
) -> Option<String> {
    if !binds_to_body(input_schema, &violation.path) {
        return matches!(violation.kind, ViolationKind::MinLength(_))
            .then(|| member_of(violation).to_string());
    }
    // A value INSIDE one of the tag members is one tag's content: the tagging layer's to
    // word, so this layer states no clause for it.
    if violation.path.contains('.') && TAG_CONTENT_MEMBERS.contains(&member_of(violation)) {
        return None;
    }
    match (echo, &violation.kind) {
        (SubmittedEcho::Rendered(value), ViolationKind::Pattern(pattern)) => {
            Some(pattern_mismatch(pattern, value))
        }
        // `@length` bounds a string's CHARACTERS, a list's ELEMENTS and a map's ENTRIES, and
        // the schema validator states a different finding for each — so which shape the
        // member is decides the clause, not whether the walk could render the value it held.
        // A LIST carrying structures renders (each element in the form the validation layer
        // prints a modelled structure in), and a finding about it still states the two
        // element counts rather than quoting that rendering as a string's own text. Which
        // collection a length violation is about is read off the summary the walk stores for
        // one, through `service_common::validation_message`'s single reading of it, so no two
        // services disagree about how many elements one list held.
        (_, ViolationKind::MaxLength(max)) => match submitted_collection(violation) {
            Some(SubmittedCollection::List(found)) => Some(array_too_long(found, *max)),
            // Every map a request of this service carries at the top level of its body is a
            // `TagMap`, whose bound the body schema states as the object's property count.
            Some(SubmittedCollection::Map(found)) => Some(too_many_properties(found, *max)),
            // A string: the value the caller submitted, its length and the maximum.
            None => match echo {
                SubmittedEcho::Rendered(value) => {
                    Some(string_too_long(value, value.chars().count(), *max))
                }
                _ => None,
            },
        },
        // The `@length` MINIMUM, the mirror of the maximum above and read the same way: a
        // string states its own text and both lengths, a list its element counts. A value
        // this short is usually outside its member's `@pattern` as well, and both findings
        // are stated — see [`finding_order`].
        (_, ViolationKind::MinLength(min)) => match submitted_collection(violation) {
            Some(SubmittedCollection::List(found)) => Some(array_too_short(found, *min)),
            // A map under its entry minimum has no recorded finding of its own.
            Some(SubmittedCollection::Map(_)) => None,
            None => match echo {
                SubmittedEcho::Rendered(value) => {
                    Some(string_too_short(value, value.chars().count(), *min))
                }
                _ => None,
            },
        },
        // A NUMBER outside the `@range` its member's shape declares: the schema validator
        // reports the bound the value broke and the number the request carried, each stated
        // as its own text — the bound as the model writes it and the value as it was sent.
        // Both bounds, for every numeric member of every operation: a value under the
        // minimum and one over the maximum break the same kind of rule.
        (SubmittedEcho::Rendered(value), ViolationKind::MinValue(min)) => {
            Some(numeric_below_minimum(value, min))
        }
        (SubmittedEcho::Rendered(value), ViolationKind::MaxValue(max)) => {
            Some(numeric_above_maximum(value, max))
        }
        // A value outside the set an ENUMERATED member's shape admits: the body-schema
        // validator states the value the caller submitted beside the whole set the schema
        // holds, each value quoted and the set in the order the enumerated type declares its
        // members — which is the order the validating walk carries them in. The set is the
        // MODEL's, not the request's, so it is taken from the violation and never written
        // out here. Wherever the member sits: a top-level one, one nested in a parameters
        // structure, and an element of an enumerated LIST all break the same rule.
        (SubmittedEcho::Rendered(value), ViolationKind::EnumValue(permitted)) => {
            Some(enum_value_not_found(value, permitted))
        }
        _ => None,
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
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in [`FrontDoor`] so a
        // request the front door refuses is worded the way that layer words one. A key the
        // model does not name resolves to `None` here exactly as it does in the generated
        // table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.front_door.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // [`FrontDoor`] answers every refusal this service has its own wording for before
        // the framework's walk reaches here, so this seam is left with the one layer whose
        // refusal is keyed on the violation ALONE: the resource-tagging layer in front of
        // the three ARN-addressed tagging operations, which refuses a tag whose CONTENT
        // breaks a published tag rule with its own code — `BadRequestException`, which no
        // operation of this model declares, because the layer is not the service. The rule
        // the tag broke is one the model DOES declare (`TagKey`'s and `TagValue`'s
        // `@length`), so the boundary validator is what finds it.
        // `crate::state::tag_refusal` states the same sentences for the rules the handlers
        // enforce themselves, so one tag rule is worded one way whichever layer catches it.
        //
        // Everything else is the SERVICE's own refusal, and this service models
        // `ValidationException` for it — which is the code the default already names —
        // so it keeps the framework's wording.
        let violations = match refusal {
            Refusal::Invalid(violations) => violations,
            // An authentication refusal is the framework's 403 to word, not ours.
            _ => return None,
        };
        if !violations
            .iter()
            .all(|violation| TAG_CONTENT_MEMBERS.contains(&member_of(violation)))
        {
            return None;
        }
        // The tags the request carried are not reachable from a [`Refusal`], which is handed
        // the violations alone: the one entry each violation carries is the whole echo here,
        // and [`FrontDoor`] — which can re-read the request — is what states the member's
        // whole value.
        let carried = std::collections::BTreeMap::new();
        let clauses: Vec<String> = violations
            .iter()
            .filter_map(|violation| tag_content_clause(violation, &carried))
            .collect();
        // One refused tag at a time: the layer states the first tag rule the request
        // broke, as the handlers do, so the two cannot be told apart by how many
        // clauses they carry.
        let message = clauses.into_iter().next()?;
        Some(Refused {
            code: TAG_RULE_REFUSAL_CODE.to_string(),
            message,
        })
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every response a modelled operation of this service produces is serialized by
        // the protocol returned here. See the module docs: it is the model's own protocol,
        // with one correction — an answer that carries no content carries no body, instead
        // of the empty JSON object the serializer renders for a members-less output.
        Some(self)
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
