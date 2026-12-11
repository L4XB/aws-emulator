// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION ahead of every operation this service serves: whether the regional
//! endpoint a request reached serves this account at all.
//!
//! CloudWatch Logs is reached through a REGIONAL endpoint, and a Region the account has not
//! turned on serves it nothing ([`crate::state::region_opt_in`]). So a request addressed there
//! is REFUSED before anything of it is read — before the usage count, before the IAM decision
//! and before any handler — rather than answered: an answer served from this account's store
//! would report one Region's resources at every Region's endpoint, which is byte-identical to
//! what an available, empty Region answers, so a client sweeping the partition's Regions would
//! read a Region it cannot call at all as one it can and count the same resource once per
//! Region swept.
//!
//! It is ONE wrapper round each dispatch [`crate::service::EmulatedService`] hands the router
//! — the routing table's own, the two event-stream routes, and the HTTP planes this service's
//! model binds no operation for — rather than a line in each handler, because the admission is
//! a fact of the ENDPOINT the request reached and not of the operation it named: every answer
//! of this service is owed it, whichever layer would have built it.
//!
//! A request carrying no SigV4 credential scope names no Region of its own, so it is read as
//! addressed to this emulator's default Region ([`crate::state::request_region`]) and admitted
//! there — which is what leaves the bearer-credential ingestion plane answering exactly as it
//! did, while the same endpoint reached with a SIGNED request is held to the Region that
//! request signed for.
//!
//! What is held to the rule is a CLIENT's request. The call one emulated service makes INTO
//! this one in-process presents the emulator's own root credential rather than an account's
//! credential at a regional front door, and nothing a client sends can claim to be one
//! ([`crate::state::region_opt_in::is_in_process_call`]), so such a hop is admitted.
//!
//! The refusal is rendered through the service's OWN definition, so it leaves this endpoint in
//! the same `awsJson` envelope — and under the same request-id report — as every other
//! pre-dispatch refusal, rather than through a second hand-written envelope. It names no
//! member of the request and nothing of this account's state.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use ::std::sync::Arc;

/// Serves the dispatch this service wraps, for a request the Region it addresses admits.
pub struct RegionAdmitted<Eng, O> {
    /// The shared engine, so the opt-in read is the one the Account API answers from
    /// ([`crate::state::region_opt_in`]) rather than a second copy of it.
    engine: Arc<Eng>,
    /// The dispatch a request the Region admits is served by.
    operation: O,
}

impl<Eng, O> RegionAdmitted<Eng, O> {
    /// Admit `operation`'s requests by the Region they address, reading the account's opt-in
    /// state through the shared engine.
    pub fn new(engine: Arc<Eng>, operation: O) -> Self {
        Self { engine, operation }
    }
}

impl<Eng, O> RegionAdmitted<Eng, O>
where
    Eng: Send + Sync + 'static,
{
    /// Whether the endpoint this request reached serves this account at all.
    ///
    /// The Region read is the one every handler of this service reads the request as addressed
    /// to ([`crate::state::request_region`]), so the endpoint this closes is exactly the one
    /// whose resources would otherwise have been served.
    fn admits(&self, ctx: &OperationContext<'_>) -> bool {
        if crate::state::region_opt_in::is_in_process_call(ctx.parts()) {
            return true;
        }
        crate::state::region_opt_in::region_is_enabled_for_account(
            &*self.engine,
            &crate::state::request_region(ctx.parts()),
            ::std::time::SystemTime::now(),
        )
    }
}

impl<Eng, O> ErasedOperation for RegionAdmitted<Eng, O>
where
    Eng: Send + Sync + 'static,
    O: ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            if !self.admits(ctx) {
                // The service's model-derived half is read inside this block and not held
                // past it: `&dyn ErasedServiceDefinition` is not `Sync`, and the future
                // returned here is `Send`.
                return region_not_enabled_response(svc, req);
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped dispatch's own answer: wrapping must not change which schemes sign an
        // operation.
        self.operation.auth_schemes()
    }
}

/// The answer this endpoint gives a request addressed to a Region the account has not turned
/// on: the credential-scope refusal of [`crate::state::region_opt_in`], rendered in this
/// service's own `awsJson` error envelope by the framework's own renderer.
///
/// Stated as the UNAUTHENTICATED refusal it is, which is what carries the status AWS answers
/// it at: a Region the account has not turned on has no principal to speak for a request
/// addressed to it, so the caller is told its credential is not valid there rather than being
/// denied the action or handed an empty result.
fn region_not_enabled_response(svc: &dyn Service, req: &RtRequest) -> RtResponse {
    svc.definition().refusal_response(
        ProtocolError::Unauthenticated {
            code: crate::state::region_opt_in::REGION_NOT_ENABLED_CODE,
            message: crate::state::region_opt_in::REGION_NOT_ENABLED_MESSAGE,
        },
        None,
        req,
    )
}
