// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION ahead of every operation this service serves: whether the regional
//! endpoint a request reached serves this account at all.
//!
//! An account reaches a Region only once that Region is turned on for it — the Regions AWS
//! turns on for every account, plus the opt-in Regions the account has enabled. A Region the
//! account has NOT turned on serves it nothing: every request addressed to that endpoint is
//! REFUSED, rather than answered, which is what lets a client tell "this Region is not
//! available to me" from "this Region holds nothing of mine". Answering the second where the
//! first is true is what makes a sweep over the partition's Regions read a Region the account
//! cannot call at all as one it can — and, where the answer would be served out of this
//! account's own store, report one Region's state machines as another Region's.
//!
//! Which Regions are on for an account is NOT this service's state: the Account API owns it
//! (`EnableRegion`, `DisableRegion`, `GetRegionOptStatus`), so the status is read from that
//! service's store on the shared engine — the same place that API answers from, and the same
//! place the service that PUBLISHES each Region's opt-in status reads it. A Region enabled
//! through that API therefore serves this service's requests from the moment its opt-in
//! settles, and one disabled again stops serving them, without a second copy of the opt-in
//! being kept here.
//!
//! The gate is ONE wrapper round the dispatch [`crate::service::EmulatedService`] hands the
//! router, in front of the identity decision and so in front of every handler, rather than a
//! line in each operation: the admission is a fact of the ENDPOINT the request reached and
//! not of the operation it named, so every answer of this service is owed it. It sits ahead
//! of the identity decision because AWS refuses such a request while resolving the
//! CREDENTIAL, before it decides what that credential may do.
//!
//! What is held to the rule is a CLIENT's request. The call one emulated service makes INTO
//! this one in-process presents the emulator's own root credential rather than an account's
//! credential at a regional front door, and nothing a client sends can claim to be one
//! ([`is_in_process_call`]), so such a hop is admitted.
//!
//! The refusal is rendered through the service's OWN definition, so it leaves this endpoint
//! in the same `awsJson1_0` envelope — and under the same request-id report — as every other
//! pre-dispatch refusal. It names no member of the request and nothing of this account's
//! state.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use ::std::sync::Arc;
use ::std::time::SystemTime;

/// The error code a request addressed to a Region the account has not turned on is refused
/// with: the code the `awsJson` family spells the unknown-credential class with, which is the
/// code this endpoint answers a credential that is not valid where it was presented by.
///
/// Not an error any operation's model declares — the opt-in rule is an account/credential rule
/// rather than a modelled Step Functions failure — so it is answered as the wire refusal it
/// is, in this service's own `awsJson1_0` error envelope.
pub const REGION_NOT_ENABLED_CODE: &str = "UnrecognizedClientException";

/// The sentence that refusal states: AWS's own fixed wording for a credential that resolves to
/// nothing, which the tree states once (`service_common::authentication_refusal`).
///
/// Wholly fixed — neither the Region, nor the action, nor anything else of the request is in
/// it — because the layer that states it has not read the request as any operation's input,
/// and a caller addressing a Region it may not use learns nothing about this account from it.
pub const REGION_NOT_ENABLED_MESSAGE: &str =
    ::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;

/// Whether a request addressed to `region` reaches this account's Step Functions at all, as of
/// `at`.
///
/// A Region is open to the account when the Account API reports it `ENABLED_BY_DEFAULT` or
/// `ENABLED`: those are the two statuses of a Region an account can use. An opt-in whose
/// transition has not settled yet (`ENABLING`), an opt-out in flight (`DISABLING`) and a
/// Region never opted into (`DISABLED`) are all Regions the account cannot reach yet or any
/// more, so the endpoint refuses them.
///
/// Opt-in is a fact of a REGION, and only a Region the Account API's published catalog holds
/// carries one: a well-formed code naming no Region of that catalog has no opt-in status to
/// refuse on, so it is not closed here — the credential scope a request carries is
/// caller-controlled text ([`crate::state::request_region`]), and this gate answers what AWS
/// publishes about Regions rather than reading authorization out of that text.
///
/// `false` for an opt-in Region whose status cannot be read at all (the account store holds no
/// record for this account, or the engine is not the shared in-memory one): nothing has opted
/// the Region in, which is the status the catalog itself gives it.
///
/// A READ throughout: the status is settled from the clock by a pure function of the stored
/// record, so gating a request writes nothing and a later reader of that store sees exactly
/// what it would have seen.
///
/// LOCKING: this takes the ACCOUNT store's lock, and nothing of this service's own, so it is
/// asked before a handler takes ours. The work under that lock is one lookup.
pub fn region_is_enabled_for_account<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    at: SystemTime,
) -> bool {
    use ::service_com_amazonaws_account_account as account;
    use account::state::{RegionKind, RegionOptState};

    let Some(kind) = account::state::region_kind(region) else {
        return true;
    };
    if kind == RegionKind::EnabledByDefault {
        return true;
    }
    let settled = account::state::service_state(engine).and_then(|store| {
        let store = store.lock();
        store
            .account(::engine::emulator_account_id())
            .map(|record| record.region_opt_state(region, kind, at))
    });
    matches!(
        settled,
        Some(RegionOptState::EnabledByDefault | RegionOptState::Enabled)
    )
}

/// Whether the request arrived through the IN-PROCESS callback one emulated service calls
/// another with, rather than from a client outside the emulator.
///
/// Such a call carries the chain-depth extension the framework stamps on every callback
/// ([`::smithy_server_runtime::CallbackRecursionDepth`]), which an external request carries
/// none of — so it is the one thing about a request a caller outside this process cannot state
/// for itself. The stamp is always the NEXT depth of the chain, so it is never zero.
///
/// The opt-in is a rule about the account's own CREDENTIAL at a regional front door, and the
/// call one emulated service makes into this one presents none: it is this process reaching
/// its own store on behalf of a client it already served elsewhere.
pub fn is_in_process_call(parts: &::http::request::Parts) -> bool {
    parts
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
        .is_some_and(|depth| depth.0 > 0)
}

/// Serves the dispatch this service wraps, for a request the Region it addresses admits.
pub struct RegionAdmitted<Eng, O> {
    /// The shared engine, so the opt-in read is the one the Account API answers from rather
    /// than a second copy of it.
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
        if is_in_process_call(ctx.parts()) {
            return true;
        }
        region_is_enabled_for_account(
            &*self.engine,
            &crate::state::request_region(ctx.parts()),
            SystemTime::now(),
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
/// on: the credential-scope refusal above, rendered in this service's own `awsJson1_0` error
/// envelope by the framework's own renderer.
///
/// Stated as the UNAUTHENTICATED refusal it is, which is what carries the status AWS answers
/// it at: a Region the account has not turned on has no principal to speak for a request
/// addressed to it, so the caller is told its credential is not valid there rather than being
/// denied the action or handed an empty result.
fn region_not_enabled_response(svc: &dyn Service, req: &RtRequest) -> RtResponse {
    svc.definition().refusal_response(
        ProtocolError::Unauthenticated {
            code: REGION_NOT_ENABLED_CODE,
            message: REGION_NOT_ENABLED_MESSAGE,
        },
        None,
        req,
    )
}
