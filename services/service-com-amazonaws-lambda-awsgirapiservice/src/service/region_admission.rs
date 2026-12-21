// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION ahead of every operation this service's API front door serves: whether
//! the regional endpoint a request reached serves this account at all.
//!
//! Lambda is reached through a REGIONAL endpoint, and a Region the account has not turned on
//! serves it nothing ([`crate::state::region_opt_in`] holds the rule, the code and the
//! sentence). So a request addressed there is REFUSED before anything of it is read — before
//! the audit record, before the IAM decision and before any handler — rather than answered: an
//! answer served out of this account's store would report one Region's functions at every
//! Region's endpoint, which is byte-identical to what an available, empty Region answers, so a
//! client sweeping the partition's Regions would read a Region it cannot call at all as one it
//! can, count the same function once per Region swept, and be handed ARNs naming a Region other
//! than the endpoint they came from.
//!
//! It is ONE wrapper round each dispatch this service mounts rather than a line in each
//! handler, because the admission is a fact of the ENDPOINT the request reached and not of the
//! operation it named: an account-wide listing, a read of one function, a create, a delete and
//! an invocation are refused alike. It wraps the dispatch INSIDE
//! [`crate::service::StatedPerOperation`] and the audit recorder, so a request it admits is
//! served, recorded and worded exactly as it was before, and a request it refuses is recorded
//! as nothing and changes nothing.
//!
//! What is held to the rule is a CLIENT's request. The opt-in is a rule about the account's own
//! credential at a regional front door, and the call one emulated service makes INTO this one
//! in-process presents none of that — it is this process reaching its own store for a caller it
//! already served elsewhere — so such a call is admitted, read through this crate's one reading
//! of which path a request arrived on ([`crate::state::tag_key_origin`]).
//!
//! The two endpoint planes this service publishes addresses of are NOT wrapped, because neither
//! is the account's regional API endpoint and neither can serve another Region's state: a
//! download location is PRESIGNED for the one credential scope it was minted under
//! (`crate::state::download_location`), so a fetch cannot be re-signed for another Region's
//! scope at all, and a function URL is a per-function address this service minted
//! ([`crate::service::function_url`]), reached by the url id rather than by a Region, which only
//! exists while the function behind it does.
//!
//! The refusal is rendered through the service's OWN definition, so it leaves this endpoint in
//! the same `restJson1` envelope — and under the same request-id report
//! ([`crate::service::request_id_header`]) — as every other pre-dispatch refusal, rather than
//! through a second hand-written envelope. It names no member of the request and nothing of
//! this account's state.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use ::std::sync::Arc;

/// Serves the dispatch it wraps, for a request the Region it addresses admits.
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
    /// whose functions would otherwise have been served. A READ of the opt-in status and of
    /// nothing else: a refused request stores no function, mints no version and records
    /// nothing.
    fn admits(&self, ctx: &OperationContext<'_>) -> bool {
        if crate::state::tag_key_origin(ctx) == crate::state::TagKeyOrigin::Service {
            return true;
        }
        crate::state::region_opt_in::region_is_enabled_for_account(
            &*self.engine,
            &crate::state::request_region(ctx),
            ::std::time::SystemTime::now(),
        )
    }
}

impl<Eng, O> ::std::fmt::Debug for RegionAdmitted<Eng, O> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("RegionAdmitted").finish_non_exhaustive()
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
/// service's own error envelope by the framework's own renderer, and naming the request it
/// answered as every other answer of this service does.
///
/// Stated as the UNAUTHENTICATED refusal it is, which is what carries the status AWS answers it
/// at: a Region the account has not turned on has no principal to speak for a request addressed
/// to it, so the caller is told its credential is not valid there rather than being denied the
/// action or handed an empty result.
fn region_not_enabled_response(svc: &dyn Service, req: &RtRequest) -> RtResponse {
    super::request_id_header::with_request_id_header(svc.definition().refusal_response(
        ProtocolError::Unauthenticated {
            code: crate::state::region_opt_in::REGION_NOT_ENABLED_CODE,
            message: crate::state::region_opt_in::REGION_NOT_ENABLED_MESSAGE,
        },
        None,
        req,
    ))
}
