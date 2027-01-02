// SPDX-License-Identifier: CC0-1.0

//! The modelled FORM this service does not hold one selector to, and how a request carrying
//! a value outside it is served.
//!
//! # The rule
//!
//! `ListNotifications` reports the notifications outstanding for the resources its selectors
//! name: `WorkloadId` selects workloads and `ResourceArn` review templates. Neither is a
//! LOOKUP the operation can refuse for — its model declares no `ResourceNotFoundException`
//! (`smithy_query(query="operation", operation="ListNotifications")` lists only
//! `AccessDeniedException`, `InternalServerException`, `ThrottlingException` and
//! `ValidationException`) — so a value naming no resource of the account selects nothing and
//! the read answers an EMPTY page.
//!
//! The recorded service answers a `ResourceArn` OUTSIDE the form its member declares the same
//! way: 200 with `NotificationSummaries` present and empty, for an ARN the modelled
//! `^arn:aws…:(review-template)/[a-f0-9]{32}$` does not admit. So that `@pattern` is a
//! documentation constraint on this member: it states what a review template's ARN looks
//! like, while the member itself is a key a caller may hand any ARN in, and what it selects
//! decides the answer.
//!
//! Only the FORM of that one selector goes unapplied. Every other modelled requirement of the
//! operation — the mutual exclusion of the two selectors, the page-size range, the token
//! class, and `WorkloadId`'s own form — keeps the refusal it had, because the request is
//! served past the walk only when the walk found NOTHING ELSE
//! ([`::service_common::past_the_walk::only_unapplied_requirements`]).
//!
//! # Why it is stated here rather than by a handler
//!
//! The walk that holds a request to its model's constraints is model-driven and runs inside
//! the framework's own deserialize -> validate -> handle -> serialize sequence
//! (`vendor/smithy-server-runtime/src/operation.rs`), before any handler is reached: no
//! handler can admit a value it refuses. The only layer that can is one in FRONT of that
//! sequence, which is this service's [`super::ModelledValidation`] seam — so the operation is
//! registered there wrapped in [`ServedPastTheWalk`], which reads, handles and serializes such
//! a request through the same three steps the sequence runs with the walk between the read and
//! the handler left out ([`::service_common::past_the_walk`], the workspace's one way of doing
//! it), and hands every other request to this service's own answer.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

use super::error_type_locator::{locator, with_error_type_locator};

/// The selector whose modelled form this service does not apply, as the MODEL declares the
/// member ([`crate::ops::list_notifications::RESOURCE_ARN_MEMBER`]). The validating walk
/// spells a member path in lowerCamel
/// (`aws_smithy_schema_server::constraints::path::member`), so the comparison below takes
/// that spelling from the model name the way the sibling seam does, rather than restating it.
fn resource_arn_path() -> String {
    super::lower_camel(crate::ops::list_notifications::RESOURCE_ARN_MEMBER)
}

/// Register the operations served in front of the framework's constraint walk, each built
/// from the SHARED engine the rest of this service's operations are built from — so the
/// store this seam answers from is the one every other request reads and writes.
pub(super) fn serve_past_the_walk<Eng: Send + Sync + 'static>(
    tables: &mut super::OperationTables,
    engine: Arc<Eng>,
) {
    let operation = crate::ops::list_notifications::ListNotifications::<Eng>::new(engine);
    tables.refusals.insert(
        <crate::ops::list_notifications::ListNotifications<Eng> as Operation>::NAME,
        Box::new(ServedPastTheWalk { operation }),
    );
}

/// One modelled operation served in front of the framework's constraint walk.
///
/// It holds an operation built from the shared engine, which is what lets it call that
/// operation's `handle` directly; every request it does NOT serve itself goes to this
/// service's own answer ([`super::answered`]), which refuses what this service refuses and
/// otherwise delegates to the generated operation in the routing table.
struct ServedPastTheWalk<Op> {
    operation: Op,
}

impl<Op: Operation> ErasedOperation for ServedPastTheWalk<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Judged in one statement that reads, uses and drops the protocol: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await below
            // would make this future non-`Send`.
            let past_the_walk = {
                let protocol = svc.definition().protocol();
                ::service_common::past_the_walk::only_unapplied_requirements::<Op>(
                    protocol,
                    req,
                    unapplied_selector_form,
                )
            };
            if past_the_walk {
                let located = locator(svc.definition().identity().shape_id());
                // `None` is a body that does not read as this operation's input at all,
                // which this service's own answer states.
                if let Some(served) = ::service_common::past_the_walk::served_past_the_walk(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    // Through the same layer every response of this service leaves by, so an
                    // answer served here names its error shape the way this service's wire
                    // names it.
                    return with_error_type_locator(served, &located);
                }
            }
            super::answered(svc, req, ctx, Op::NAME, super::modelled_refusal::<Op>).await
        })
    }

    /// `None` keeps the framework's own decision for the operation the request's routing key
    /// names — the same answer [`super::ModelledValidation`] gives, because standing in front
    /// of an operation must not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// Whether one violation is the modelled FORM of the selector this service does not apply it
/// to — the `@pattern` of `ListNotificationsInput$ResourceArn`.
///
/// Its `@length` is NOT included: those bounds say how much text one message may carry, which
/// this service does apply, where the expression says what a review template's ARN looks
/// like.
fn unapplied_selector_form(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::Pattern(_)) && violation.path == resource_arn_path()
}
