// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-synthetics-synthetics` service: how it claims requests and how it words the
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
//!   correctly. THIS service uses it: it puts the input-validation gate described
//!   below in front of every modelled operation and lets the generated routing table
//!   serve the request from there.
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
//! ## Why this file validates input
//!
//! Synthetics models `ValidationException` with one member, `Message` (target
//! `ErrorMessage`), and AWS populates it on every 400 it raises at the request boundary:
//! an SDK and the CLI surface the failure through exactly that member. The framework's
//! pre-dispatch envelope cannot set it — it renders a refusal as a generic
//! `{"__type":"ValidationException","message":…}`, because at that point the refusal is
//! a protocol-level fact rather than one of this service's error SHAPES, and the only
//! seam over it ([`Service::override_refusal`]) chooses a code and a sentence, not a
//! body — so a client deserialising the modelled shape finds no `Message` at all.
//!
//! So this service answers a constraint refusal from its own modelled shape, through
//! [`ModeledInputValidation`]: a gate [`Service::override_operation`] puts in front of
//! every modelled operation, which asks the framework's OWN constraint walk (through
//! [`service_common::validation::refusing_violations_with_lists`], which makes the same
//! `aws_smithy_schema_server::validate` call the centralized sequence makes) what the
//! request violates and renders those violations in the framework's own envelope — the
//! `N validation error(s) detected: Value '…' at '…' failed to satisfy constraint: …`
//! sentence AWS itself returns — into the modelled `Message`. Any request
//! the model accepts is handed straight to the generated operation. The rules enforced
//! are therefore exactly the model's — nothing about a constraint is restated here — and
//! only the BODY of the refusal changes.
//!
//! Two things the gate deliberately does not touch: authentication, which the router
//! settles before any operation runs and reads off the MODELLED operation the routing
//! key names (so a gate cannot weaken an operation's auth schemes), and the
//! per-operation telemetry the centralized sequence records — a request the gate
//! refuses never enters that sequence, so it is counted nowhere, exactly as a request
//! refused before dispatch is.
//!
//! ## Nothing about a constraint is restated
//!
//! The refusal body is the framework's own rendering of the framework's own violations:
//! the member path, the submitted value and the violated requirement exactly as the
//! constraint walk produced them, for every constrained member of every operation.
//!
//! Four parts of that rendering are not the framework's own text, and each is a rule of the
//! validator every request of this service passes through rather than a property of one
//! member or one operation. Three of them are a call into this tree's one home for that
//! rendering; the fourth — which expression a `@pattern` requirement quotes — is a choice
//! about what this service ADVERTISES, so it is stated here, once, as
//! [`declared_expression`], and nothing about any constraint is restated beside it.
//!
//! 1. **A `@pattern` requirement names the expression the MODEL declares** — character for
//!    character, the whole-value `^` / `$` pair included, because the requirement a refusal
//!    states is the constraint the request was held to, and that constraint is the
//!    `@pattern` trait as written. The rendering is [`declared_expression`]. A client that
//!    lifts the expression out of the message therefore re-derives the very check this
//!    service ran: quoting it without the pair would advertise a FIND where a whole-value
//!    match was enforced, a rule strictly weaker than the one the refusal came from — so a
//!    client re-testing the refused value against the quoted expression would find it
//!    valid.
//! 2. **A clause quotes the whole value the caller submitted**, where the framework's walk
//!    stores a byte-bounded elision of it with a `... [<n> bytes]` marker no service emits.
//!    The restoration, and the bounds it holds itself to, are
//!    [`service_common::validation::refusing_violations_with_lists`]'s.
//! 3. **A clause stated at a COLLECTION member quotes the collection**, rendered as its
//!    members (`[<element>, <element>, …]`), where that walk has only a `<n> items` summary
//!    of one to store. The rendering comes from the same read of the request.
//! 4. **A constraint broken by a collection's ELEMENTS is stated at the collection member**,
//!    with the element shape's WHOLE declared constraint set nested inside
//!    `Member must satisfy constraint: [ … ]`, where the framework reports the one failed
//!    constraint at the offending element's own indexed path. The grouping is
//!    [`service_common::validation_message::aws_validation_refusal_over_collections_stating_quoting`]'s
//!    and the set is read off the operation's input schema
//!    ([`service_common::validation_message::element_constraint_set`]) — the refusal carries
//!    only what failed, so a set read off the violations would be missing what the value
//!    satisfied. The expressions inside that set are the MODEL's own, anchors included —
//!    the same rendering rule 1 states, so a member's own requirement and an element's
//!    inside a nested set quote one expression.

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::Violation;
use service_common::validation::{
    modelled_instant, refusing_violations_with_rendered_collections_over, PrintedStructures,
    SubmittedEcho,
};
use service_common::validation_message::{
    aws_validation_refusal_over_collections_stating_quoting, element_constraint_set,
    element_set_requirement, quoting_the_submitted_collection, requirement,
};
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused,
    ServerHttpProtocol, Service,
};

