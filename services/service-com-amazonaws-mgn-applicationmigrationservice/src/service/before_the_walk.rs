// SPDX-License-Identifier: CC0-1.0

//! The decisions this service takes about a request BEFORE the framework's own
//! deserialize -> validate -> handle -> serialize walk runs.
//!
//! # Why a front is needed at all
//!
//! The framework validates the built input against the model before any handler is reached
//! (`vendor/smithy-server-runtime/src/operation.rs`) and renders what it refuses through
//! [`smithy_server_runtime::Service::override_refusal`], which chooses a code and a message
//! and nothing else: the status belongs to the protocol, and no handler runs. Three of this
//! service's rules live outside what that seam can say, and all three are decided on the SAME
//! reading of the request, so they are asked here, once, in the order AWS decides them:
//!
//! 1. **authorization, ahead of the body.** AWS authorizes a request before the service reads
//!    it, and which account a call acts on is part of that question: an `accountID` that is
//!    not an AWS account id names no account whose policies could admit the call, so the
//!    answer is `AccessDeniedException` (HTTP 403) with IAM's denial sentence rather than the
//!    front end's malformed-body refusal — a status the refusal seam cannot state (see
//!    [`authorization::addressing_an_unresolvable_account`]).
//! 2. **a query-string parameter outside its `@range`**, which is this service's own modelled
//!    `ValidationException` with the `reason` member a client reads it through
//!    ([`ranged_query_parameters`]).
//! 3. **a request the walk would refuse for the one requirement this service does not apply**
//!    ([`unapplied_cidr_patterns`]), which is served past the walk — read, handled and
//!    serialized beside it — through the shared steps in
//!    [`service_common::past_the_walk`].
//!
//! Every request none of the three answers falls through to the generated walk unchanged, so
//! a body that merely fails a modelled constraint is still the front end's
//! `BadRequestException` (see [`crate::service`]).
//!
//! The violations come from the framework's own deserializer and constraint walk
//! ([`service_common::validation::refusing_violations`], the shared collector), so this front
//! cannot find a different set than the walk behind it — only act on it before the walk does.

use std::marker::PhantomData;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::Violation;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
};

use super::authorization;
use super::ranged_query_parameters::out_of_range_parameter;
use crate::ops::types::{
    AccessDeniedException, ValidationException, SCHEMA_ACCESS_DENIED_EXCEPTION,
    SCHEMA_VALIDATION_EXCEPTION,
};

/// The status `AccessDeniedException` carries (`smithy_query(query="shape",
/// shape="AccessDeniedException")`: `httpError` 403), restated here because this front
/// serializes the refusal itself rather than returning it through an operation's error
/// channel — which is also what lets the decision answer an operation whose own error list
/// does not name the shape, authorization being IAM's answer and not the operation's.
const ACCESS_DENIED_STATUS: u16 = 403;

/// The status `ValidationException` carries (`@httpError 400`), restated for the same reason.
const VALIDATION_STATUS: u16 = 400;

/// The member that names the account an operation acts on, as a violation path spells it.
///
/// The TOP-LEVEL member only: every other member of this model that targets `AccountID`
/// (`targetS3Configuration.s3BucketOwner`, a mapping's owner) names the owner of something the
/// request refers to rather than the account the call acts on, so a value outside the shape
/// there is a malformed body and nothing else.
const ACCOUNT_MEMBER: &str = "accountID";

/// Whether `violation` says the request names no account this service can resolve: the member
/// that names the account acted on, carrying a value outside the shape the model declares for
/// it.
fn names_no_account(violation: &Violation) -> bool {
    violation.path == ACCOUNT_MEMBER && super::is_value_constraint(violation)
}

/// Serving ONE operation past the framework's constraint walk, behind a trait object.
///
/// The two steps that serve such a request are generic in the operation
/// ([`service_common::past_the_walk`]) and one of them awaits the handler, so naming them
/// inside [`BeforeTheWalk`] would compile a copy of the handler's future for every operation
/// this front stands in front of. They are named HERE instead, in a type built only for the
/// operations whose input can carry the member the unapplied requirement belongs to, and
/// reached through this object-safe trait.
pub(crate) trait ServesPastTheWalk: Send + Sync {
    /// The response this operation serves `req` with past the walk, or `None` when `req` is
    /// not one to serve past it — the walk refuses nothing, or what it refuses is a
    /// requirement this service DOES apply.
    fn serve<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Option<RtResponse>>;
}

