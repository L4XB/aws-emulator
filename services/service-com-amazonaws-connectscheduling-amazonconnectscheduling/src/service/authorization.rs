// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may use the Amazon Connect instance a request names — the decision
//! every operation of this service is served behind, taken before the operation reads or
//! writes anything.
//!
//! # The rule
//!
//! Every operation of this service addresses one Connect instance: `InstanceId` is a
//! `@httpLabel` of all six modelled URIs
//! (`/scheduling/instances/{InstanceId}/users/{UserId}/…`, `smithy_query(query="digest")`),
//! and nothing of this service's own state exists outside an instance. Amazon Connect owns
//! the instance registry — its `CreateInstance` is the only call that mints an instance id
//! and its `DeleteInstance` the only one that drops it — so this service RESOLVES the
//! identifier a request carries against that registry rather than keeping one of its own,
//! which is the rule [`::service_common::connect_instance_registry`] states for every
//! service whose operations require an instance.
//!
//! An identifier that resolves to no instance of the account is one the caller may not use,
//! and this service says so the way the model words it: `AccessDeniedException`
//! (`@error("client")` at `@httpError(403)`, member `Message` required,
//! `smithy_query(query="shape",shape="AccessDeniedException")`, bound to every operation as
//! a service-common error) carrying [`NOT_AUTHORIZED_FOR_INSTANCE`] — a FIXED sentence,
//! naming neither the identifier, nor the caller, nor the operation, so a refused caller
//! learns nothing about what the account holds. An instance the registry DOES hold is one
//! the caller may use, and the request is served.
//!
//! # Where the decision sits in the request's walk
//!
//! A request is decided in three steps, which is the order the recorded wire shows:
//!
//! 1. the modelled constraints this service judges ahead of the instance — a required member
//!    absent, a value outside an enumerated type's set, a string outside its declared pattern
//!    or length — are refused with the modelled `ValidationException` (400,
//!    [`super::validation`]), whether or not the instance resolves;
//! 2. the instance the request names is resolved, and a caller the account's registry does
//!    not authorize for it is refused as above;
//! 3. the operation runs.
//!
//! Two classes of violation are NOT judged in step 1, and are answered in step 3's place
//! instead once the instance has resolved ([`judged_before_the_instance`]): the instance
//! identifier's own clause, because that member is resolved rather than judged as a value,
//! and a numeric `@range` bound, because that bound is a rule about the value the operation
//! records.
//!
//! So this wrapper asks the framework's OWN collector
//! ([`::service_common::validation::refusing_violations`], which drives the protocol's
//! deserializer and `constraints::validate` over the built input — the same walk the
//! generated shim behind it runs) which members the request would be refused for, and states
//! the refusal of each class in its place. A request it does not refuse is served by the
//! operation the generated routing table already holds, so there is no second instance of any
//! operation and no second store.
//!
//! LOCK ORDER: the registry read takes Amazon Connect's store lock, holds no other while it
//! does, and is taken before any handler of this service locks its own store — the
//! one-directional cross-service read `registry_holds_instance` documents.

use std::marker::PhantomData;
use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::service_com_amazonaws_connect_amazonconnectservice::state as connect_state;
use ::service_common::connect_instance_registry::{
    connect_instance_refusal, ConnectInstanceRefusal, REGISTRY_UNAVAILABLE_MESSAGE,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service, Violation,
    ViolationKind,
};

use super::validation;
use crate::ops::types::{AccessDeniedException, InternalServerException, ValidationException};

/// What this service answers a caller that may not use the instance its request names.
///
/// FIXED text for the error class: it carries no identifier, no principal and no operation,
/// so every refusal of the class reads the same and a refused caller is told nothing about
/// what the account holds.
pub const NOT_AUTHORIZED_FOR_INSTANCE: &str =
    "Caller is not authorized to access the requested instance.";

