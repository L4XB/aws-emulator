// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-acm-certificatemanager` service: how it claims requests and how it words the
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
//!   request's resolved route key against this service's signing name. EDITED HERE: it
//!   also claims a request addressed to this service's ACME surface (see "The ACME HTTP
//!   surface" below).
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. EDITED HERE: a request to a published ACME URL that presents a SigV4
//!   credential is named as an operation, so the router verifies that credential before
//!   anything is served. Every other request resolves through this service's own routing
//!   table (see "The audit leg" below).
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. EDITED HERE: that is what an unsigned ACME client's
//!   request to a published ACME URL is, by construction, and this is where it is
//!   served. Anything else keeps the protocol-correct default (awsJson -> 404).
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
//! ## The audit leg
//!
//! Every control-plane API call of an account is a management event of CloudTrail's event
//! history, which is a property of SERVING a call rather than of any one operation. So the
//! generated entry is answered through the shared recording wrapper
//! ([`management_events`]): the ROUTING TABLE it hands the router holds the same modelled
//! operations under the same keys, each wrapped so the call it serves is recorded in the
//! account's log where CloudTrail's `LookupEvents` reads it. Nothing model-derived changes —
//! identity, protocol and every error renderer are the generated entry's own.
//!
//! ## The ACME HTTP surface
//!
//! ACM publishes two kinds of hostname. The CONTROL plane is
//! `acm.<region>.amazonaws.com`, whose first label names the service, and that is what
//! the framework's route key resolves. Beside it, every managed ACME endpoint is given
//! a URL on the Region's ACME ENROLLMENT host,
//! `acm-acme-enroll.<region>.<zone>` ([`crate::state::acme_endpoint_url`]),
//! which is the URL `AcmeEndpoint$EndpointUrl` hands an ACME client and the address
//! that client is configured with. A request to it has to reach THIS service rather
//! than the control-plane resolver, which cannot name a service from the enrollment
//! label and answers `404 UnknownService` — for a URL this service handed out.
//!
//! A caller that reached this emulator resolves no hostname of AWS's, so what it is
//! announced is an ADDRESS of this emulator: the `host:port` this emulator serves that
//! surface at ([`crate::state::announced_acme_authority`]), which is what an ACME client
//! that dials the advertised URL verbatim can open a connection to.
//!
//! Three seams carry it, and nothing else changes:
//!
//! - [`Service::can_handle`] also claims a request addressed to that surface
//!   ([`acme_http::AcmeHttpSurface::claims_parts`]), which is what routes it here at all.
//! - [`Service::override_routing_error`] serves the request that presents no AWS
//!   credential. An ACME client holds none, and an ACME interaction names no modelled
//!   operation by construction, so the router reaches exactly this seam for it — BEFORE
//!   SigV4 authentication, which is what lets an ACME client be answered at all. What
//!   AUTHENTICATES such a request is the credential the protocol itself carries, checked
//!   by the surface and not by the router: every interaction that reads or writes stored
//!   state is a JWS `POST`, and [`acme_http`] verifies its signature against the account
//!   key (the embedded JWK of a registration, else the key the named account registered
//!   with), rejects a `kid` naming another account, rejects a `url` header addressing
//!   another resource, and spends the single-use nonce — all before any state is created
//!   or returned. Only the two resources RFC 8555 defines as unauthenticated are answered
//!   without a credential: the directory and a fresh nonce, which carry no account state.
//! - [`Service::override_operation`] serves the request that DOES present a SigV4
//!   credential, through the same [`acme_http::AcmeHttpSurface`]. The router
//!   authenticates whatever it names an operation for, so naming one here is what puts
//!   the emulator's own signature verification in front of a credentialed request to a
//!   published URL — the same verification a control-plane request gets, rather than a
//!   second signature check written into this service.
//!
//! What is served on that surface — the RFC 8555 directory, a fresh nonce, the
//! `newAccount` registration and an account's own resource, and a `501` problem document
//! for the JWS interactions this emulator cannot perform — is documented in
//! [`acme_http`]; the envelope those interactions arrive in is read by [`acme_jws`].

pub mod acme_http;
pub mod acme_jws;
pub mod acme_role_trust;
pub mod authorization;
pub mod inventory_scope;
pub mod management_events;
mod acme_refusals;
mod clause_values;
mod declared_patterns;
mod enum_value_sets;
mod inventory_refusals;
mod stated_refusals;

use service_common::audited_operation::AuditedDefinition;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ::aws_smithy_schema_server::constraints::{
    ElementConstraintsTrait, EnumTrait, LengthTrait, PatternTrait, RangeTrait,
};

/// The error code this service answers an input-constraint violation with: the
/// modeled `ValidationException` (`@httpError 400`, `com.amazonaws.acm#ValidationException`),
/// which is also the code the framework's own refusal renderer picks. Restated
/// here because `override_refusal` replaces the code and the message together,
/// and a message without its matching code is worse than leaving both alone.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How the layer serving ACM's CERTIFICATE and tag operations names the subject of a
/// constraint clause about a position the request carried a value at: the POSITION in the
/// input that failed, and nothing else.
///
/// The phrase is FIXED text — the member path is the only part of such a clause that comes
/// from the request, so a refusal of one of those operations reports WHICH position failed
/// and never echoes the text that arrived there, whichever member carried it (an identifier, a
/// token, a tag key or value, a value outside an enum's set) and whether the walk kept the
/// caller's bytes or a bounded rendering of its own (a collection's element count, a
/// document, a value past its echo ceiling). A position with no text rendering at all
/// states no value ([`VALUELESS_SUBJECT`], [`clause_values`]), and a member the request
/// never sent reads as absent ([`ABSENT_SUBJECT`]), there being no position in the request
/// to report on. The ACME operations are served by the layer whose clause quotes that text,
/// and the Certificate inventory operations by the one that states a position in a shorter
/// phrase of its own ([`StatedBy`], [`quoted_subject`], [`INVENTORY_SUBJECT`]).
const SUBJECT: &str = "Value of the input at";

