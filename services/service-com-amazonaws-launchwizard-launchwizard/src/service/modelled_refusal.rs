// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused BEFORE any handler ran, for
//! the one operation whose own model leaves it no validation error to state it under.
//!
//! The framework finds two classes of refusal while it reads and walks a request — a
//! `@required` member the request omitted, and a value a modelled constraint will not
//! admit — and answers both in its own refusal body under the code `ValidationException`
//! (HTTP 400), which [`crate::service::EmulatedService::override_refusal`] rewords with
//! this service's own validation report. Every operation of this service declares that
//! error and is answered that way, with ONE exception: the version read
//! (`GetDeploymentPatternVersion`) declares `InternalServerException` (500) and
//! `ResourceNotFoundException` (404) and NOTHING else
//! (`smithy_query(query="digest")`), so a refusal answered under
//! `ValidationException` names an error that operation does not declare and a generated
//! client cannot map onto any error it models.
//!
//! What this service answers instead: a refusal of that read is a name it cannot resolve
//! a catalogue resource by. Every input member of it NAMES one — a workload, one of that
//! workload's deployment patterns, one of that pattern's published versions — and the
//! catalogue publishes only names inside the form the model declares for them, so a name
//! outside that form names no entry it holds, exactly as an in-form name it does not
//! publish names none. Both are therefore answered the same way: the modelled
//! `ResourceNotFoundException`, carrying the fixed, identifier-free message of the
//! OUTERMOST kind of resource the request cannot name (a pattern belongs to a workload
//! and a version to a pattern, which is the order the handler resolves them in, so a
//! request breaking two names is answered for the one the handler would reach first).
//! Nothing the caller sent is echoed back, for the reason every message in
//! [`crate::state`] is identifier-free: the catalogue is not probeable through the error
//! channel.
//!
//! The refusal hook can reword such a refusal but not RESHAPE it: it chooses a code and a
//! sentence, and the framework writes them into its own body with the STATUS its protocol
//! picked for a refusal (400). A 404 therefore cannot be answered from there, so the
//! refusal is made HERE instead, where the modelled shape is serialized through the
//! model's own schema — the same path the handler's own `ResourceNotFoundException`
//! takes, and therefore the same body.
//!
//! Everything else about the request is left exactly as it was: one that breaks no
//! modelled rule is handed to the generated operation, which runs the whole framework
//! sequence (deserialize, validate, handle, serialize) over the same bytes, and a failure
//! that is not a refusal at all — a body the codec cannot read, a member whose JSON type
//! the modelled one cannot be read from — keeps the framework's own answer, because no
//! modelled rule was broken by it.

use std::marker::PhantomData;

use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service, Violation,
};

use crate::ops::types::ResourceNotFoundException;

/// The wire error code a refusal stated here is answered under: the one client error the
/// read's own model declares.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// `ResourceNotFoundException`'s modelled `@httpError`
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `errorKind: client`,
/// `httpError: 404`).
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// Each name the version read resolves a catalogue resource by, with the message that
/// kind of resource carries when the lookup resolves nothing — OUTERMOST FIRST.
///
/// The member names are the read's own input members, from
/// `smithy_query(query="operation",operation="GetDeploymentPatternVersion")`, in the order
/// the resources they name enclose one another: a deployment pattern belongs to a
/// workload and a version to a pattern, which is the order
/// [`crate::state::ComAmazonawsLaunchwizardLaunchwizardState::resolve_pattern`] and the
/// handler resolve them in. The messages are the ones every lookup of that kind carries,
/// so a name outside the published form is answered exactly as an in-form name the
/// catalogue does not hold.
const CATALOGUE_NAMES: &[(&str, &str)] = &[
    ("workloadName", crate::state::WORKLOAD_NOT_FOUND_MESSAGE),
    (
        "deploymentPatternName",
        crate::state::DEPLOYMENT_PATTERN_NOT_FOUND_MESSAGE,
    ),
    (
        "deploymentPatternVersionName",
        crate::state::DEPLOYMENT_PATTERN_VERSION_NOT_FOUND_MESSAGE,
    ),
];

