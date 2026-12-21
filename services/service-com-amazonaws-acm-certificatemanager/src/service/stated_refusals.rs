// SPDX-License-Identifier: CC0-1.0

//! How a request this service refuses BEFORE any handler ran is stated, per operation.
//!
//! Two things about such a refusal cannot be decided at
//! [`smithy_server_runtime::Service::override_refusal`], because that seam is handed the
//! violations ALONE — no request and no operation (`Refusal::Invalid` carries neither) — and
//! each is a fact of one of them:
//!
//! 1. WHICH of this service's validation layers words the clause, which is a fact of the
//!    OPERATION: ACM's ACME surface quotes the submitted value, its Certificate inventory
//!    surface states the position alone in its own shorter phrase, and its certificate and tag
//!    operations state the position in theirs ([`super::StatedBy`], [`super::acme_refusals`]).
//!    The inventory surface needs no walk of its own, and is served through
//!    [`super::inventory_refusals`] instead of this wrapper.
//! 2. The modelled `@pattern`s the framework's boundary DECLARES and cannot APPLY, which is a
//!    fact of the REQUEST: the expression has to be evaluated against the values that
//!    arrived. Which positions of this model carry one, and why the boundary skips them, is
//!    [`super::declared_patterns`]; the collection, the check and the engine behind it are the
//!    tree's shared home for that rule
//!    ([`::service_common::unapplied_patterns`]) and nothing about them is restated here.
//!
//! So each operation whose refusals either fact decides is served WRAPPED in
//! [`StatedPerOperation`], which runs the framework's own validating walk against that
//! operation's input schema — the same walk, finding the same violations — collects the
//! expressions that walk could not apply beside them, states the two sets as ONE counted
//! refusal ([`stated_together_keeping_clause_order`], which places each clause where its
//! member is declared and leaves the clauses about one member in the order they were
//! collected, this service's own order) and words it in that operation's layer before the
//! centralized walk is reached. An operation this module does not wrap keeps
//! `override_refusal`, which is the certificate surface's wording.
//!
//! The violations come from the tree's shared collecting half
//! ([`::service_common::validation::refusing_violations`]), so what this refuses is what the
//! framework's own walk refuses, plus the one requirement that walk declares and cannot
//! check; what it adds is each value echo restored to the bytes the caller sent, which is
//! what a quoting clause states. The cost is that a request this wrapper does NOT refuse is
//! read twice, once here and once in the operation's own sequence, because the framework
//! hands no already-built input to an operation.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::ProtocolError;
use service_common::audited_operation::AuditedTable;
use service_common::unapplied_patterns::{
    stated_together_keeping_clause_order, unapplied_violations_under, NestedBodyShapes,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refused, ServerHttpProtocol, Service,
    Violation,
};
use std::sync::Arc;

use super::management_events::{call_kind, AcmAudit};
use super::StatedBy;

/// How this layer reads one request for the violations the framework's own walk finds, bound
/// to ONE operation's input schema.
///
/// Held as a function POINTER rather than reached through a type parameter: everything else
/// about stating a refusal is the same work for every operation, so the body below is
/// compiled ONCE instead of once per operation this service serves — which is what keeps the
/// integration-test binary that links every service crate inside the size an x86-64 link
/// admits.
type Collect = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// How this layer reads one request for the expressions the framework's own walk DECLARES and
/// cannot APPLY, bound to ONE operation's input schema. A function pointer for the reason
/// [`Collect`] is one.
type CollectUnapplied = fn(&dyn ServerHttpProtocol, &RtRequest, NestedBodyShapes) -> Vec<Violation>;

/// What one operation this layer serves contributes to stating its own refusals: its input
/// schema, the two walks bound to that schema, and the layer that words its clauses.
///
/// The first three are read off the operation's own [`Operation`] impl when it is filed
/// ([`wrap`]), so none of them can drift from the operation behind the wrapper.
#[derive(Debug, Clone, Copy)]
struct ServedOperation {
    input_schema: &'static Schema,
    collect: Collect,
    unapplied: CollectUnapplied,
    stated_by: StatedBy,
}