/// How the subject reads when the member was ABSENT, which is the cross-service
/// rule `services/common/src/validation.rs` states ("an ABSENT member keeps
/// `Value null at '<path>' …`"): there is no submitted value to withhold, and the
/// `null` is a fact of the request's SHAPE rather than a rendering of anything the
/// caller sent.
const ABSENT_SUBJECT: &str = "Value null at";

/// How the subject reads when the request DID carry a value at the position and there is
/// no submitted TEXT of it to state: `Value`, then the position, with NOTHING standing in
/// for the value — neither the submitted text nor a placeholder token.
///
/// Two positions read this way, for the one reason. A `@sensitive` member's value is
/// withheld by the validating walk itself, and a BLOB has no text rendering at all — the
/// walk records its byte count, which is the size of what arrived and no part of it
/// ([`clause_values`]). The member's TYPE decides it, not its `@sensitive` trait: both
/// blob members of one operation read alike.
///
/// A value stated this way is not an absent member ([`ABSENT_SUBJECT`]): the request
/// carried a value there, so stating `null` of it would report a different request than
/// the one that was made.
const VALUELESS_SUBJECT: &str = "Value at";

/// How the layer serving ACM's organization-scoped Certificate INVENTORY operations names
/// the subject of a constraint clause about a position the request carried a value at:
/// `Value`, then the POSITION, and nothing else — the same phrase both other layers state a
/// position with no submitted text at ([`VALUELESS_SUBJECT`]), which is why the two read
/// alike.
///
/// FIXED text, for the reason [`SUBJECT`] is: the member path is the only part of such a
/// clause that comes from the request. That the inventory surface words it this way and the
/// certificate surface words the same violation `Value of the input at` is a fact of the
/// OPERATION ([`StatedBy`], [`inventory_refusals`], which files that membership).
const INVENTORY_SUBJECT: &str = "Value at";

/// WHICH of this service's validation layers is wording a clause, which is what decides
/// whether that clause states the value the request carried at the position it names.
///
/// ACM's surface is served by three of them, and their refusals are not worded alike. The
/// CERTIFICATE and tag operations state the position alone ([`SUBJECT`]) — their recorded
/// refusals carry no part of the value, whichever member it arrived at (a certificate or
/// resource ARN, an idempotency token, a tag key or value, a value outside an enum's set, a
/// collection past its bound). The ACME operations — the managed-ACME-server surface added
/// beside them, which this crate serves through the same codegen — are validated by the
/// standard server-side layer in front of them, whose clause QUOTES the rejected value in
/// single quotes ([`quoted_subject`]). The organization-scoped Certificate INVENTORY
/// operations state the position alone too, in that surface's own shorter phrase
/// ([`INVENTORY_SUBJECT`]). So which layer refused, and not which member carried the value or
/// what type it has, is what the forms discriminate; the positions with no submitted text to
/// state ([`VALUELESS_SUBJECT`]) and the members the request never sent ([`ABSENT_SUBJECT`])
/// read the same under all three, there being no value to quote.
///
/// A refusal reaches the wording seam with the violations alone and NOT the operation they
/// came from, so the layer is chosen where the operation IS known: an ACME or inventory
/// operation is served wrapped ([`stated_refusals`], over the membership [`acme_refusals`]
/// and [`inventory_refusals`] file), which words its own refusals before the centralized
/// walk is reached, and everything else keeps [`Service::override_refusal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatedBy {
    /// The certificate and tag operations' layer: the position alone ([`SUBJECT`]).
    Certificates,
    /// The ACME operations' layer: the position and the value that arrived there
    /// ([`quoted_subject`]).
    Acme,
    /// The Certificate inventory operations' layer: the position alone, in that surface's
    /// own phrase ([`INVENTORY_SUBJECT`]).
    Inventory,
}

impl StatedBy {
    /// The subject of a clause of this layer about a position the request carried a value
    /// at, where `stored` is the text the validating walk recorded for that position: the
    /// value in single quotes for the quoting layer, the position alone for the two layers
    /// that state no part of it.
    fn position_subject(self, path: &str, stored: &str) -> String {
        match self {
            Self::Certificates => withheld_subject(path),
            Self::Acme => quoted_subject(path, stored),
            Self::Inventory => inventory_subject(path),
        }
    }

    /// The subject of a clause of this layer about a COLLECTION the request carried values
    /// at: the position alone under every layer, there being no one submitted text of the
    /// collection's own to quote — stated in each layer's own phrase for a position.
    fn collection_subject(self, path: &str) -> String {
        match self {
            Self::Inventory => inventory_subject(path),
            Self::Certificates | Self::Acme => withheld_subject(path),
        }
    }
}

