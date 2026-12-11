// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION in front of every request this endpoint serves: whether the regional
//! endpoint the request reached serves this account at all.
//!
//! Kinesis is reached through a REGIONAL endpoint, and an account reaches a Region only once
//! that Region is turned on for it. A request addressed to a Region the account has not turned
//! on is therefore refused AHEAD of every operation — in the one layer every request this
//! service claims passes through rather than in a handler: it is a fact of the ENDPOINT the
//! request reached and not of the operation it named, so an account-wide listing, a read of
//! one stream, a create and a write are all refused alike. Which Regions are on for the
//! account is the Account API's own state, read through [`crate::state::region_opt_in`].
//!
//! It sits OUTSIDE the refusal wording and the authorization decision ([`super`]): a request
//! an endpoint does not serve at all is turned down before its body is read as any operation's
//! input and before IAM is asked who its credential speaks for.
//!
//! What is held to the rule is a CLIENT's request: the opt-in is a fact of the account's own
//! credential at a regional front door, which the in-process hop one emulated service makes
//! into this one presents none of ([`crate::state::is_in_process_call`]).

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::unreadable_values::Wire;

/// One route of this service served behind the Region admission: a request addressed to a
/// Region this account has not turned on is refused here, and only a request addressed to a
/// Region it can use reaches the route below.
///
/// It wraps at the ERASED seam, so it can sit outside the whole per-request sequence of the
/// route it guards — the refusal wording, the authorization decision, the body read — and it
/// guards the event-stream route the same way it guards a modelled operation.
pub struct RegionAdmitted<O, Eng> {
    /// The route that serves a request the admission lets through.
    route: O,
    /// The shared engine: the Account API's store the opt-in is read from lives there.
    engine: Arc<Eng>,
}

impl<O, Eng> RegionAdmitted<O, Eng> {
    /// Guard one route, built from the shared engine.
    pub fn new(route: O, engine: Arc<Eng>) -> Self {
        Self { route, engine }
    }
}

impl<O, Eng> ErasedOperation for RegionAdmitted<O, Eng>
where
    O: ErasedOperation,
    Eng: Send + Sync + 'static,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The Region the ENDPOINT was reached at, decided ahead of everything the request
            // says: a Region this account has not turned on serves it nothing, so the request
            // reads nothing and writes nothing (see the module docs). The answer is computed
            // in one statement, so the service's definition — which is not `Sync` — is not
            // held across the await below.
            if let Some(refusal) = refusal(&*self.engine, svc, req, ctx) {
                return refusal;
            }
            self.route.run(svc, req, ctx).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The guarded route's modelled schemes: guarding a route must not change which
        // credentials sign it.
        self.route.auth_schemes()
    }
}

/// The answer a request addressed to a Region the account has not turned on is given, or
/// `None` when the Region it addresses serves this account
/// ([`crate::state::region_is_enabled_for_account`]).
///
/// The Region read is the one every handler of this service reads the request as addressing
/// ([`crate::state::request_region`]), so the endpoint this closes is exactly the one whose
/// streams would otherwise have been served.
///
/// A READ of the Region's opt-in status and of nothing else: a refused request reaches no
/// handler, so it holds no stream, writes no record and counts for nothing.
fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    if crate::state::is_in_process_call(ctx) {
        return None;
    }
    let region = crate::state::request_region(ctx);
    if crate::state::region_is_enabled_for_account(
        engine,
        &region,
        ::std::time::SystemTime::now(),
    ) {
        return None;
    }
    Some(refusal_response(svc, req))
}

/// That refusal as this endpoint answers it, in the ENCODING the request arrived in — the JSON
/// representation of this service's protocol or its CBOR one ([`super::cbor`]) — so a client
/// reads its own refusal, exactly as it does for every other answer of this service.
///
/// The class is not one any operation of this service MODELS: the opt-in is a rule about the
/// account's credential at a regional front door rather than a modelled Kinesis failure, so it
/// is stated as the wire refusal it is, carrying the code and the sentence that rule owns
/// ([`crate::state::region_opt_in`]) and the status the protocol answers an unauthenticated
/// request with. The refusal names no member of the request and nothing of this account's
/// state: it is about the ENDPOINT the request reached.
fn refusal_response(svc: &dyn Service, req: &RtRequest) -> RtResponse {
    let refused = || ProtocolError::Unauthenticated {
        code: crate::state::REGION_NOT_ENABLED_CODE,
        message: crate::state::REGION_NOT_ENABLED_MESSAGE,
    };
    match Wire::of(req) {
        Wire::Cbor => super::cbor::pre_dispatch_refusal(refused()),
        Wire::Json => svc.definition().refusal_response(refused(), None, req),
    }
}