/// The shape name a restJson1 client resolves the refusal's class from (`x-amzn-errortype`),
/// and the status the model gives that shape.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The same pair for the server fault a registry that cannot be read at all earns: the
/// existence question has no answer then, which is never a reason to treat the instance as
/// absent.
const INTERNAL_SERVER_CODE: &str = "InternalServerException";
const INTERNAL_SERVER_STATUS: u16 = 500;

/// The media type this restJson1 service renders an error in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The member every operation of this service names its instance by, as the model spells it.
const INSTANCE_MEMBER: &str = "InstanceId";

/// Which `/`-separated segment of a modelled URI carries that member: `instances` is the
/// second literal segment of all six routes (`/scheduling/instances/{InstanceId}/…`), so the
/// label is the third segment, 0-based index 2.
const INSTANCE_LABEL_SEGMENT: usize = 2;

/// The instance identifier a request carries, as the codec that deserializes the request
/// reads it: the `@httpLabel` segment of the URI with its percent escapes resolved, so the
/// ARN form (whose `:` and `/` travel encoded in one segment) reads as the ARN it is.
///
/// `None` for a path with no such segment, which is no route of this service.
#[must_use]
fn named_instance(path: &str) -> Option<String> {
    ::service_common::nth_path_segment(path, INSTANCE_LABEL_SEGMENT)
        .filter(|segment| !segment.is_empty())
        .map(::service_common::percent_decode_path_label)
}