/// The requirement one violation states, as ACM phrases it.
///
/// The requirement half and the unanchored `@pattern` below are two of the rules
/// `services/common/src/validation.rs` lists as still to migrate into it (its
/// "Still to migrate here (staged, not yet wired)" section): that module is
/// declared, but it owns only which value a clause echoes, not these, so they are
/// inlined here as they are in the other service crates that word their own
/// refusals. The migration that moves them there owns this copy too. (Which value a
/// clause echoes is this service's own question, answered per POSITION — see
/// [`clause_values`].)
///
/// Returns `None` for a violation class this service has no wording for, which
/// lets [`constraint_envelope`] decline the whole refusal and keep the
/// framework's wording rather than invent a sentence for it ([`ViolationKind`]
/// is `#[non_exhaustive]`, so a class can be added upstream).
fn requirement(kind: &ViolationKind) -> Option<String> {
    Some(match kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => {
            format!("Member must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => {
            format!("Member must have length less than or equal to {max}")
        }
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        // The requirement reported is the expression the WHOLE value must match,
        // which is not the one the model declares: a `@pattern` is a FIND, so an
        // end the model anchors loses its `^` / `$` and an end it leaves open
        // admits any run of characters. Rendered by the cross-service owner of
        // that dialect, so a client re-validating locally with the expression it
        // read out of the message applies the one this service advertises.
        ViolationKind::Pattern(pattern) => format!(
            "Member must satisfy regular expression pattern: {}",
            ::service_common::validation::whole_value_expression(pattern)
        ),
        // A "value set" is just that: the requirement is WHICH values the model
        // allows. The ORDER they are listed in is the service's own rather than
        // the model's — see [`enum_value_set`].
        ViolationKind::EnumValue(allowed) => enum_value_set(allowed),
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    })
}

