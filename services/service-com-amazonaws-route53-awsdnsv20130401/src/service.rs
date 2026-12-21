// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-route53-awsdnsv20130401` service: how it claims requests and how it words the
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
//!   before any handler ran. Route 53 states such a refusal under the
//!   `InvalidInput` code its model declares, except where the value refused is
//!   one the service RESOLVES rather than one the request has to have; see the
//!   inline note on that method.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! ## The error envelope
//!
//! `override_operation` below claims every request the model's routing table resolves
//! and runs it through [`envelope::ErrorEnvelope`], which dispatches the modelled
//! operation unchanged and then finishes the response's error envelope: Route 53's
//! `<ErrorResponse>` names the request it answers (`RequestId`), which is a property of
//! the envelope rather than a member of any error shape the model declares. That
//! module's docs carry the rule; routing stays with the generated table, which the seam
//! reads rather than replaces.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

pub mod envelope;

/// WHERE this service reaches the ONE id a request is answered under — the shared facility
/// that decides it, the reader a handler takes it from and the reporters that state it.
pub mod request_correlation;

/// WHICH published API version a request was sent at, and how a request sent at an earlier
/// one reaches the operation that serves it.
pub mod api_version;

/// The codes this endpoint names the failures of request authentication — which its model
/// declares no shape for — handed to the shared restatement of them.
pub mod authentication_refusal;

/// Which requests this endpoint is the service of, for a request that names no service at
/// all: the rule an AWS REST front door attributes one by.
pub mod endpoint_claim;

/// The deletion-protection posture the single-zone read reports beside the zone, which is
/// a property of that document rather than a member of any shape the model declares.
pub mod deletion_protection;

/// The request-schema check every request this service serves passes through
/// before it is read: an element whose accepted values the schema enumerates, or
/// whose type bounds its length or fixes its shape, is held to that facet.
pub mod xml_schema;

/// The length of pagination token the CIDR collection listings ACCEPT, which the
/// model does not record: a token past it is refused before the request is read.
pub mod pagination_token_bound;

/// The CHANGES one `ChangeCidrCollection` request may carry: the count this API accepts,
/// and how a refusal states the submitted list back.
pub mod submitted_change_list;

/// The rule both of this service's composite-ADDRESS seams implement: the address is
/// resolved before the request's own shape is enforced on its parts.
pub mod resource_address;

/// The answer a traffic policy VERSION's address gives, for a version the constraint
/// walk would refuse before the lookup ever ran.
pub mod traffic_policy_version_address;

/// The field a refusal of a tag operation's resource id is stated at: the id field of
/// the resource TYPE the request names, rather than the path the framework walked to
/// the offending value.
pub mod tag_resource_id;

/// The field a refusal of an IDENTIFIER is stated at: the validation field token this
/// service publishes for the identifier type the member targets, rather than the member's
/// own name.
pub mod validation_field;

/// The answer a key-signing key's ADDRESS gives, for a name the constraint walk would
/// refuse before the lookup ever ran.
pub mod key_signing_key_address;

/// The value half a constraint clause quotes: the whole value the request carried, where
/// the framework's walk elided it.
pub mod quoted_values;

/// This front door's AUDIT leg: what this service contributes to the CloudTrail record of
/// every call it serves, and the routing table those audited operations are served from.
pub mod management_events;

/// Whether THIS endpoint authenticated the request it is serving, by verifying the signature
/// over the bytes its signed headers arrived with — the one class of request whose canonical
/// form the emulator's own verifier cannot build as the sender did.
pub mod sigv4_verification;

/// WHERE this endpoint records what the headers of the request it is serving carried: the bytes
/// a SigV4 signature covers, which the runtime-API copy of a request cannot carry.
pub mod sent_header_bytes;

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

use aws_smithy_schema_server::{Violation, ViolationKind};

/// The wire error code Route 53 refuses an input it cannot use with — the
/// `InvalidInput` (HTTP 400) its model declares, which is the code a client
/// branches on for every input-level refusal this service answers.
const INVALID_INPUT: &str = "InvalidInput";

/// The wire error code Route 53 refuses a change batch with once the request
/// itself has been read — `InvalidChangeBatch` (HTTP 400), whose own
/// documentation is a LIST of "error messages. Each error message indicates one
/// error in the change batch".
const INVALID_CHANGE_BATCH: &str = "InvalidChangeBatch";