/// How this service states a refusal carrying `violations`: the message of the outermost
/// catalogue name the request cannot be resolved by, or `None` when the refusal names no
/// such member at all — which leaves the whole request to the framework, as a failure
/// that broke no modelled rule is left to it.
///
/// A violation's `path` is the member's lowerCamel wire name, spelled by the framework's
/// own path speller (`aws_smithy_schema_server::constraints::path`), so the names above
/// are matched through that same speller rather than by a spelling of this file's own.
/// Which requirement the name broke — a `@length` bound, the `@pattern`, or the member
/// being absent altogether — does not change the answer: none of them is a name the
/// catalogue can hold.
fn stated(violations: &[Violation]) -> Option<&'static str> {
    CATALOGUE_NAMES.iter().find_map(|(member, message)| {
        let path = ::aws_smithy_schema_server::constraints::path::member(member);
        violations
            .iter()
            .any(|violation| violation.path == path)
            .then_some(*message)
    })
}

/// The wrapper the version read is served behind, carrying that operation's type.
///
/// Holds no engine and no operation instance. The operation TYPE is almost all it needs —
/// the input shape to read the request into and the input `Schema` to walk it against —
/// and every request it does not refuse goes to the one operation instance the generated
/// routing table built from the shared engine. There is therefore no second instance of
/// any operation and no second store.
///
/// A request this wrapper does not refuse is READ TWICE, once here and once in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation. That cost is bounded by the body limits the framework already enforces, and
/// it is what buys the refusal the shape only the handler side could otherwise have.
pub(crate) struct ModelledRefusal<Op> {
    operation: PhantomData<fn() -> Op>,
}

/// The one operation of this service whose model declares no `ValidationException`, so
/// the only one served behind [`ModelledRefusal`].
pub(crate) type PatternVersionRefusal<Eng> = ModelledRefusal<
    crate::ops::get_deployment_pattern_version::GetDeploymentPatternVersion<Eng>,
>;

impl<Op> ModelledRefusal<Op> {
    /// Build the wrapper. Nothing to carry: see the type's own note.
    pub(crate) const fn new() -> Self {
        Self {
            operation: PhantomData,
        }
    }
}

impl<Op: Operation> ModelledRefusal<Op> {
    /// Whether `routing_key` names the operation this wrapper serves, read off the
    /// operation itself ([`Operation::NAME`], the same key the generated routing table
    /// uses) so the claim cannot be keyed by a hand-typed name that drifts from the
    /// model.
    pub(crate) fn claims(&self, routing_key: &str) -> bool {
        routing_key == Op::NAME
    }
}

impl<Op: Operation> ErasedOperation for ModelledRefusal<Op> {
    /// Everything this wrapper needs the operation TYPE for is decided HERE, before the
    /// future is built, and the future itself is the one [`answered`] returns.
    ///
    /// That split is deliberate: one of these wrappers is registered per operation, so an
    /// `async` body in this position is an async state machine compiled once per operation
    /// of this service. The part that depends on `Op` — reading the request against that
    /// operation's own input shape — is a handful of calls; the part that does not is the
    /// whole answer-or-delegate walk. The walk therefore lives in one non-generic place and
    /// this generic body hands it values.
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        let started = std::time::Instant::now();
        // The protocol is read, used and dropped inside this one block:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await in
        // [`answered`] would make that future non-`Send`.
        let refused = {
            let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
            // The violations of this request, from the framework's OWN machinery —
            // the protocol's deserializer and the constraint walk over the built
            // input — so this wrapper cannot find a different set from the sequence
            // that follows it, and only the SHAPE and the WORDING of the answer are
            // this service's.
            let violations = ::service_common::validation::refusing_violations::<Op>(protocol, req);
            stated(&violations).and_then(|message| refusal_response(protocol, message, Op::NAME))
        };
        answered(svc, req, ctx, Op::NAME, started, refused)
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names (the generated table's instance), which is what the model bakes
    /// them on, so wrapping an operation cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// `message` as this service answers it: the modelled client error, serialized through the
/// model's own schema in the envelope of the protocol the request is served in — the same
/// path the handler's own `ResourceNotFoundException` takes.
fn refusal_response(
    protocol: &dyn ServerHttpProtocol,
    message: &'static str,
    operation: &'static str,
) -> Option<aws_smithy_runtime_api::http::Response> {
    let refusal = ResourceNotFoundException {
        message: Some(message.to_string()),
    };
    protocol
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_RESOURCE_NOT_FOUND_EXCEPTION,
            RESOURCE_NOT_FOUND_EXCEPTION,
            RESOURCE_NOT_FOUND_STATUS,
        )
        .map_err(|error| {
            // A refusal that will not serialize leaves the request to the framework,
            // which refuses it in its own envelope — the very divergence this wrapper
            // removes, so it is logged rather than passed over silently.
            ::tracing::warn!(
                operation,
                %error,
                "this service's modelled refusal would not serialize; it falls back to \
                 the framework's own envelope"
            );
        })
        .ok()
}

/// The answer to a request this wrapper has already judged: the refusal it found, or the
/// generated operation's own answer.
///
/// Non-generic on purpose — see [`ModelledRefusal::run`]: this is the whole walk, and it is
/// compiled once for the service rather than once per operation. `operation` is the name the
/// model gives the operation the request named, which is the routing key and the telemetry
/// handle both.
fn answered<'r>(
    svc: &'r dyn Service,
    req: &'r aws_smithy_runtime_api::http::Request,
    ctx: &'r OperationContext<'r>,
    operation: &'static str,
    started: std::time::Instant,
    refused: Option<aws_smithy_runtime_api::http::Response>,
) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
    Box::pin(async move {
        if let Some(response) = refused {
            // The row the framework sequence would have recorded for this request, so
            // a refused one is not a hole in the telemetry series.
            record_refusal(
                ctx,
                operation,
                started.elapsed(),
                RESOURCE_NOT_FOUND_STATUS,
                RESOURCE_NOT_FOUND_EXCEPTION,
            );
            return response;
        }
        // Nothing to state: the request is served by the generated operation, which runs
        // the whole framework sequence over the same bytes. Reached through the routing
        // table rather than through `override_operation`, which would route straight back
        // here.
        match svc.definition().routing_table().get(operation) {
            Some(served) => served.run(svc, req, ctx).await,
            // Unreachable in practice: this wrapper is only reachable under the key the
            // generated table registered. Answer the framework's own no-such-operation
            // response rather than inventing one.
            None => svc.definition().routing_error_response(req),
        }
    })
}