/// The requirement an enum violation states: WHICH values the model allows, listed in
/// the order ACM states that enum's set in.
///
/// That order is a property of the SERVICE and not of the model — it is neither the
/// model's declaration order nor a sort of the values — so an enum this service
/// publishes an order for ([`enum_value_sets::published_order`]) is stated in it,
/// whichever member carried the value and whichever seam built the clause. A set no
/// order is published for is stated as it was presented, which is the only order the
/// emulator has a source for.
fn enum_value_set<S: AsRef<str>>(allowed: &[S]) -> String {
    let presented: Vec<&str> = allowed.iter().map(AsRef::as_ref).collect();
    let values: &[&str] = match enum_value_sets::published_order(&presented) {
        Some(published) => published,
        None => &presented,
    };
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// The whole `ValidationException` message for an enum violation a HANDLER found
/// itself, at a member the framework's validating walk does not reach — a value
/// sitting directly on a union member, which that walk does not descend into.
///
/// Built from the same subject, the same requirement and the same envelope as a
/// refusal the framework raised, so one violation class reads as one message
/// whichever of the two refused the request: the position that failed and nothing of
/// the value that arrived there ([`withheld_subject`]), and the value set in the order
/// this service states it in ([`enum_value_set`]).
///
/// The withheld subject because the one handler that words this refusal is a CERTIFICATE
/// operation's (`SearchCertificates`' filter statement), whose layer states the position
/// alone ([`StatedBy::Certificates`]); an ACME operation's refusals are worded by the
/// other layer ([`stated_refusals`]) and never reach here.
///
/// `path` is the member path of the position that failed, in the wire spelling a clause
/// names it with ([`lower_camel`] per step, dot-joined from the input root), which is
/// the spelling the framework's own walk writes.
pub(crate) fn enum_value_refusal(path: &str, allowed: &[&str]) -> String {
    one_error_envelope(&format!(
        "{} failed to satisfy constraint: {}",
        withheld_subject(path),
        enum_value_set(allowed)
    ))
}

/// The whole `ValidationException` message for a collection outside a `@length` bound the
/// model declares, found by a HANDLER at a member the framework's validating walk does not
/// reach — a list sitting directly on a union member, which that walk does not descend into.
///
/// Built from the same subject, the same requirement and the same envelope as a refusal the
/// framework raised, exactly as [`enum_value_refusal`] states its sibling class, and under
/// the certificate surface's wording for the same reason: the one handler that words it is a
/// CERTIFICATE operation's (`SearchCertificates`' filter statement).
///
/// `bound` is the violation class naming which end of the declared bound the collection fell
/// outside, so the requirement comes from the one place this service words requirements
/// ([`requirement`], which words both ends of a `@length`).
pub(crate) fn length_bound_refusal(path: &str, bound: &ViolationKind) -> String {
    one_error_envelope(&format!(
        "{} failed to satisfy constraint: {}",
        withheld_subject(path),
        requirement(bound).unwrap_or_default()
    ))
}

/// The `ValidationException` message for an ARN input member that names a resource of
/// ANOTHER account.
///
/// A cross-account ARN is a fact about the REQUEST rather than about the store, so ACM
/// states it as a verdict on the ARN the request carried: an ARN of the caller's own
/// account was expected and one of another account arrived. ACM states that verdict in
/// the envelope it words every identifier-validation refusal in — a resource identifier
/// of some KIND failed to validate, then the verdict on it — so the sentence is
/// member-scoped: the one part that comes from the request is the resource TYPE the
/// offending ARN carries ([`crate::state::acm_arn_resource_noun`]), which is what says
/// WHICH identifier member of a multi-ARN request was rejected. Nothing else from the
/// request or the store appears, so a refusal cannot echo a caller's own ARN or account
/// back, or say whether a record with that id exists.
///
/// Rendered here once, so every operation that states this verdict in the
/// identifier-scoped envelope answers the same sentence about its own member. The ONE
/// operation whose recorded refusal words the same verdict differently
/// ([`cross_account_arn_in_request_refusal`]) states it there instead: the envelope is a
/// property of the operation that refuses rather than of the service.
pub(crate) fn cross_account_arn_refusal(arn: &str) -> String {
    format!(
        "Resource identifier for {} has a validation error: Same account ARN expected but got \
         cross-account ARN",
        crate::state::acm_arn_resource_noun(arn)
    )
}

/// The `ValidationException` message `GetAcmeExternalAccountBindingCredentials` states that
/// same verdict with: ACM words that operation's cross-account refusal as a verdict on the
/// ARN the request carried — "Invalid ARN in request: " followed by the verdict — rather than
/// in the identifier-scoped envelope its sibling operations word it in
/// ([`cross_account_arn_refusal`]).
///
/// The sentence is WHOLLY fixed text: no account id, no ARN, no resource type and no id, so
/// this refusal discloses nothing of the identifier it rejected and nothing about whether a
/// record with that id exists — the account is judged before the store is read.
pub(crate) fn cross_account_arn_in_request_refusal() -> String {
    "Invalid ARN in request: Same account ARN expected but got cross-account ARN".to_string()
}

/// The subject a clause about `path` opens with, decided by what the request carried
/// there.
///
/// * nothing at all — the absent-member form ([`ABSENT_SUBJECT`]);
/// * a value with no text rendering, a blob's ([`clause_values`]) — the position with no
///   value stated ([`VALUELESS_SUBJECT`]);
/// * anything else — the position alone ([`SUBJECT`]), whatever the walk recorded there.
///
/// A `@sensitive` member's value is withheld by the validating walk itself (it records the
/// violation without it), so this never has one to quote: that redaction is the
/// framework's and is not undone here — it reads as the valueless subject
/// ([`VALUELESS_SUBJECT`]) rather than as an absent member, since the request did carry a
/// value there.
fn clause_subject(path: &str, violation: &Violation, stated_by: StatedBy) -> String {
    if violation.sensitive {
        return valueless_subject(path);
    }
    let Some(stored) = violation.value.as_deref() else {
        return absent_subject(path);
    };
    match clause_values::stated_value(path, stored) {
        clause_values::StatedValue::Valueless => valueless_subject(path),
        clause_values::StatedValue::PositionOnly => stated_by.position_subject(path, stored),
    }
}

/// The subject of a clause about a member the request never sent ([`ABSENT_SUBJECT`]).
fn absent_subject(path: &str) -> String {
    format!("{ABSENT_SUBJECT} '{path}'")
}

/// The subject of a clause that states the position alone ([`SUBJECT`]).
fn withheld_subject(path: &str) -> String {
    format!("{SUBJECT} '{path}'")
}

/// The subject of a clause about a position the request carried a value at that has no
/// submitted text to state — a blob, or a `@sensitive` member ([`VALUELESS_SUBJECT`]).
fn valueless_subject(path: &str) -> String {
    format!("{VALUELESS_SUBJECT} '{path}'")
}

/// The subject of a clause that states the position alone in the phrase the INVENTORY
/// layer words one in ([`INVENTORY_SUBJECT`]).
fn inventory_subject(path: &str) -> String {
    format!("{INVENTORY_SUBJECT} '{path}'")
}

/// The subject of a clause that states the position AND the value the request carried there,
/// in single quotes — the form the layer serving this service's ACME operations words a clause
/// in ([`StatedBy::Acme`]).
///
/// `value` is the text the validating walk recorded for that position, which for a member with
/// a submitted text of its own is the bytes the caller sent: the whole of them, since a value
/// that broke a bound this service declares is shorter than the ceiling one clause may quote
/// (`service_common::validation::MAX_RESTORED_ECHO`, far above every `@length` maximum this
/// model declares on a member with a text rendering).
fn quoted_subject(path: &str, value: &str) -> String {
    format!("Value '{value}' at '{path}'")
}

/// Render one constraint violation the way the layer `stated_by` names states it: the input
/// position that failed and the requirement it failed ([`clause_subject`]).
fn constraint_clause(violation: &Violation, stated_by: StatedBy) -> Option<String> {
    let requirement = requirement(&violation.kind)?;
    // A failure of the collection's own ELEMENT is reported against the
    // collection member, with the element's constraint SET nested — the position a
    // caller fixes is the collection it sent, the index inside it is not part of the
    // requirement the model declares on the element, and the requirement stated is
    // everything that element has to satisfy rather than only the clause this one
    // value tripped over. An element set the model does not describe for that member
    // (a list nested inside a structure, an element with no constraints of its own)
    // keeps the single violated requirement, which is never wrong.
    //
    // Such a clause states the position alone, under EVERY layer: the position it names is
    // the COLLECTION, which the request carried many values at rather than the one this
    // violation was recorded for, so there is no submitted text of that position's own to
    // quote.
    let (subject, requirement) = match collection_element(&violation.path) {
        Some(collection) => (
            match (violation.sensitive, &violation.value) {
                // A sensitive element's value is withheld, not absent: the collection
                // carried one, so the clause states the position with no token for it.
                (true, _) => valueless_subject(collection),
                (false, Some(_)) => stated_by.collection_subject(collection),
                (false, None) => absent_subject(collection),
            },
            format!(
                "Member must satisfy constraint: [{}]",
                element_constraint_set(collection).unwrap_or(requirement)
            ),
        ),
        None => (
            clause_subject(&violation.path, violation, stated_by),
            requirement,
        ),
    };
    Some(format!(
        "{subject} failed to satisfy constraint: {requirement}"
    ))
}

/// Every constraint the element shape of the top-level list member `name` declares, in
/// the order ACM lists them, or `None` when this service's model describes no element
/// constraint set for it.
///
/// Read off the model-derived schema: codegen attaches a collection member's element
/// constraints to that member as an [`ElementConstraintsTrait`], which is where the
/// validating walk reads them too, so this cannot state a bound the walk does not
/// enforce. The order is the one ACM reports: the length maximum, the length minimum,
/// the numeric bounds, the pattern, the value set, and last that an element must not be
/// null — which every element shape requires and no trait records.
///
/// Resolved by member NAME across every operation input, because `override_refusal` is
/// handed the violations and not the operation they came from (`Refusal::Invalid`
/// carries no schema). A name two inputs declare with DIFFERENT element constraints is
/// declined here rather than guessed at, so no refusal can state a bound the operation
/// being called does not enforce.
fn element_constraint_set(name: &str) -> Option<String> {
    if name.contains('.') {
        // Only a TOP-LEVEL list member can be resolved against an operation's input
        // schema: a member schema carries its own traits and not the members of the
        // shape it targets, so a list nested inside a structure is not reachable here.
        return None;
    }
    let mut resolved: Option<String> = None;
    for input in input_schemas() {
        let Some(traits) = input
            .members()
            .iter()
            .find(|member| {
                matches!(member.shape_type(), aws_smithy_schema::ShapeType::List)
                    && member
                        .member_name()
                        .is_some_and(|declared| lower_camel(declared) == name)
            })
            .and_then(|member| member.traits())
            .and_then(|traits| traits.get(&ElementConstraintsTrait::TRAIT_ID))
            .and_then(|wrapper| wrapper.as_any().downcast_ref::<ElementConstraintsTrait>())
            .map(ElementConstraintsTrait::inner)
        else {
            continue;
        };

        let mut kinds: Vec<ViolationKind> = Vec::new();
        if let Some(length) = traits
            .get(&LengthTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<LengthTrait>())
        {
            kinds.extend(length.max.map(ViolationKind::MaxLength));
            kinds.extend(length.min.map(ViolationKind::MinLength));
        }
        if let Some(range) = traits
            .get(&RangeTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<RangeTrait>())
        {
            kinds.extend(range.max.map(|max| ViolationKind::MaxValue(bound(max))));
            kinds.extend(range.min.map(|min| ViolationKind::MinValue(bound(min))));
        }
        if let Some(pattern) = traits
            .get(&PatternTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<PatternTrait>())
        {
            kinds.push(ViolationKind::Pattern(pattern.regex.to_string()));
        }
        if let Some(values) = traits
            .get(&EnumTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<EnumTrait>())
        {
            kinds.push(ViolationKind::EnumValue(
                values.values.iter().map(|value| (*value).to_string()).collect(),
            ));
        }
        // An element shape with no constraint of its own has no set to state: its
        // violations (a `@uniqueItems` failure, say, which bounds the LIST) keep their
        // own requirement.
        if kinds.is_empty() {
            continue;
        }
        kinds.push(ViolationKind::MissingRequiredMember);
        let stated: Vec<String> = kinds.iter().filter_map(requirement).collect();
        if stated.len() != kinds.len() {
            continue;
        }
        let stated = stated.join(", ");
        match &resolved {
            // Two inputs declaring this name with different element constraints: which
            // one is being validated is not knowable here, so neither is stated.
            Some(first) if *first != stated => return None,
            Some(_) => {}
            None => resolved = Some(stated),
        }
    }
    resolved
}

/// A numeric `@range` bound as a requirement states it: an integral bound without a
/// trailing `.0`, a fractional one with its decimals — the rendering the framework uses
/// for the same bound when it reports the violation itself.
fn bound(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// A member's name as a message path spells it, which is the spelling the validating
/// walk writes into a violation's path (`aws_smithy_schema_server::constraints::path`).
///
/// The one source of that spelling for this crate: a refusal a HANDLER words names its
/// position through here too, so a path a clause states is the WIRE path of the member
/// whichever seam refused the request, rather than the model's own casing.
pub(crate) fn lower_camel(member_name: &str) -> String {
    ::aws_smithy_schema_server::constraints::path::member(member_name)
}

/// Every operation input shape of this service, as the schemas codegen derives from the
/// Smithy model — the only runtime source for what a member declares. One entry per
/// operation file in `src/ops/` that HAS an input shape (`GetAccountConfiguration`
/// takes `Unit`, so it declares no member and has none).
///
/// An operation left out of it loses nothing but the composite element clause for its
/// own list members, and the suite in `tests/all/validation_message_rendering.rs`
/// asserts that clause on members of several of them.
fn input_schemas() -> [&'static aws_smithy_schema::Schema; 39] {
    use crate::ops::types;

    [
        types::ADD_TAGS_TO_CERTIFICATE_INPUT_SCHEMA,
        types::CREATE_ACME_DOMAIN_VALIDATION_INPUT_SCHEMA,
        types::CREATE_ACME_ENDPOINT_INPUT_SCHEMA,
        types::CREATE_ACME_EXTERNAL_ACCOUNT_BINDING_INPUT_SCHEMA,
        types::DELETE_ACME_DOMAIN_VALIDATION_INPUT_SCHEMA,
        types::DELETE_ACME_ENDPOINT_INPUT_SCHEMA,
        types::DELETE_ACME_EXTERNAL_ACCOUNT_BINDING_INPUT_SCHEMA,
        types::DELETE_CERTIFICATE_INPUT_SCHEMA,
        types::DESCRIBE_ACME_ACCOUNT_INPUT_SCHEMA,
        types::DESCRIBE_ACME_DOMAIN_VALIDATION_INPUT_SCHEMA,
        types::DESCRIBE_ACME_ENDPOINT_INPUT_SCHEMA,
        types::DESCRIBE_ACME_EXTERNAL_ACCOUNT_BINDING_INPUT_SCHEMA,
        types::DESCRIBE_CERTIFICATE_INPUT_SCHEMA,
        types::EXPORT_CERTIFICATE_INPUT_SCHEMA,
        types::GET_ACME_EXTERNAL_ACCOUNT_BINDING_CREDENTIALS_INPUT_SCHEMA,
        types::GET_CERTIFICATE_INPUT_SCHEMA,
        types::IMPORT_CERTIFICATE_INPUT_SCHEMA,
        types::LIST_ACME_ACCOUNTS_INPUT_SCHEMA,
        types::LIST_ACME_DOMAIN_VALIDATIONS_INPUT_SCHEMA,
        types::LIST_ACME_ENDPOINTS_INPUT_SCHEMA,
        types::LIST_ACME_EXTERNAL_ACCOUNT_BINDINGS_INPUT_SCHEMA,
        types::LIST_CERTIFICATES_INPUT_SCHEMA,
        types::LIST_CERTIFICATE_DOMAIN_VALIDATIONS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_CERTIFICATE_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::PUT_ACCOUNT_CONFIGURATION_INPUT_SCHEMA,
        types::REMOVE_TAGS_FROM_CERTIFICATE_INPUT_SCHEMA,
        types::RENEW_CERTIFICATE_INPUT_SCHEMA,
        types::REQUEST_CERTIFICATE_INPUT_SCHEMA,
        types::RESEND_VALIDATION_EMAIL_INPUT_SCHEMA,
        types::REVOKE_ACME_ACCOUNT_INPUT_SCHEMA,
        types::REVOKE_ACME_EXTERNAL_ACCOUNT_BINDING_INPUT_SCHEMA,
        types::REVOKE_CERTIFICATE_INPUT_SCHEMA,
        types::SEARCH_CERTIFICATES_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_ACME_DOMAIN_VALIDATION_INPUT_SCHEMA,
        types::UPDATE_ACME_ENDPOINT_INPUT_SCHEMA,
        types::UPDATE_CERTIFICATE_OPTIONS_INPUT_SCHEMA,
    ]
}

/// The collection member a violation belongs to, when the failing leaf IS one of
/// that collection's elements.
///
/// The validating walk names a list element `<collection>.<1-based index>.member`.
/// A path ENDING at that step is the element itself, so the clause is reported
/// against `<collection>`; a member reached THROUGH an element
/// (`tags.1.member.key`) is an input position of its own and is reported there.
///
/// The index must be an integer, which is what distinguishes a list step from a
/// map entry (`<member>.<caller-chosen key>.member` — see `path::entry` in
/// `vendor/smithy-schema-server/src/constraints.rs`). No ACM member targets a map
/// with a constrained value, so no caller key reaches here today; were one added,
/// a purely numeric key would be read as an index.
fn collection_element(path: &str) -> Option<&str> {
    let head = path.strip_suffix(".member")?;
    let (collection, index) = head.rsplit_once('.')?;
    let indexed = !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit());
    (indexed && !collection.is_empty()).then_some(collection)
}

/// The AWS envelope a single-clause refusal message carries.
fn one_error_envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// Where a clause about one input POSITION sits among the other clauses about that same
/// position, for a layer that states them by what each requirement is ABOUT rather than in
/// the order a validating walk happens to check the traits in.
///
/// A value can break several of one member's requirements at once (a string both outside a
/// `@length` bound and outside its `@pattern`), and the sequence those clauses are reported
/// in is part of the message a client matches. The two layers that rank them do not rank
/// them alike, and each recorded surface is consistent about its own order wherever two
/// clauses name one position:
///
/// * the CERTIFICATE and tag operations ([`StatedBy::Certificates`]) state the bound the
///   value went PAST first, then the FORM it had to have (the expression it must match, the
///   set it must be drawn from), then the bound it fell SHORT of;
/// * the Certificate INVENTORY operations ([`StatedBy::Inventory`]) state the FORM first and
///   the bounds behind it.
///
/// Positions themselves keep the order the request presented them in
/// ([`ordered_violations`]), so this only decides the sequence within one of them.
///
/// A class with no second clause to sit beside (an absent required member is a member's
/// only violation) takes the first rank, which no message can distinguish.
fn clause_rank(kind: &ViolationKind, stated_by: StatedBy) -> u8 {
    // Which rank the FORM of a value takes: ahead of every bound for the inventory surface,
    // behind the bound a value went past for the certificate one.
    let form = u8::from(stated_by != StatedBy::Inventory);
    match kind {
        // A bound the value went past.
        ViolationKind::MaxLength(_) | ViolationKind::MaxValue(_) => 1 - form,
        // The form the value had to have.
        ViolationKind::Pattern(_) | ViolationKind::EnumValue(_) | ViolationKind::UniqueItems => form,
        // A bound the value fell short of.
        ViolationKind::MinLength(_) | ViolationKind::MinValue(_) => 2,
        _ => 0,
    }
}

/// The violations of one refusal in the order the layer `stated_by` names states their
/// clauses.
///
/// The POSITIONS keep the order the validating walk reached them in — which is the order
/// the request presents its members in — under every layer. What the layers differ on is the
/// sequence of several clauses about ONE position: the certificate and tag operations' layer
/// and the inventory one each state those by what the requirement is about, in their own
/// order ([`clause_rank`]), while the layer in front of the ACME operations states them in
/// the order it checked them, which is the order the walk recorded ([`StatedBy`] — the
/// layers word their refusals differently, and this sequence is part of that).
///
/// A position is ranked by where it FIRST appears, so every clause about one member stays
/// together however many requirements that member broke, and a member that broke one
/// requirement keeps its place among the others. The ranks are read once into a map, so
/// ordering a refusal costs one pass over the violations however many of them the walk
/// recorded.
fn ordered_violations(violations: &[Violation], stated_by: StatedBy) -> Vec<&Violation> {
    let mut ordered: Vec<&Violation> = violations.iter().collect();
    if stated_by == StatedBy::Acme {
        return ordered;
    }
    let mut first_at: HashMap<&str, usize> = HashMap::with_capacity(violations.len());
    for (index, violation) in violations.iter().enumerate() {
        first_at.entry(violation.path.as_str()).or_insert(index);
    }
    ordered.sort_by_key(|violation| {
        let position = first_at
            .get(violation.path.as_str())
            .copied()
            .unwrap_or(violations.len());
        (position, clause_rank(&violation.kind, stated_by))
    });
    ordered
}

/// The `ValidationException` message for a refusal: the AWS envelope
/// (`N validation error(s) detected: `) over one clause per violation, in the
/// order ACM states them ([`ordered_violations`]), each clause worded by the layer
/// `stated_by` names ([`StatedBy`]).
///
/// Two violations on the ELEMENTS of one collection member state the SAME clause — the
/// member's whole element constraint set, reported at the member — so that clause is
/// stated once and the refusal counts one error, not one per element or per constraint
/// the elements tripped over.
///
/// `None` declines the whole refusal — see [`requirement`].
fn constraint_envelope(violations: &[Violation], stated_by: StatedBy) -> Option<String> {
    let mut clauses: Vec<String> = Vec::new();
    let mut stated: HashSet<String> = HashSet::new();
    for violation in ordered_violations(violations, stated_by) {
        let clause = constraint_clause(violation, stated_by)?;
        if stated.insert(clause.clone()) {
            clauses.push(clause);
        }
    }
    match clauses.len() {
        0 => None,
        1 => Some(one_error_envelope(&clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// The input position `RequestCertificate` carries the root hierarchy a certificate is to
/// be issued from at, in the spelling the validating walk writes a member path in.
///
/// The one position of this service's input surface at which a root hierarchy names what
/// to ISSUE from; the filter member `ListCertificates` selects on
/// (`rootHierarchyTypes.<index>.member`) names what to LIST, which is a value set rather
/// than an issuance rule, and keeps the constraint clause.
const ROOT_HIERARCHY_TYPE_POSITION: &str = "rootHierarchyType";

/// The refusal of a root hierarchy ACM accepts on the wire but issues no certificate
/// from, with the violations that are still to be worded as constraint clauses.
///
/// ACM takes a `RootHierarchyType` at the SHAPE whether or not a certificate can be issued
/// from it and judges it on the ISSUANCE rule — a hierarchy it does not issue from is
/// refused for that, naming the hierarchy asked for
/// ([`crate::state::unissuable_root_hierarchy_message`]), and not as a member that failed
/// an enum's value set. So a violation recorded at that one position
/// ([`ROOT_HIERARCHY_TYPE_POSITION`]) is taken OUT of the constraint clauses: it is no
/// part of what the shape refused, and it states the issuance rule only when nothing else
/// about the request's shape failed — a request with another member outside its own
/// declared bound never reaches the issuance rule at all.
///
/// The hierarchy the sentence names is the text the validating walk recorded at that
/// position, which that walk has already bounded, so a long value a caller sent cannot
/// grow the refusal it is answered with.
fn unissuable_root_hierarchy(violations: &[Violation]) -> (Option<String>, Vec<Violation>) {
    let unissuable = violations
        .iter()
        .find(|violation| {
            violation.path == ROOT_HIERARCHY_TYPE_POSITION
                && matches!(violation.kind, ViolationKind::EnumValue(_))
        })
        .and_then(|violation| violation.value.as_deref())
        .map(crate::state::unissuable_root_hierarchy_message);
    let rest: Vec<Violation> = violations
        .iter()
        .filter(|violation| {
            !(violation.path == ROOT_HIERARCHY_TYPE_POSITION
                && matches!(violation.kind, ViolationKind::EnumValue(_)))
        })
        .cloned()
        .collect();
    (unissuable.filter(|_| rest.is_empty()), rest)
}

/// The whole message this service answers a refused request with, worded by the layer
/// `stated_by` names: the semantic refusal of a root hierarchy ACM issues no certificate
/// from ([`unissuable_root_hierarchy`]), else the constraint envelope over what the shape
/// refused ([`constraint_envelope`]).
///
/// The ONE place a refusal's message is decided, so a request refused before any handler
/// ran reads the same whether it reached the wording seam
/// ([`Service::override_refusal`]) or the wrapper that states every constraint one request
/// broke ([`stated_refusals`]) — the two serve different operations of the same surface.
///
/// `None` declines the refusal, keeping the framework's own wording — see [`requirement`].
pub(crate) fn refusal_message(violations: &[Violation], stated_by: StatedBy) -> Option<String> {
    let (unissuable, rest) = unissuable_root_hierarchy(violations);
    match unissuable {
        Some(message) => Some(message),
        None => constraint_envelope(&rest, stated_by),
    }
}

/// The `com-amazonaws-acm-certificatemanager` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated [`ServiceDefinition`], routing through this service's AUDITED operations
    /// ([`management_events`]): the same modelled operation under the same key, each wrapped so
    /// the call it serves is recorded in the account's event history where CloudTrail's
    /// `LookupEvents` reads it. Every request the router resolves against this service reaches
    /// that table, so no modelled call of this service is served by a path that records
    /// nothing. The operations whose refusals this service words in a layer of its own
    /// ([`stated_refusals`], [`inventory_refusals`]) are rows of that same table, with the
    /// layer wrapped around the audited operation.
    entry: AuditedDefinition<crate::ServiceDefinition<Eng>>,
    /// Serves the ACME HTTP surface an ACME endpoint publishes — the wire its
    /// `EndpointUrl` advertises. Held on the service because
    /// [`Service::override_operation`] hands the router a BORROW of one of its own
    /// operations, and it owns the shared engine so every answer is computed from the
    /// same store the control-plane handlers write.
    acme_http: acme_http::AcmeHttpSurface<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`. The same
    /// engine builds the AUDITED table this service routes from ([`management_events`]),
    /// so a recorded call and the store it changed are the one engine's.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            acme_http: acme_http::AcmeHttpSurface::new(Arc::clone(&engine)),
            entry: AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                management_events::audited_table(&engine),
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
        // The model-derived half of this service — identity, protocol, and the default
        // error renderers — lives in the generated entry; the routing table the wrapper
        // around it answers with is that same entry's operations, served audited
        // ([`management_events`]). The router reads both through this one accessor. Do not
        // edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // A request whose resolved route key is this service's signing name is the
        // control plane, exactly as the framework's default claims it.
        if smithy_server_runtime::resolve_route_key(parts)
            .is_some_and(|key| key == self.entry.identity().signing_name())
        {
            return true;
        }
        // And a request addressed to this service's ACME surface — the enrollment host
        // this service PUBLISHES in an ACME endpoint's `EndpointUrl` for a caller that
        // resolves AWS's own hostnames, whose first label is not this service's signing
        // name, or the address this emulator SERVES that surface at. Neither can be named
        // by a route key. See the module docs: without this the router answers
        // `404 UnknownService` for a URL this service handed out.
        self.acme_http.claims_parts(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // A request to a published ACME URL that PRESENTS a SigV4 credential is named as
        // an operation, so the router verifies that credential's signature before
        // anything is served — the router authenticates only what it names an operation
        // for. A request carrying NO credential is left unnamed on purpose: it is
        // answered by `override_routing_error` below, which the router reaches before
        // authentication, so an ACME client — which holds no AWS credential at all —
        // still gets this service's own answer rather than the emulator's "sign this
        // request".
        if acme_http::carries_sigv4_credential(req) && self.acme_http.claims(req) {
            return Some(&self.acme_http);
        }
        // Everything else resolves through this service's own routing table — the AUDITED one
        // the definition above answers with, which holds every modelled operation of this
        // service, each under the key that table's own protocol resolves and each behind the
        // refusal-wording layer that serves its surface ([`management_events::audited_table`]).
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // It is reached for the CERTIFICATE and tag operations and for the inventory ones: an
        // ACME operation is served wrapped ([`stated_refusals`]), which words its own refusals
        // — quoting the value the request carried — before this walk is reached. WHICH of the
        // two layers left words this clause is a fact of the operation being served, which is
        // why it travels with the request ([`inventory_refusals::serving_layer`]); both state a
        // member-constraint failure against the INPUT POSITION that failed and the constraint
        // it failed, with nothing of the value that arrived there ([`SUBJECT`],
        // [`INVENTORY_SUBJECT`]) — a member the request did not send reads as absent instead
        // ([`ABSENT_SUBJECT`]) and a position with no text rendering
        // of its own states no value ([`VALUELESS_SUBJECT`],
        // [`clause_values`]). A `@pattern`
        // requirement names the expression without the model's `^` / `$`
        // anchoring, and an enum's value set is listed in the order this service
        // states that enum's values in. The code stays the modeled
        // `ValidationException` (HTTP 400), which is what the framework would have
        // answered; only the wording changes.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: refusal_message(violations, inventory_refusals::serving_layer())?,
            }),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated routing
        // table resolved it. An ACME interaction is exactly that case by construction:
        // it carries no `X-Amz-Target` and no modelled operation serves its path, and
        // an ACME client presents no AWS credential (`override_operation` names an
        // operation only for the credentialed ones), so this is where an unsigned
        // client's fetch of a published ACME URL is served. Anything else keeps the
        // framework's protocol-correct default (awsJson -> 404).
        //
        // Reaching this seam before SigV4 authentication is not reaching the store
        // unauthenticated: the credential of this protocol is the ACME account key, and
        // `acme_http` verifies the JWS of every interaction that touches stored state —
        // signature against that account's key, `kid` bound to the account addressed,
        // `url` bound to the resource addressed, and the single-use nonce spent — before
        // it reads or writes anything. The two resources answered with no credential are
        // the ones RFC 8555 defines as unauthenticated (the directory and a fresh nonce),
        // which disclose no account state.
        self.acme_http
            .claims(req)
            .then(|| self.acme_http.serve(req))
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