/// `ValidationException`'s modelled status (`httpError` 400 on
/// `com.amazonaws.synthetics#ValidationException`).
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// `ValidationException`'s wire error code — the shape name, which restJson1 puts in
/// `x-amzn-errortype` and in the body's `__type`.
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// How many member positions ONE request's collecting walk records, so a clause can quote a
/// collection the request carried.
///
/// A composite is quoted only when every one of its children was walked, so the number is
/// read off the MODEL's own maxima: the largest collection this service declares holds fifty
/// elements (`AddReplicaLocations`, `Tags`) and its largest element nests about thirty
/// members of its own (`AddReplicaLocationInput`, whose `VpcConfig` carries up to sixteen
/// subnets and five security groups), so their product rounded up covers every collection
/// the model admits. A constant of the model, never one the request chooses — and the bytes
/// such a walk may hold are bounded by `service_common::validation` either way.
const MAX_RECORDED_POSITIONS: usize = 2048;

/// The expression a `@pattern` requirement names: the one the MODEL declares, character for
/// character, whatever it holds and whatever pair of anchors the model wrote around it.
///
/// The rendering this service's refusals take (the module header's rule 1). It is the
/// identity on the trait's text, written out as a named function rather than inlined at the
/// call so the rule has one home and one name: the alternative renderings the tree offers
/// beside it ([`service_common::validation`] holds a family of anchor drops) are choices
/// about what a service ADVERTISES, and this service advertises the constraint it enforces.
fn declared_expression(regex: &str) -> String {
    regex.to_string()
}

/// The `com-amazonaws-synthetics-synthetics` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The input-validation gate for each modelled operation, keyed by the routing key
    /// the protocol resolves for it (the operation's own `NAME`). Built once, in `new`.
    input_validation: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            input_validation: input_validation_gates::<::engine::InMemoryEngine>(),
        }
    }
}