/// Whether a violation is one this service judges AHEAD of the instance: every modelled
/// constraint except the two the recorded wire shows it does not look at until the instance
/// is resolved —
///
/// * the instance identifier's OWN clause, because that member is not judged as a value at
///   all: it is resolved, and an identifier of a form no instance could have is simply one
///   the account does not hold;
/// * a `@range` bound on a numeric member, because that bound is a rule about the value the
///   operation RECORDS, so it is judged with the operation's own values rather than ahead of
///   the caller's access to the instance.
///
/// Both are still refused — after the instance resolves, by the same modelled
/// `ValidationException` — so no violation goes unanswered.
#[must_use]
fn judged_before_the_instance(violation: &Violation) -> bool {
    if names_the_instance(violation) {
        return false;
    }
    !matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

/// Whether a violation is about the instance identifier itself.
///
/// The framework's boundary path spells the member the way the wire spells it and prefixes
/// nothing else at the top level, so the first step of the path is the member; it is
/// compared without regard to case because the path builder's spelling of a member is its
/// wire name's, which this model writes in the same letters.
#[must_use]
fn names_the_instance(violation: &Violation) -> bool {
    violation
        .path
        .split('.')
        .next()
        .is_some_and(|member| member.eq_ignore_ascii_case(INSTANCE_MEMBER))
}

/// What a request this gate does not let through is answered with.
enum Refusal {
    /// The request breaks a modelled constraint of its own, which is decided before the
    /// instance is resolved: the modelled `ValidationException`, stated by
    /// [`super::validation`].
    Invalid(Box<ValidationException>),
    /// The account holds no instance under the identifier the request names, so the caller
    /// may not use it: the modelled `AccessDeniedException`.
    NotAuthorized,
    /// The registry could not be read at all, so whether the caller may use the instance has
    /// no answer here: the modelled `InternalServerException`.
    RegistryUnavailable,
}

impl Refusal {
    /// This refusal on the wire, serialized through the SAME protocol a handler-returned
    /// error of the shape goes through, so a refusal taken in this layer and one taken in a
    /// handler are indistinguishable to a client.
    #[must_use]
    fn response(&self, protocol: &dyn ServerHttpProtocol) -> RtResponse {
        let (code, status, rendered) = match self {
            Self::Invalid(refusal) => (
                validation::VALIDATION_CODE,
                validation::VALIDATION_STATUS,
                protocol.serialize_error(
                    refusal.as_ref(),
                    &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                    validation::VALIDATION_CODE,
                    validation::VALIDATION_STATUS,
                ),
            ),
            Self::NotAuthorized => (
                ACCESS_DENIED_CODE,
                ACCESS_DENIED_STATUS,
                protocol.serialize_error(
                    &AccessDeniedException {
                        message: NOT_AUTHORIZED_FOR_INSTANCE.to_string(),
                    },
                    &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
                    ACCESS_DENIED_CODE,
                    ACCESS_DENIED_STATUS,
                ),
            ),
            Self::RegistryUnavailable => (
                INTERNAL_SERVER_CODE,
                INTERNAL_SERVER_STATUS,
                protocol.serialize_error(
                    &InternalServerException {
                        message: REGISTRY_UNAVAILABLE_MESSAGE.to_string(),
                        retry_after_seconds: None,
                    },
                    &crate::ops::types::SCHEMA_INTERNAL_SERVER_EXCEPTION,
                    INTERNAL_SERVER_CODE,
                    INTERNAL_SERVER_STATUS,
                ),
            ),
        };
        rendered.unwrap_or_else(|_| self.hand_built(code, status))
    }

    /// The one case the serializer can fail — a value it cannot render — answered as the
    /// refusal it is, carrying the three things a client branches on: the status, the shape
    /// in `x-amzn-errortype` and the prose member this service's model declares.
    #[must_use]
    fn hand_built(&self, code: &'static str, status: u16) -> RtResponse {
        let message = match self {
            Self::Invalid(refusal) => refusal.message.as_str(),
            Self::NotAuthorized => NOT_AUTHORIZED_FOR_INSTANCE,
            Self::RegistryUnavailable => REGISTRY_UNAVAILABLE_MESSAGE,
        };
        let body = ::serde_json::json!({ "Message": message });
        let mut response = RtResponse::new(
            StatusCode::try_from(status).expect("the status is a constant of this module"),
            SdkBody::from(body.to_string()),
        );
        response
            .headers_mut()
            .insert("content-type", JSON_CONTENT_TYPE);
        response.headers_mut().insert("x-amzn-errortype", code);
        response
    }
}

/// One modelled operation, served only for an instance the account holds.
///
/// Generic over the OPERATION, whose `INPUT_SCHEMA` and `NAME` are what the collector reads
/// the request with and what the served operation is looked up by, so this gate cannot drift
/// from the model; and over the engine type, which is what the registry is read through. One
/// instance per operation lives in `EmulatedService::gated`.
pub struct Gated<Op, Eng> {
    operation: PhantomData<fn() -> Op>,
    /// The SAME shared engine the generated entry threads into every operation, so the
    /// registry this reads is the one Amazon Connect's own handlers write.
    engine: Arc<Eng>,
}

impl<Op, Eng> Gated<Op, Eng> {
    /// Put one operation behind the instance decision.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            operation: PhantomData,
            engine,
        }
    }
}

impl<Op: Operation, Eng: Send + Sync + 'static> ErasedOperation for Gated<Op, Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped before anything is awaited:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across an await
            // would make this future non-`Send`.
            let refused = {
                let protocol = svc.definition().protocol();
                self.refusal(protocol, req, ctx)
                    .map(|refusal| refusal.response(protocol))
            };
            if let Some(response) = refused {
                return response;
            }
            // Nothing this gate refuses: the request is served by the operation the
            // generated table already holds — reached through that table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(Op::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this wrapper is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the MODEL says
        // for the operation it names, so authentication is decided by that operation.
        None
    }
}

impl<Op: Operation, Eng: Send + Sync + 'static> Gated<Op, Eng> {
    /// What this gate answers the request with, or `None` to serve it.
    ///
    /// Only the two steps that NEED the operation's type live here — reading the request with
    /// its schema, and reading the registry through this engine — so the decision itself is
    /// one body ([`decided`]) rather than a copy per operation.
    #[must_use]
    fn refusal(
        &self,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<Refusal> {
        let violations = validation::violations::<Op>(protocol, req);
        decided(ctx.parts().uri.path(), &violations, &|instance| {
            connect_state::registry_holds_instance(&*self.engine, instance)
        })
    }
}