/// The validation path of a record set's `Region`, as the framework spells a
/// member path (lowerCamel, dotted, with `member` for a step out of a
/// collection): `changeBatch.changes.<n>.member.resourceRecordSet.region`.
const RECORD_SET_REGION_PATH: &str = "resourceRecordSet.region";

/// The order this service states one enum's value set in, one row per enum.
///
/// The value SET is the model's and the CHECK is the framework's; only the ORDER
/// the sentence lists the set in is chosen here, because no model records it:
/// Route 53 states a value set in neither the model's declaration order nor
/// ascending order, so the row below is READ OFF an answer the service gave for a
/// value outside that set rather than computed from the model.
///
/// A row is matched by its value SET rather than by the member the clause names
/// (see [`stated_value_order`]), because the order is a property of the enum
/// SHAPE: every member targeting that enum, in any operation, is stated alike. An
/// enum with no row — every other enum this model declares — keeps the order the
/// value set arrived in, the model's declaration order, which is the only order
/// there is evidence for.
const STATED_VALUE_ORDERS: &[&[&str]] = &[
    // com.amazonaws.route53#RRType, the DNS record type a record set, a query and
    // a traffic policy are all typed by.
    &[
        "AAAA", "A", "SVCB", "CAA", "NS", "SOA", "TLSA", "SPF", "HTTPS", "MX", "PTR", "CNAME",
        "DS", "TXT", "SSHFP", "SRV", "NAPTR",
    ],
    // com.amazonaws.route53#HostedZoneTier, the tier a hosted zone is served at,
    // which the model declares as `STANDARD, ADVANCED`
    // (`smithy_query(query="shape",shape="HostedZoneTier")`) and this service
    // states the other way round.
    &["ADVANCED", "STANDARD"],
];

/// `allowed` in the order this service states that enum's value set in, or in the
/// order it arrived in when there is no stated order for it.
fn stated_value_order(allowed: &[String]) -> Vec<String> {
    match STATED_VALUE_ORDERS
        .iter()
        .find(|stated| is_same_set(stated, allowed))
    {
        Some(stated) => stated.iter().map(|value| (*value).to_string()).collect(),
        None => allowed.to_vec(),
    }
}

/// Whether two value sets hold the same values. An enum's values are unique by
/// definition, so equal lengths plus containment is set equality.
fn is_same_set(stated: &[&str], allowed: &[String]) -> bool {
    stated.len() == allowed.len()
        && stated
            .iter()
            .all(|value| allowed.iter().any(|candidate| candidate == value))
}

/// The `@pattern` expressions this service publishes EXACTLY as the model writes them,
/// anchors included, keyed by the expression because what a service publishes belongs to
/// the SHAPE and so holds for every member targeting it, in any operation and in whatever
/// binding carried the value.
///
/// ONE shape of this model is published that way: `com.amazonaws.route53#ChangeHistoryTimeBound`
/// (`smithy_query(query="shape",shape="ChangeHistoryTimeBound")`), the instant a change
/// history is bounded at, whose own refusals quote the whole-value form. Every other
/// expression of this model is published without the pair the model writes around it —
/// the CIDR collection's `UUID` is the one this model's other refusals are recorded
/// quoting that way — which is the rendering the shared reading drops.
const PUBLISHED_AS_DECLARED: &[&str] = &[concat!(
    r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])",
    r"T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{1,9})?",
    r"(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$"
)];

/// Every violation as this service states it: the framework's clause, with an
/// enum's value set listed in the order this service publishes it
/// ([`stated_value_order`]) and a `@pattern` requirement quoting the expression this
/// service PUBLISHES rather than the model's text.
///
/// A Smithy `@pattern` is a FIND, so the `^`/`$` a model writes around the whole
/// expression are how it makes the match total rather than part of the grammar a caller
/// has to satisfy, and Route 53 quotes the expression inside that pair — except for the
/// shapes it publishes with the pair ([`PUBLISHED_AS_DECLARED`]), which is reference data
/// about the shape because both forms are spelled `^…$` in the model.
/// [`service_common::validation::unanchored_unless_published_as_declared`] is the shared
/// home for both halves of that rendering. The CHECK always ran the model's pattern as
/// written; only the rendering drops the pair.
fn as_stated(violations: &[Violation]) -> Vec<Violation> {
    violations
        .iter()
        .map(|violation| match &violation.kind {
            ViolationKind::EnumValue(allowed) => Violation {
                path: violation.path.clone(),
                kind: ViolationKind::EnumValue(stated_value_order(allowed)),
                value: violation.value.clone(),
                sensitive: violation.sensitive,
            },
            ViolationKind::Pattern(regex) => Violation {
                path: violation.path.clone(),
                kind: ViolationKind::Pattern(
                    service_common::validation::unanchored_unless_published_as_declared(
                        regex,
                        PUBLISHED_AS_DECLARED,
                    ),
                ),
                value: violation.value.clone(),
                sensitive: violation.sensitive,
            },
            _ => violation.clone(),
        })
        .collect()
}

