// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-payments-awspayments` service: how it claims requests and how it words the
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
//! What this file adds through `override_operation` is this service's FRONT GATE
//! ([`gate`]), which takes the two decisions AWS takes before an operation runs: whether
//! the caller's IAM policies allow the actions it asks for ([`authorization`]), and then
//! whether the request's own members satisfy the model ([`validation`]) — stated as the
//! modelled `ValidationException`, whose `reason` and `fieldList` the framework's own
//! refusal wording cannot carry.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

pub mod authorization;
pub mod gate;
pub mod validation;

use gate::Gated;

/// The `com-amazonaws-payments-awspayments` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Each modelled operation behind this service's own front gate
    /// ([`gate::Gated`]: IAM's decision, then the modelled refusal of the request's own
    /// members). Built once here and never per request: each entry carries the operation's
    /// NAME, two readings of a request and a handle on the one shared engine, so it is a name
    /// for that operation rather than a second instance of it.
    gates: Vec<Gated<Eng>>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// This is also where this service's store is installed
    /// ([`crate::state::install_service_state`]): every operation this service binds
    /// only reports, so the inventory the store starts with — and the anchor instant
    /// its records are dated from — must be fixed when the emulator boots rather
    /// than by whichever request reaches the store first.
    pub fn new(engine: Arc<Eng>) -> Self {
        crate::state::install_service_state(&*engine);
        Self {
            gates: gates(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// Every operation of this service behind the front gate, keyed by its routing key.
///
/// `GetPaymentInstrument` is the one operation whose documentation scopes its permission to a
/// resource ("you can scope this permission to the instrument's ARN"), so it is judged against
/// the instrument the request names; every other operation addresses no resource of its own.
fn gates<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> Vec<Gated<Eng>> {
    type Balance<Eng> = crate::ops::get_account_balance::GetAccountBalance<Eng>;
    type Records<Eng> = crate::ops::list_financial_records::ListFinancialRecords<Eng>;
    type Record<Eng> = crate::ops::get_financial_record::GetFinancialRecord<Eng>;
    type Batch<Eng> = crate::ops::batch_get_financial_record::BatchGetFinancialRecord<Eng>;
    type Instrument<Eng> = crate::ops::get_payment_instrument::GetPaymentInstrument<Eng>;
    type Instruments<Eng> = crate::ops::list_payment_instruments::ListPaymentInstruments<Eng>;
    vec![
        Gated::gating::<Balance<Eng>>(Arc::clone(engine)),
        Gated::gating::<Records<Eng>>(Arc::clone(engine)),
        Gated::gating::<Record<Eng>>(Arc::clone(engine)),
        Gated::gating::<Batch<Eng>>(Arc::clone(engine)),
        Gated::addressing::<Instrument<Eng>>(Arc::clone(engine), gate::addressed_instrument),
        Gated::gating::<Instruments<Eng>>(Arc::clone(engine)),
    ]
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
        // and the operation it names is the one served — wrapped in [`gate::Gated`] so IAM's
        // decision about the action is taken BEFORE the request's input is read, as AWS takes
        // it, and so a request whose members break a modelled constraint is refused with this
        // service's own `ValidationException` (its `reason` and `fieldList` included) rather
        // than with the framework's bare code and message. A request the key cannot be read
        // from, or one naming a key this service does not bind, resolves to `None` exactly as
        // before, so the generated table and the router's routing-error path are untouched.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.gates
            .iter()
            .find(|gated| gated.operation() == key)
            .map(|gated| gated as &dyn ErasedOperation)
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