impl ServedOperation {
    /// The facts about `O`, served in the layer `stated_by`.
    fn of<O: Operation>(stated_by: StatedBy) -> Self {
        Self {
            input_schema: O::INPUT_SCHEMA,
            collect: ::service_common::validation::refusing_violations::<O>,
            unapplied: unapplied_violations_under::<O>,
            stated_by,
        }
    }
}

/// Serve `operation` behind this layer, with its refusals worded by `stated_by`'s layer.
///
/// The one generic step, and deliberately the smallest: everything about stating a refusal is
/// read off `O` here and travels as data, so the work itself is compiled once.
pub(super) fn wrapping<O>(operation: O, stated_by: StatedBy) -> StatedPerOperation
where
    O: Operation + ErasedOperation + 'static,
{
    StatedPerOperation {
        operation: Box::new(operation),
        served: ServedOperation::of::<O>(stated_by),
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served AUDITED
/// behind this layer under the certificate surface's wording.
macro_rules! stated_certificate_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(stringify!($operation)),
                |audited, _pre_dispatch| wrapping(audited, StatedBy::Certificates),
            );
        )+
    };
}

/// Add the two certificate operations whose inputs declare an expression the framework's
/// boundary cannot apply to `table`, each served behind the layer that states it — every
/// member of `RequestCertificate` and `ResendValidationEmail` that carries a domain name.
/// They keep the certificate surface's wording; what the wrapper adds for them is the
/// requirement itself.
///
/// The whole ACME surface takes the same layer under its own wording
/// ([`super::acme_refusals`]), and the Certificate inventory surface needs no walk of its own
/// ([`super::inventory_refusals`]); each module owns its own membership.
///
/// Built from the SAME shared engine the generated entry threads into its own copy of these
/// operations, so a wrapped operation reads and writes the one store.
pub(super) fn add_stated_certificate_operations<Eng: Send + Sync + 'static>(
    table: &mut AuditedTable<AcmAudit<Eng>>,
    engine: &Arc<Eng>,
) {
    stated_certificate_operations!(
        table,
        engine,
        request_certificate::RequestCertificate,
        resend_validation_email::ResendValidationEmail,
    );
}

/// One modelled operation, served so that a request it refuses states every constraint that
/// request broke, in the words of the layer serving that operation.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error.
///
/// The operation behind it is held ERASED, for the reason [`ServedOperation`] carries function
/// pointers: nothing this wrapper does is about which type carried the request, so it is ONE
/// type and its body is compiled once rather than once per operation.
pub(super) struct StatedPerOperation {
    operation: Box<dyn ErasedOperation>,
    served: ServedOperation,
}

/// The answer `served`'s layer gives to every modelled constraint `req` breaks: the violations
/// the framework's own walk finds, the ones whose expression that walk could not compile, and
/// the wording [`super::refusal_message`] gives them under `served`'s layer — which is the
/// semantic refusal where the request named a root hierarchy ACM issues no certificate from.
///
/// `None` when the request breaks none — and for a failure that is NOT a refusal (a body the
/// codec cannot read at all, a member of the wrong type), which the framework's own walk
/// answers in its own envelope.
fn stated_refusal(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    served: &ServedOperation,
) -> Option<(Vec<Violation>, Refused)> {
    let unapplied = (served.unapplied)(protocol, req, super::declared_patterns::NESTED_BODY_SHAPES);
    let walked = (served.collect)(protocol, req);
    if walked.is_empty() && unapplied.is_empty() {
        return None;
    }
    let violations = stated_together_keeping_clause_order(served.input_schema, walked, unapplied);
    let message = super::refusal_message(&violations, served.stated_by)?;
    Some((
        violations,
        Refused {
            code: super::VALIDATION_EXCEPTION.to_string(),
            message,
        },
    ))
}

impl ErasedOperation for StatedPerOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = stated_refusal(svc.definition().protocol(), req, &self.served);
            if let Some((violations, stated)) = refused {
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    Some(stated),
                    req,
                );
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