/// Record the refusal answered above as the operation row the framework sequence would
/// have recorded, so a request refused by the wrapper is not a hole in the telemetry
/// series: the same classification (from the refusal's status and error shape), the same
/// folded handle (this service's signing name and the operation's own name), and the same
/// already-sanitized request metadata. Everything is gated on a client collecting,
/// exactly as the framework gates it.
fn record_refusal(
    ctx: &OperationContext<'_>,
    operation: &'static str,
    latency: std::time::Duration,
    status: u16,
    code: &str,
) {
    if !::emulator_telemetry::recording_active() {
        return;
    }
    let handle = ::emulator_telemetry::OperationHandle::folded(
        ctx.identity().signing_name_static(),
        operation,
    );
    ::emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(::emulator_telemetry::OperationFailure::classify(
            status, code,
        )),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}

#[cfg(test)]
mod tests {
    //! Which message a refusal is stated with, over the member names the read resolves a
    //! catalogue resource by. The wire answer itself is driven through the router in
    //! `tests/all/modelled_refusal_codes.rs`; what is pinned here is the ORDER, which a
    //! request breaking more than one name depends on.

    use super::*;
    use ::aws_smithy_schema_server::constraints::{path, ViolationKind};

    /// A violation of `member`, as the framework's walk reports one.
    fn violation(member: &str) -> Violation {
        Violation {
            path: path::member(member),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }
    }

    #[test]
    fn a_refusal_is_stated_with_the_outermost_name_it_breaks() {
        let cases: &[(&str, Vec<&str>, Option<&str>)] = &[
            (
                "the workload alone",
                vec!["workloadName"],
                Some(crate::state::WORKLOAD_NOT_FOUND_MESSAGE),
            ),
            (
                "the pattern alone",
                vec!["deploymentPatternName"],
                Some(crate::state::DEPLOYMENT_PATTERN_NOT_FOUND_MESSAGE),
            ),
            (
                "the version alone",
                vec!["deploymentPatternVersionName"],
                Some(crate::state::DEPLOYMENT_PATTERN_VERSION_NOT_FOUND_MESSAGE),
            ),
            (
                "the version and the pattern",
                vec!["deploymentPatternVersionName", "deploymentPatternName"],
                Some(crate::state::DEPLOYMENT_PATTERN_NOT_FOUND_MESSAGE),
            ),
            (
                "every name of the read",
                vec![
                    "deploymentPatternVersionName",
                    "deploymentPatternName",
                    "workloadName",
                ],
                Some(crate::state::WORKLOAD_NOT_FOUND_MESSAGE),
            ),
            ("no name of the read", vec!["somethingElse"], None),
            ("no violation at all", vec![], None),
        ];
        for (case, members, expected) in cases {
            let violations: Vec<Violation> = members.iter().map(|m| violation(m)).collect();
            let actual = stated(&violations);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