/// The decision, over what the request carries and what the registry answered: the refusal
/// this request earns, or `None` to serve it.
///
/// `registry` is the read of Amazon Connect's instance registry, taken as a function so this
/// body names no engine type and is compiled once for every operation of this service.
#[must_use]
fn decided(
    path: &str,
    violations: &[Violation],
    registry: &dyn Fn(&str) -> Option<bool>,
) -> Option<Refusal> {
    let instance = named_instance(path)?;
    // What this service judges ahead of the instance is refused first, whether or not the
    // instance resolves (see [`judged_before_the_instance`]).
    let judged_first: Vec<Violation> = violations
        .iter()
        .filter(|violation| judged_before_the_instance(violation))
        .cloned()
        .collect();
    if let Some(refusal) = validation::boundary_exception(&judged_first) {
        return Some(Refusal::Invalid(Box::new(refusal)));
    }
    match connect_instance_refusal(registry(crate::state::resource_id(&instance))) {
        Some(ConnectInstanceRefusal::NoSuchInstance) => return Some(Refusal::NotAuthorized),
        Some(ConnectInstanceRefusal::RegistryUnavailable) => {
            return Some(Refusal::RegistryUnavailable)
        }
        None => {}
    }
    // The instance resolved and the caller may use it, so what is left to answer is the
    // request's own remaining values.
    validation::boundary_exception(violations).map(|refusal| Refusal::Invalid(Box::new(refusal)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the instance identifier is read off the one URI position every modelled route
    /// carries it at, as the codec reads it — so the ARN form, whose separators travel
    /// percent-encoded inside one segment, reads as the ARN it is.
    #[test]
    fn the_instance_is_read_off_the_label_the_routes_bind() {
        let arn = "arn:aws:connect:us-east-1:000000000000:instance/\
                   11111111-2222-3333-4444-555555555555";
        let encoded = arn.replace(':', "%3A").replace('/', "%2F");
        // (case, the request path, the identifier it names)
        let rows: &[(&str, String, Option<&str>)] = &[
            (
                "a create",
                "/scheduling/instances/11111111-2222-3333-4444-555555555555/users/u1/timeoffs"
                    .to_string(),
                Some("11111111-2222-3333-4444-555555555555"),
            ),
            (
                "a read of one request",
                "/scheduling/instances/11111111-2222-3333-4444-555555555555/users/u1/timeoffs/\
                 to-1"
                    .to_string(),
                Some("11111111-2222-3333-4444-555555555555"),
            ),
            (
                "a balance write",
                "/scheduling/instances/11111111-2222-3333-4444-555555555555/users/u1/\
                 timeoff-balances/vacation"
                    .to_string(),
                Some("11111111-2222-3333-4444-555555555555"),
            ),
            (
                "an approval addressed by the instance's ARN",
                format!("/scheduling/instances/{encoded}/users/u1/timeoffs/to-1/approve"),
                Some(arn),
            ),
            (
                "an identifier of no instance form at all",
                "/scheduling/instances/not-an-instance-id/users/u1/timeoffs".to_string(),
                Some("not-an-instance-id"),
            ),
            (
                "a path that names no instance",
                "/scheduling/instances".to_string(),
                None,
            ),
        ];
        for (case, path, expected) in rows {
            let named = named_instance(path);
            assert_eq!(
                named.as_deref(),
                *expected,
                "case {case:?}: expected the path to name {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: every modelled constraint this service judges ahead of the instance is refused
    /// before the caller's access to it is decided; the instance identifier's own clause and a
    /// numeric bound are not, so for those the decision is this gate's.
    #[test]
    fn the_identifiers_clause_and_a_numeric_bound_are_judged_after_the_instance() {
        // (case, the violation's path, its kind, whether it is judged before the instance)
        let rows: &[(&str, &str, ViolationKind, bool)] = &[
            (
                "another label's clause",
                "timeOffId",
                ViolationKind::Pattern("^[a-z0-9-]+$".to_string()),
                true,
            ),
            (
                "a body member absent",
                "approvalType",
                ViolationKind::MissingRequiredMember,
                true,
            ),
            (
                "a nested member outside its value set",
                "balance.unit",
                ViolationKind::EnumValue(vec!["MINUTES".to_string()]),
                true,
            ),
            (
                "a string member's length",
                "description",
                ViolationKind::MinLength(1),
                true,
            ),
            (
                "the identifier's own clause",
                "instanceId",
                ViolationKind::Pattern("^[a-f0-9]{8}$".to_string()),
                false,
            ),
            (
                "the identifier's own length",
                "instanceId",
                ViolationKind::MaxLength(250),
                false,
            ),
            (
                "a numeric member over its bound",
                "balance.value",
                ViolationKind::MaxValue("52560000".to_string()),
                false,
            ),
            (
                "a numeric member under its bound",
                "balance.value",
                ViolationKind::MinValue("-52560000".to_string()),
                false,
            ),
        ];
        for (case, path, kind, before) in rows {
            let violation = Violation {
                path: (*path).to_string(),
                kind: kind.clone(),
                value: None,
                sensitive: false,
            };
            let judged = judged_before_the_instance(&violation);
            assert_eq!(
                judged, *before,
                "case {case:?}: expected judged before the instance == {before}, got {judged}"
            );
        }
    }

    /// RULE: the decision is taken in one order — what this service judges ahead of the
    /// instance, then the caller's access to the instance, then the request's remaining values
    /// — and a registry that cannot be read at all is never read as "no such instance".
    #[test]
    fn the_decision_is_taken_in_one_order() {
        let path = "/scheduling/instances/11111111-2222-3333-4444-555555555555/users/u1/timeoffs";
        let absent = Violation {
            path: "approvalType".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let over_bound = Violation {
            path: "balance.value".to_string(),
            kind: ViolationKind::MaxValue("52560000".to_string()),
            value: None,
            sensitive: false,
        };
        /// One row: a case name, what the request breaks, what the registry answered, and the
        /// refusal the request earns.
        type Row = (&'static str, Vec<Violation>, Option<bool>, Option<&'static str>);
        let rows: &[Row] = &[
            (
                "a request the model admits, for an instance the account holds",
                Vec::new(),
                Some(true),
                None,
            ),
            (
                "a request the model admits, for an instance it does not",
                Vec::new(),
                Some(false),
                Some("AccessDenied"),
            ),
            (
                "a member absent, for an instance the account does not hold",
                vec![absent.clone()],
                Some(false),
                Some("Invalid"),
            ),
            (
                "a member absent, for an instance it holds",
                vec![absent.clone()],
                Some(true),
                Some("Invalid"),
            ),
            (
                "a numeric bound, for an instance the account does not hold",
                vec![over_bound.clone()],
                Some(false),
                Some("AccessDenied"),
            ),
            (
                "a numeric bound, for an instance it holds",
                vec![over_bound],
                Some(true),
                Some("Invalid"),
            ),
            (
                "a registry that cannot be read",
                Vec::new(),
                None,
                Some("RegistryUnavailable"),
            ),
            (
                "a member absent, with a registry that cannot be read",
                vec![absent],
                None,
                Some("Invalid"),
            ),
        ];
        for (case, violations, held, expected) in rows {
            let refused = decided(path, violations, &|_| *held);
            let named = refused.as_ref().map(|refusal| match refusal {
                Refusal::Invalid(_) => "Invalid",
                Refusal::NotAuthorized => "AccessDenied",
                Refusal::RegistryUnavailable => "RegistryUnavailable",
            });
            assert_eq!(
                named, *expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
