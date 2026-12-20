// SPDX-License-Identifier: CC0-1.0

//! The one operation of this service whose constraint refusal QUOTES the value the request
//! carried, and how a refusal that wrapper renders is still answered in this service's own
//! body.
//!
//! # The rule
//!
//! A clause this service publishes with the value that broke the constraint
//! ([`super::input_validation::LENGTHS_QUOTING_THE_REJECTED_VALUE`]) has to carry that value
//! as the request sent it. The framework's own constraint walk cannot hand it over: it
//! renders a value into the clause through a ceiling of its own and leaves a longer one
//! elided, and `Service::override_refusal` is handed the violations alone, with the request
//! they came from out of reach. So the value is restored where the request still is — around
//! the operation — by the shared wrapper that re-reads it through the framework's own
//! machinery (`service_common::quoted_refusals::QuotedRefusals`). Nothing about the WORDING is
//! decided here: the refusal is worded through [`super::input_validation::stated_refusal`]
//! exactly as the walk would have worded it, and which clause quotes a value at all is that
//! module's own choice.
//!
//! # Why the restatement is composed here
//!
//! That wrapper answers a refusal it found itself, without reaching the operation behind it —
//! so the response-level rule every other answer of this service passes through
//! ([`super::input_validation::stated_response`]: the sentence under the `Message` member this
//! model declares, the refusal class under both names the wire gives it, and the partial
//! status a sliced body answers with) would be skipped for exactly the refusals this wrapper
//! exists for. [`StatedQuotedRefusals`] applies it to whatever that wrapper answered, which
//! is what keeps ONE refusal body for every operation of this service.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// The largest single value ONE clause of a refusal of this service quotes back, which is what
/// the collecting walk is asked for instead of the shared default
/// (`service_common::validation::MAX_RESTORED_ECHO`, 16 KiB).
///
/// A MODEL constant, never anything the request carries: the longest `@length` maximum this
/// model declares is `CodeBlock`'s ([`crate::ops::start_calculation_execution::MAX_CODE_BLOCK_CHARS`]),
/// and the value a clause about that maximum quotes is by definition LONGER than it — only
/// such a value breaks it — so a ceiling at the maximum itself would elide every clause it was
/// raised for. It is therefore that maximum and the shortest overrun of it, counted in BYTES
/// against a maximum the model counts in characters, which is the conservative reading of the
/// same bound. Past it the framework's own shortened rendering stands.
pub(crate) const LARGEST_QUOTED_VALUE_BYTES: usize =
    crate::ops::start_calculation_execution::MAX_CODE_BLOCK_CHARS + 1;

/// The operation whose refusals quote the value the request carried: the one that takes a
/// `CodeBlock`, the member this service publishes a `@length` refusal of WITH the value
/// ([`super::input_validation::LENGTHS_QUOTING_THE_REJECTED_VALUE`]).
///
/// Named as the routing key the protocol resolves — the key the generated routing table is
/// keyed by — so the claim below names the operation the router would have routed to.
pub(crate) const QUOTING_OPERATION: &str =
    <crate::ops::start_calculation_execution::StartCalculationExecution<()> as Operation>::NAME;

/// Whether `req` is a request for [`QUOTING_OPERATION`], as `definition`'s own routing
/// resolves it.
///
/// The key is read with the protocol THIS REQUEST is served in, which is the protocol the
/// router itself routes a request with, so a call in either wire form of this service
/// ([`super::rpc_wire_form`]) is claimed alike.
pub(crate) fn claims(
    definition: &dyn ::smithy_server_runtime::ErasedServiceDefinition,
    req: &RtRequest,
) -> bool {
    definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .is_ok_and(|key| key == QUOTING_OPERATION)
}

/// One operation served behind [`QuotedRefusals`], with this service's own response-level
/// restatement applied to whatever that wrapper answered (see the module docs).
///
/// Holds the wrapper rather than being generic over the operation, because [`QuotedRefusals`]
/// is itself one type for every operation it wraps: nothing in the body below is about which
/// type carried the request.
pub(crate) struct StatedQuotedRefusals {
    /// The wrapper that re-reads the request and renders a constraint refusal whose clause
    /// quotes the submitted value, and otherwise serves the operation it holds.
    quoting: QuotedRefusals,
}

impl StatedQuotedRefusals {
    /// Serve `quoting` with this service's own refusal body.
    pub(crate) fn new(quoting: QuotedRefusals) -> Self {
        Self { quoting }
    }
}

impl ErasedOperation for StatedQuotedRefusals {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let answered = self.quoting.run(svc, req, ctx).await;
            super::input_validation::stated_response(answered)
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.quoting.auth_schemes()
    }
}