/// One operation, held for exactly that purpose. It reaches the same shared store every other
/// instance does, the engine being the one this service was built from.
pub(crate) struct ServedPastTheWalk<Op>(pub(crate) Op);

impl<Op: Operation + Send + Sync + 'static> ServesPastTheWalk for ServedPastTheWalk<Op> {
    fn serve<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Option<RtResponse>> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one statement: the service
            // definition is not `Sync`, so holding one across the await below would make this
            // future non-`Send`.
            let only_unapplied = {
                let protocol = svc.definition().protocol();
                service_common::past_the_walk::only_unapplied_requirements::<Op>(
                    protocol,
                    req,
                    super::unapplied_cidr_patterns::is_unapplied_cidr_pattern,
                )
            };
            if !only_unapplied {
                return None;
            }
            service_common::past_the_walk::served_past_the_walk(&self.0, svc, req, ctx).await
        })
    }
}

/// Serves `Op` through the decisions this module's docs state, and hands every other request
/// to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read, the schema to
/// validate against and the action a refusal names are the operation's own, read off its
/// `impl Operation` (`Op::INPUT_SCHEMA`, `Op::NAME`) rather than spelled out here, so this
/// front reads exactly what the generated walk would and cannot drift from the model. What it
/// then does with that reading is one body for every operation ([`decided`]), so standing in
/// front of an operation costs this binary the reading and a call.
pub(crate) struct BeforeTheWalk<Op, Eng> {
    /// What the authorization decision reads the caller's identity and its policies through.
    engine: Arc<Eng>,
    /// The operation this front stands in front of, carried as a TYPE alone.
    operation: PhantomData<fn() -> Op>,
    /// How a request whose only broken requirement is the one this service does not apply is
    /// served ([`unapplied_cidr_patterns`]). `None` for every operation whose input cannot
    /// carry such a member, which is all but two of them.
    past_the_walk: Option<Box<dyn ServesPastTheWalk>>,
}

impl<Op, Eng> BeforeTheWalk<Op, Eng> {
    /// Stand in front of `Op`, reading the caller's policies through `engine`.
    pub(crate) fn new(engine: Arc<Eng>, past_the_walk: Option<Box<dyn ServesPastTheWalk>>) -> Self {
        Self {
            engine,
            operation: PhantomData,
            past_the_walk,
        }
    }
}

impl<Op: Operation, Eng: Send + Sync + 'static> ErasedOperation for BeforeTheWalk<Op, Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one statement, for the reason
            // [`ServedPastTheWalk::serve`] states.
            let violations = {
                let protocol = answering_protocol(svc, req);
                refusing_violations::<Op>(protocol, req)
            };
            decided(
                &*self.engine,
                self.past_the_walk.as_deref(),
                Operated {
                    name: Op::NAME,
                    request_shape: Op::INPUT_SCHEMA.shape_id().shape_name(),
                },
                &violations,
                svc,
                req,
                ctx,
            )
            .await
        })
    }
}

/// The protocol this service answers in: its own `override_protocol`, which states the
/// `__type` form and the error-type header every failure of this service carries, falling back
/// to the model's for a service that overrides none.
fn answering_protocol<'a>(svc: &'a dyn Service, req: &RtRequest) -> &'a dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol())
}

/// The operation a front stands in front of, as the two things the decisions below read off
/// it: the name the action it asks for and the routing table are keyed by, and the name of its
/// request shape, which an out-of-range parameter's sentence quotes.
#[derive(Clone, Copy)]
struct Operated<'a> {
    name: &'a str,
    request_shape: &'a str,
}