/// The regions a change batch was refused over, when THAT is what it was
/// refused over, in the order the batch named them.
///
/// `ResourceRecordSet$Region` is a modelled enum of Amazon EC2 Regions, so the
/// framework's constraint walk refuses a value outside that set before any
/// handler runs — but a region is something Route 53 RESOLVES while it
/// evaluates the batch, not a shape the request has to have: the region a
/// latency record set routes from is looked up, and a value that resolves to no
/// region fails that lookup rather than the request's shape. It is therefore
/// stated as a change-batch problem naming the region that could not be found,
/// and only when every refused value is one of those: a batch that also broke a
/// rule of its own shape is still a request fault.
fn unresolvable_regions(violations: &[Violation]) -> Option<Vec<String>> {
    let regions: Vec<String> = violations
        .iter()
        .filter(|violation| {
            matches!(violation.kind, ViolationKind::EnumValue(_))
                && violation.path.ends_with(RECORD_SET_REGION_PATH)
        })
        .filter_map(|violation| violation.value.clone())
        .collect();
    (!regions.is_empty() && regions.len() == violations.len()).then_some(regions)
}

/// The `com-amazonaws-route53-awsdnsv20130401` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: envelope::Route53Definition<Eng>,
    /// Finishes the error envelope of every response this service answers, and the
    /// single-zone read's own document. Held here because
    /// [`Service::override_operation`] hands back a borrow of it.
    envelope: envelope::ErrorEnvelope<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// Mounting this service also records it as the AUTHORITATIVE DNS of the engine's public
    /// hosted zones ([`crate::state::authoritative_dns::register_as_the_authoritative_dns`]):
    /// the address the name servers a zone is delegated to answer at, and what one of them
    /// answers a DNS message with, are this service's own, and a component of another crate that
    /// CARRIES such a query reads them out of that register rather than holding a copy of the
    /// zones.
    pub fn new(engine: Arc<Eng>) -> Self {
        crate::state::authoritative_dns::register_as_the_authoritative_dns(&*engine);
        Self {
            entry: envelope::Route53Definition::new(Arc::clone(&engine)),
            envelope: envelope::ErrorEnvelope::new(engine),
        }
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
        // The ONE seam this service is handed the request AS IT ARRIVED. What its headers
        // CARRIED is recorded here, because a signature covers the bytes they carried and the
        // runtime-API copy of the request holds its headers as text; and the verdict about
        // whether this endpoint authenticated the request itself is cleared, so no decision is
        // taken on a value another request recorded (see [`sigv4_verification`] and the shared
        // reading it delegates to).
        sent_header_bytes::remember(parts);
        sigv4_verification::forget();
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        if let Some(key) = smithy_server_runtime::resolve_route_key(parts) {
            return key == self.entry.identity().signing_name();
        }
        // A request that names NO service is still this endpoint's when its own method and
        // URI are a route this model binds: a `restXml` endpoint is addressed by its HTTP
        // route, and AWS decides which service answers a request before it reads anything
        // about a credential (see [`endpoint_claim`]). Without this, a request carrying no
        // credential scope reaches no service at all and is answered the router's
        // "no such service" 404 in an envelope no client of this service can read.
        endpoint_claim::claims_unattributed_modeled_route(parts, &self.entry)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every request the model's routing table resolves is served through the
        // envelope seam, which runs that same table entry and then finishes the
        // response's error envelope (see the module docs and `envelope`). A request the
        // table does NOT resolve is left alone, so naming no modelled operation is still
        // refused in front of the service — in the entry's own envelope, which
        // `envelope::Route53Definition` finishes the same way.
        let claimed = self.entry.routes(req);
        // And what this endpoint checks about a SigV4-SIGNED request that the layer underneath
        // cannot: the canonical form of a signed header's value, over the BYTES the header
        // arrived with. That layer is handed each value as TEXT, so a value carrying a byte
        // outside ASCII drops out of the canonical request it rebuilds and a correctly signed
        // request can never verify there. Only a request whose signature could be RECOMPUTED,
        // and whose signed values two readers canonicalise differently, is judged; everything
        // else keeps the answer the signature boundary gives it. The verdict is read by the
        // seams that state how the request is authenticated (`auth_schemes` and
        // [`envelope::Route53Definition::routing_table`]). See [`sigv4_verification`].
        if claimed {
            sigv4_verification::judge(req, self.entry.identity().signing_name());
        }
        claimed.then_some(&self.envelope as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal — a member
        // the shape requires that the request left out, or a value outside a
        // constraint the model declares (an enum's value set, a `@length` bound) —
        // to let this service state it in its own terms.
        //
        // Route 53's model declares ONE client-input error for an input it cannot
        // use: `InvalidInput`, HTTP 400 ("The input is not valid"), which every
        // operation that can refuse an input lists
        // (`smithy_query(query="operation",operation="ListHostedZones")`). It
        // declares no shape of any other name for that class — there is no
        // `ValidationException` in this model at all
        // (`smithy_query(query="shape",shape="ValidationException")` finds none) —
        // so the framework's generic code names an error no Route 53 client can
        // catch. Every refusal the model's own rules produce therefore comes back
        // under `InvalidInput`, whatever operation and member it was about.
        //
        // The MESSAGE is the one the framework already renders and the one the
        // service answers: the per-member envelope `N validation error(s)
        // detected: Value '<value>' at '<member path>' failed to satisfy
        // constraint: <requirement>`, built from the request. FOUR renderings
        // inside it are this service's rather than the framework's, because no
        // model records any of them — the order an enum's value set is listed in
        // ([`STATED_VALUE_ORDERS`]) and how a `@pattern` requirement is quoted
        // (both [`as_stated`]); the FIELDS a refusal of an id is stated at (the
        // validation field token of the identifier type a member targets,
        // [`validation_field`], and the id field of the resource type a tag
        // operation names, [`tag_resource_id`]); and the VALUE half a clause
        // quotes, which is the whole value the request carried
        // ([`quoted_values`]). Everything else about the envelope is taken from
        // the framework rather than restated here.
        //
        // The ONE exception is a value this service RESOLVES rather than one the
        // request has to have — see [`unresolvable_regions`].
        match refusal {
            Refusal::Invalid(violations) => {
                // A region that resolves to no Amazon EC2 Region is refused by
                // the region LOOKUP a change batch does, not by the request's
                // shape, so it is stated as the change-batch problem it is —
                // rendered as a list, in brackets, the way this service states
                // the problems of one batch.
                if let Some(regions) = unresolvable_regions(violations) {
                    let problems: Vec<String> = regions
                        .iter()
                        .map(|region| format!("Cannot find region '{region}'. No changes made."))
                        .collect();
                    return Some(Refused {
                        code: INVALID_CHANGE_BATCH.to_string(),
                        message: format!("[{}]", problems.join(", ")),
                    });
                }
                // Every rendering this service owns, applied to the framework's
                // own violations: the value half a clause quotes, the requirement
                // it states, and the field it is stated at. `None` when there are
                // no violations to state, which keeps the framework's own wording
                // rather than answering an empty message.
                let stated = quoted_values::stated(violations);
                let stated = as_stated(&stated);
                let stated = validation_field::stated(&stated);
                let stated = tag_resource_id::stated(&stated);
                Some(Refused {
                    code: INVALID_INPUT.to_string(),
                    message: aws_smithy_schema_server::envelope(&stated)?,
                })
            }
            // An unauthenticated caller is not an input problem at all, and this seam
            // cannot word it: it is handed the structural refusal alone — authentication
            // refused the caller — and never the layer's own verdict, so WHICH failure it
            // was is unreadable here. It is stated from that verdict in the definition
            // instead ([`authentication_refusal`], through the shared wrapper that owns the
            // rule), which is the one seam handed it.
            Refusal::Unauthenticated => None,
            // A refusal class this crate does not know about keeps the
            // framework's own wording (`Refusal` is `#[non_exhaustive]`).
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
}