/// One [`ModeledInputValidation`] gate per modelled operation.
///
/// Each gate carries the operation TYPE, which is what names the input shape and its
/// schema. The key is the operation's own `NAME`, so it is the model's routing key rather
/// than a literal written here, and the operation names are written out because naming the
/// TYPE is the only way to reach that schema from Rust. That the list covers every
/// operation the model binds is pinned by
/// `every_modeled_operation_has_an_input_validation_gate`.
fn input_validation_gates<Eng: Send + Sync + 'static>(
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut gates: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    macro_rules! gate {
        ($map:ident; $($module:ident :: $operation:ident),+ $(,)?) => {
            $(
                $map.insert(
                    <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                    Box::new(
                        ModeledInputValidation::<crate::ops::$module::$operation<Eng>>::new(),
                    ) as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    // Every operation the model binds. A constraint is a property of the INPUT SHAPE,
    // so the gate goes in front of all of them, implemented or still scaffolded: a
    // request that violates the model is refused the same way whoever serves it — and
    // in the same words, since the validator a refusal comes from is this one whichever
    // error family the operation's own contract declares.
    gate!(
        gates;
        associate_resource::AssociateResource,
        create_canary::CreateCanary,
        create_group::CreateGroup,
        delete_canary::DeleteCanary,
        delete_group::DeleteGroup,
        describe_canaries::DescribeCanaries,
        describe_canaries_last_run::DescribeCanariesLastRun,
        describe_runtime_versions::DescribeRuntimeVersions,
        disassociate_resource::DisassociateResource,
        get_canary::GetCanary,
        get_canary_runs::GetCanaryRuns,
        get_group::GetGroup,
        list_associated_groups::ListAssociatedGroups,
        list_group_resources::ListGroupResources,
        list_groups::ListGroups,
        list_tags_for_resource::ListTagsForResource,
        start_canary::StartCanary,
        start_canary_dry_run::StartCanaryDryRun,
        stop_canary::StopCanary,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_canary::UpdateCanary,
    );
    gates
}

/// The modelled-`ValidationException` gate in front of one operation `Op`.
///
/// `Op` is a type parameter only, naming the input shape and the schema the constraint walk
/// runs against. It carries no datum at all, holds no engine and no state, so the operation
/// it guards stays the single owner of the request's behaviour.
struct ModeledInputValidation<Op> {
    operation: PhantomData<fn() -> Op>,
}

impl<Op> ModeledInputValidation<Op> {
    const fn new() -> Self {
        Self {
            operation: PhantomData,
        }
    }
}

impl<Op: Operation + 'static> ErasedOperation for ModeledInputValidation<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            if let Some(refused) = refuse_invalid_input::<Op>(svc, req) {
                return refused;
            }
            // Valid: the generated operation serves it, through the framework's own
            // deserialize -> validate -> handle -> serialize sequence (which finds
            // nothing left to refuse).
            match modeled_operation(svc, req) {
                Some(op) => op.run(svc, req, ctx).await,
                // Unreachable: this gate is only reached through `override_operation`,
                // which resolved its key from that same routing table.
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

/// The operation the model's routing table names for this request.
fn modeled_operation<'s>(svc: &'s dyn Service, req: &RtRequest) -> Option<&'s dyn ErasedOperation> {
    let key = svc.definition().protocol().routing_key(req).ok()?;
    svc.definition().routing_table().get(key)
}

/// `Some(response)` when `Op`'s input violates a rule the model declares: this service's
/// modelled `ValidationException`, 400, with its `Message` member carrying the
/// constraint-violation envelope.
///
/// `None` when the request satisfies the model, or when it failed to READ for a reason
/// that is not a constraint violation — an unparseable body is a protocol failure, and
/// the framework words those per protocol.
///
/// The collecting half is the tree's shared one,
/// [`service_common::validation::refusing_violations_with_rendered_collections_over`]: ONE
/// read of the request yields the framework's own violations (the protocol's deserializer for
/// an absent `@required` member, `constraints::validate` over the built input) with each
/// value echo restored to the bytes the caller sent, plus the request's own collections
/// rendered — a list as its members, a structure among them as the form AWS prints one —
/// which is the value a clause stated at a collection member quotes and which no violation
/// carries. Nothing is re-checked here and neither half is bounded here: both are bounded
/// where those bounds are stated.
///
/// Everything per operation stops at the two things that genuinely are — the input SCHEMA
/// and the read of the request against it — so the rendering below is compiled once for the
/// service rather than once per operation.
fn refuse_invalid_input<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let protocol = svc.definition().protocol();
    let (violations, collections) = refusing_violations_with_rendered_collections_over::<Op>(
        protocol,
        req,
        MAX_RECORDED_POSITIONS,
        // The recorded refusals print a structure with every member its shape declares, an
        // unset one included, which is the form a server-side validation layer prints.
        PrintedStructures::MembersDeclared,
        // No collection this model nests carries an instant, so the modelled wire form is
        // the one rendering such a member could take.
        modelled_instant,
    );
    stated_refusal(protocol, Op::INPUT_SCHEMA, Op::NAME, violations, &collections)
}

