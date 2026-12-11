// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION ahead of every operation this front door serves.
//!
//! Secrets Manager is reached through a regional endpoint, so the first question about a
//! request is not what it asks for but whether the endpoint it reached serves this account at
//! all: a Region the account has not turned on serves it nothing, and every request addressed
//! there is refused before anything of the request is read
//! ([`crate::state::region_opt_in`] holds the rule, the code and the sentence). It sits here
//! rather than in a handler because it is a fact of the ENDPOINT, not of the operation named:
//! an account-wide listing, a read of one secret, a create and a rotation are refused alike.
//!
//! What is held to the rule is a CLIENT's request. The opt-in is a rule about the account's
//! own credential at a regional front door, and the in-process hop one emulated service makes
//! into this one presents none of that — it is this process reaching its own store for a
//! caller it already served elsewhere — so such a call is admitted, read through this crate's
//! one reading of which path a request arrived on ([`crate::state::tag_key_origin`]).
//!
//! It is one [`ErasedOperation`] the pre-dispatch seam claims rather than a decision taken in
//! [`Service::override_operation`] itself, because that seam is handed no request context,
//! and the Region a request is addressed to — and whether it arrived in-process — are read
//! off that context. So the seam claims this layer, and the layer takes the decision and then
//! hands the request to the very operation the routing table names, which is the AUDITED
//! operation behind [`super::StatedPerOperation`]: a request this layer admits is served,
//! recorded and worded exactly as it was before.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The admission in front of every operation of this service.
///
/// Holds the shared engine, because whether a Region is on for this account is read from the
/// Account API's own store on that engine — never a copy of its own.
pub struct RegionAdmission<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> RegionAdmission<Eng> {
    /// Build the admission from the shared engine — the same one every operation of this
    /// service is constructed from.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Whether this request reaches the operation it named at all.
    ///
    /// The Region is the one every handler of this service reads the request as addressing
    /// ([`crate::state::request_region`]), so the endpoint this closes is exactly the one whose
    /// secrets would otherwise have been served. A READ of the opt-in status and of nothing
    /// else: a refused request holds no secret, mints no version and records nothing.
    fn admits(&self, ctx: &OperationContext<'_>) -> bool {
        if crate::state::tag_key_origin(ctx) == crate::state::TagKeyOrigin::Service {
            return true;
        }
        let region = crate::state::request_region(ctx.parts());
        crate::state::region_opt_in::region_is_enabled_for_account(
            &*self.engine,
            &region,
            SystemTime::now(),
        )
    }
}

impl<Eng: Send + Sync + 'static> std::fmt::Debug for RegionAdmission<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegionAdmission").finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for RegionAdmission<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read inside this block and not held past it:
            // `&dyn ErasedServiceDefinition` is not `Sync`, and the future returned here is
            // `Send`. Only the operation this layer hands the request to — which is
            // `Send + Sync` — crosses the await below.
            let served = {
                let definition = svc.definition();
                if self.admits(ctx) {
                    // NOT a re-route: the key and the operation are the ones the generated
                    // table's own protocol resolves, so the request is served by exactly the
                    // path it was served by before this layer existed. A key the model does
                    // not name keeps the routing answer it already had.
                    match definition.protocol().routing_key(req).ok() {
                        None => Ok(definition.routing_error_response(req)),
                        Some(key) => match definition.routing_table().get(key) {
                            Some(operation) => Err(operation),
                            None => Ok(definition.routing_error_response(req)),
                        },
                    }
                } else {
                    Ok(region_not_enabled_response(definition, req))
                }
            };
            match served {
                Ok(response) => response,
                Err(operation) => operation.run(svc, req, ctx).await,
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so this layer
        // cannot weaken the schemes the model declares for it.
        None
    }
}

/// The answer this endpoint gives a request addressed to a Region the account has not turned
/// on: the credential refusal of [`crate::state::region_opt_in`], rendered through the
/// framework's own renderer for this service's envelope — so it carries the status and the
/// shape every other pre-dispatch refusal of this service carries rather than a second,
/// hand-written envelope.
///
/// The class is one no operation of this model declares, and the refusal names no member of
/// the request and nothing of this account's state: it is about the ENDPOINT the request
/// reached.
fn region_not_enabled_response(
    definition: &dyn ErasedServiceDefinition,
    req: &RtRequest,
) -> RtResponse {
    definition.refusal_response(
        ProtocolError::Unauthenticated {
            code: crate::state::region_opt_in::REGION_NOT_ENABLED_CODE,
            message: crate::state::region_opt_in::REGION_NOT_ENABLED_MESSAGE,
        },
        None,
        req,
    )
}