/// What this front answers `req` with, given the violations the walk would refuse it for: one
/// body for every operation it stands in front of, taking the operation as the values above
/// rather than as a type.
async fn decided<Eng: Send + Sync + 'static>(
    engine: &Eng,
    past_the_walk: Option<&dyn ServesPastTheWalk>,
    operated: Operated<'_>,
    violations: &[Violation],
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> RtResponse {
    if let Some(stated) = stated_refusal(engine, operated, violations, svc, req, ctx) {
        return stated;
    }
    // A request whose ONLY broken requirement is the one this service does not apply is served
    // past the walk that would refuse it: that walk is model-driven and runs inside the
    // generated sequence, so no handler can admit such a value.
    if let Some(past_the_walk) = past_the_walk {
        if let Some(answered) = past_the_walk.serve(svc, req, ctx).await {
            return answered;
        }
    }
    // Nothing this front states: run the generated deserialize -> validate -> handle ->
    // serialize walk, which also renders a refusal this front declined through
    // `override_refusal`. Reached through the routing table rather than through
    // `override_operation`, which would route straight back here.
    match svc.definition().routing_table().get(operated.name) {
        Some(modelled) => modelled.run(svc, req, ctx).await,
        None => svc.definition().routing_error_response(req),
    }
}

/// The refusal this front states for `req`, or `None` when it states none.
///
/// The order is the order AWS decides in: the authorization question about the account the
/// call acts on comes first, because it is not a question about the body at all.
fn stated_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operated: Operated<'_>,
    violations: &[Violation],
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    if violations.iter().any(names_no_account) {
        let denial =
            authorization::addressing_an_unresolvable_account(engine, ctx, operated.name);
        return Some(serialized(
            svc,
            req,
            &denial,
            &SCHEMA_ACCESS_DENIED_EXCEPTION,
            AccessDeniedException::shape_name(),
            ACCESS_DENIED_STATUS,
        ));
    }
    let out_of_range =
        out_of_range_parameter(operated.name, operated.request_shape, violations)?;
    Some(serialized(
        svc,
        req,
        &out_of_range,
        &SCHEMA_VALIDATION_EXCEPTION,
        ValidationException::shape_name(),
        VALIDATION_STATUS,
    ))
}

/// `error` rendered in the envelope this service answers every other modelled failure in, so a
/// refusal stated here and the same refusal from the framework's sequence are one response.
fn serialized(
    svc: &dyn Service,
    req: &RtRequest,
    error: &dyn SerializableStruct,
    error_schema: &Schema,
    error_code: &str,
    status: u16,
) -> RtResponse {
    answering_protocol(svc, req)
        .serialize_error(error, error_schema, error_code, status)
        .unwrap_or_else(|failed| svc.definition().framework_error_response(failed, req))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema_server::constraints::ViolationKind;

    /// RULE: the member that names the account acted on, carrying a value outside its modelled
    /// shape, is what says the request names no account this service can resolve. The rows
    /// span what the rule generalises over: which member the violation names (that one,
    /// another member that targets the same shape, a member of another shape), and which
    /// requirement it broke (the shape's length bounds, its expression, an absence).
    #[test]
    fn only_the_account_member_outside_its_shape_names_no_account() {
        // (case, path, kind, whether the request names no resolvable account)
        let rows: &[(&str, &str, ViolationKind, bool)] = &[
            (
                "the recorded case: a value that is not digits at all",
                "accountID",
                ViolationKind::Pattern("[0-9]{12,}".to_string()),
                true,
            ),
            (
                "a value shorter than the twelve digits an account id has",
                "accountID",
                ViolationKind::MinLength(12),
                true,
            ),
            (
                "a value longer than that",
                "accountID",
                ViolationKind::MaxLength(12),
                true,
            ),
            (
                "the owner of the target bucket, which is not the account acted on",
                "targetS3Configuration.s3BucketOwner",
                ViolationKind::Pattern("[0-9]{12,}".to_string()),
                false,
            ),
            (
                "another member of the request",
                "applicationID",
                ViolationKind::Pattern("^app-[0-9a-zA-Z]{17}$".to_string()),
                false,
            ),
            (
                "the account member absent, which the model allows",
                "accountID",
                ViolationKind::MissingRequiredMember,
                false,
            ),
        ];

        for (case, path, kind, expected) in rows {
            let violation = Violation {
                path: (*path).to_string(),
                kind: kind.clone(),
                value: None,
                sensitive: false,
            };
            let actual = names_no_account(&violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected names_no_account to answer {expected}, got {actual}"
            );
        }
    }
}