/// The refusal response `violations` earn, stated the way this service states one.
///
/// `input_schema` is the schema they were collected against, which the element constraint
/// sets are read off, and `collections` the renderings that read of the request found, keyed
/// by the member path the walk reports each at.
fn stated_refusal(
    protocol: &dyn ServerHttpProtocol,
    input_schema: &'static Schema,
    operation: &'static str,
    violations: Vec<Violation>,
    collections: &HashMap<String, String>,
) -> Option<RtResponse> {
    if violations.is_empty() {
        return None;
    }
    let message = stated_message(input_schema, violations, collections)?;
    // The envelope AWS itself returns for a constraint failure, built from the member
    // path, the submitted value and the violated constraint — the same text the generic
    // 400 carried, now in the modelled member.
    let error = crate::ops::types::ValidationException {
        message: Some(message),
    };
    protocol
        .serialize_error(
            &error,
            &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_CODE,
            VALIDATION_EXCEPTION_STATUS,
        )
        // A modelled error that will not serialize leaves the request to the framework,
        // which refuses it in the generic envelope — the very divergence this gate
        // removes, so it is logged rather than passed over silently.
        .inspect_err(|error| {
            tracing::warn!(
                operation,
                %error,
                "the modelled ValidationException would not serialize; this refusal falls \
                 back to the framework's generic envelope"
            );
        })
        .ok()
}

/// The `Message` this service's `ValidationException` carries for `violations`.
///
/// Every clause, every member path, the requirement half and the envelope are the
/// framework's and the tree's shared renderer's; the four renderings this validator makes
/// of its own (the module header lists them) are the three choices passed here, the swap
/// below, and the restoration the collecting walk already made. `None` for no violation at
/// all.
fn stated_message(
    input_schema: &'static Schema,
    violations: Vec<Violation>,
    collections: &HashMap<String, String>,
) -> Option<String> {
    let schemas = [input_schema];
    // A clause about the COLLECTION itself — its own `@length` — carries the framework's
    // count summary of it (`<n> items`), which no caller sent; the collection the request
    // did send is the rendering the same read collected, under that member's own path.
    let quoted: Vec<Violation> = violations
        .into_iter()
        .map(|violation| match collections.get(&violation.path) {
            Some(rendering) => quoting_the_submitted_collection(
                violation,
                SubmittedEcho::Rendered(rendering.clone()),
            ),
            None => violation,
        })
        .collect();
    aws_validation_refusal_over_collections_stating_quoting(
        &Refusal::Invalid(quoted),
        &schemas,
        // A member's own requirement names the expression the model declares.
        declared_expression,
        // A clause stated at a collection member quotes the collection the request sent.
        |collection| collections.get(collection).cloned(),
        // The set nested in such a clause states each element constraint as the MODEL
        // declares it, so it is read off the schema rather than requoted.
        |collection| declared_element_set(&schemas, collection),
        // A constraint broken by one of a MAP's values keeps the framework's own clause at
        // the entry: no recording of this service shows the map grouping.
        |_| None,
    )
    .map(|refused| refused.message)
}

/// The requirement a clause stated at `collection` nests: the element shape's whole declared
/// constraint set, with every expression as the model writes it.
///
/// `None` where the handed-over schemas declare no single element set for that member, which
/// leaves the clause to the shared renderer's own reading of the same schemas.
fn declared_element_set(schemas: &[&'static Schema], collection: &str) -> Option<String> {
    let requirements: Vec<String> = element_constraint_set(schemas, collection)?
        .into_iter()
        .map(requirement)
        .collect();
    Some(element_set_requirement(&requirements))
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
        // Put this service's input-validation gate in front of the modelled operation
        // the request names, so a value outside a constraint the model declares — or a
        // required member left out — is refused with the MODELLED `ValidationException`,
        // whose `Message` member carries the constraint envelope, instead of the
        // framework's generic 400 body. The gate then hands every request the model
        // accepts to the generated operation, which the routing table still owns; a
        // request that names no modelled operation resolves as it always did.
        let key = self.entry.protocol().routing_key(req).ok()?;
        Some(self.input_validation.get(key)?.as_ref())
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording. To state a refusal the way the emulated service states it,
        // replace this body with a `match refusal { .. }` that returns
        // `Some(Refused { code, message })` for the cases you reword and `None`
        // for the rest. Replace BOTH the code and the message: a client branches
        // on the code, so a message without its matching code is worse than
        // leaving both alone.
        let _ = refusal;
        None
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
    use std::collections::HashMap;

    use aws_smithy_schema_server::{Violation, ViolationKind};

    /// One pattern-constrained member of the operation whose input schema the rows below
    /// render against, with the expression the model declares for it.
    const UPDATE_CANARY_NAME_PATTERN: &str = r"^[0-9a-z_\-]+$";

    /// The message `stated_message` renders for `violations`, against `UpdateCanary`'s input
    /// schema and `lists` as the collections the request carried.
    fn stated(violations: Vec<Violation>, lists: &HashMap<String, String>) -> String {
        super::stated_message(
            crate::ops::types::UPDATE_CANARY_INPUT_SCHEMA,
            violations,
            lists,
        )
        .expect("a violation states a message")
    }

    /// A violation of `kind` at `path`, holding `value` as the walk stores it.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// A MEMBER's own `@pattern` requirement names the expression the MODEL declares,
    /// character for character.
    ///
    /// The rows are the forms a declared expression takes — with the whole-value pair, with
    /// a dollar the expression escapes before it, with one end anchored only, with neither,
    /// and with an alternation whose branches carry anchors of their own — the forms a
    /// rendering that reached into the text would each treat differently; here every one of
    /// them is quoted as written, whatever member broke it.
    #[test]
    fn a_member_requirement_names_the_expression_the_model_declares() {
        let cases: [(&str, &str, &str); 5] = [
            (
                "the whole-value pair",
                r"^[0-9a-z_\-]+$",
                r"^[0-9a-z_\-]+$",
            ),
            // An escaped dollar is a literal dollar the value has to contain, and the pair
            // that follows it stays as well.
            ("an escaped dollar, then the pair", r"^price\$$", r"^price\$$"),
            ("anchored at the start only", r"^arn:aws:", r"^arn:aws:"),
            ("anchored at neither end", r"[a-z]+", r"[a-z]+"),
            ("branches anchored of their own", "(^a$)|(^b$)", "(^a$)|(^b$)"),
        ];
        for (case, declared, quoted) in cases {
            let message = stated(
                vec![violation(
                    "name",
                    ViolationKind::Pattern(declared.to_string()),
                    "BAD NAME",
                )],
                &HashMap::new(),
            );
            let expected = format!(
                "1 validation error detected: Value 'BAD NAME' at 'name' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: {quoted}"
            );
            assert_eq!(
                message, expected,
                "case {case}: expected Message {expected:?}, got {message:?}"
            );
        }
    }

    /// A constraint broken by one of a LIST's elements is stated at the list member, quoting
    /// the collection the request carried and nesting the element shape's whole declared set
    /// — whose expressions stay as the MODEL writes them, exactly as a member's own
    /// requirement does.
    ///
    /// Two offending elements of one list, and two constraints of one element, are therefore
    /// one validation error about one member, which the second row pins.
    #[test]
    fn an_element_constraint_is_stated_at_its_list_with_the_models_own_expressions() {
        let location_set = "Member must satisfy constraint: [Member must have length less than \
                            or equal to 20, Member must have length greater than or equal to 1, \
                            Member must satisfy regular expression pattern: \
                            ^[a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-{0,1}[0-9]{0,1}$]";
        let quoted = "[us-abcdefghijklmnopqr, UP-1]".to_string();
        let lists = HashMap::from([("removeReplicaLocations".to_string(), quoted.clone())]);
        let cases: [(&str, Vec<Violation>); 2] = [
            (
                "one element over the element maximum",
                vec![violation(
                    "removeReplicaLocations.1.member",
                    ViolationKind::MaxLength(20),
                    "us-abcdefghijklmnopqr",
                )],
            ),
            (
                "two elements, two constraints",
                vec![
                    violation(
                        "removeReplicaLocations.1.member",
                        ViolationKind::MaxLength(20),
                        "us-abcdefghijklmnopqr",
                    ),
                    violation(
                        "removeReplicaLocations.2.member",
                        ViolationKind::Pattern(
                            r"^[a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-{0,1}[0-9]{0,1}$"
                                .to_string(),
                        ),
                        "UP-1",
                    ),
                ],
            ),
        ];
        for (case, violations) in cases {
            let message = stated(violations, &lists);
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at 'removeReplicaLocations' \
                 failed to satisfy constraint: {location_set}"
            );
            assert_eq!(
                message, expected,
                "case {case}: expected Message {expected:?}, got {message:?}"
            );
        }
    }

    /// A member's own requirement ENDS with the declared expression, so the anchors the
    /// model writes reach the client: the clause states the whole-value grammar the value
    /// was held to rather than the find inside it.
    #[test]
    fn a_member_requirement_keeps_the_anchors_the_model_declares() {
        let message = stated(
            vec![violation(
                "name",
                ViolationKind::Pattern(UPDATE_CANARY_NAME_PATTERN.to_string()),
                "BAD NAME",
            )],
            &HashMap::new(),
        );
        let tail = format!("pattern: {UPDATE_CANARY_NAME_PATTERN}");
        assert!(
            message.ends_with(&tail),
            "case update-canary-name: expected the clause to end {tail:?}, got {message:?}"
        );
    }

    /// The `shapes` object of the Smithy model this crate ships.
    fn shipped_model() -> serde_json::Map<String, serde_json::Value> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/smithy-model/com-amazonaws-synthetics-synthetics.json"
        );
        let text = std::fs::read_to_string(path).expect("this crate ships its Smithy model");
        let model: serde_json::Value =
            serde_json::from_str(&text).expect("the Smithy model is JSON");
        model
            .get("shapes")
            .and_then(serde_json::Value::as_object)
            .expect("a Smithy model has shapes")
            .clone()
    }

    /// Every operation the model declares has an input-validation gate.
    ///
    /// The gate set is written out by name in `input_validation_gates` — the operation
    /// TYPE is what names the input shape and its schema, and the erased routing table
    /// cannot hand that back — so this is what keeps the two in step: an operation added
    /// to the model (and so to `src/ops/`) without a gate would quietly go back to
    /// answering a constraint refusal in the framework's generic envelope, and this test
    /// fails naming it.
    #[test]
    fn every_modeled_operation_has_an_input_validation_gate() {
        let shapes = shipped_model();
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape.get("type").is_some_and(|kind| kind == "operation"))
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            !operations.is_empty(),
            "the model declares no operations, so this test proves nothing"
        );
        let gates = super::input_validation_gates::<engine::InMemoryEngine>();
        for operation in &operations {
            assert!(
                gates.contains_key(*operation),
                "operation {operation} has no input-validation gate, so a request that \
                 violates its model would be refused without the modelled Message"
            );
        }
        assert_eq!(
            gates.len(),
            operations.len(),
            "the gate set and the model's operations must match exactly, got {} gates for \
             {} operations",
            gates.len(),
            operations.len()
        );
    }

}
