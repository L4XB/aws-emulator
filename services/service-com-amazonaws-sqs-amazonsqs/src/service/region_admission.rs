// SPDX-License-Identifier: CC0-1.0

//! The REGION ADMISSION in front of every request this endpoint serves: whether the regional
//! endpoint the request reached serves this account at all.
//!
//! Amazon SQS is reached through a REGIONAL endpoint, and an account reaches a Region only
//! once that Region is turned on for it. A request addressed to a Region the account has not
//! turned on is therefore refused ahead of every operation — in the two wrappers every
//! request this service claims passes through ([`super::QueryCompatibleErrors`] for the JSON
//! request form, [`super::query_protocol::QueryServedApi`] for the AWS Query one) rather than
//! in a handler: it is a fact of the ENDPOINT the request reached and not of the operation it
//! named, so an account-wide listing, a read of one queue, a create and a send are all
//! refused alike. Which Regions are on for the account is the Account API's own state, read
//! through [`crate::state::region_opt_in`].
//!
//! What is held to the rule is a CLIENT's request: the opt-in is a fact of the account's own
//! credential at a regional front door, which the in-process hop one emulated service makes
//! into this one presents none of (see [`is_in_process_call`]).

use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::OperationContext;

/// The answer a request addressed to a Region the account has not turned on is given, or
/// `None` when the Region it addresses serves this account
/// ([`crate::state::region_opt_in::region_is_enabled_for_account`]).
///
/// A READ of the Region's opt-in status and of nothing else: a refused request reaches no
/// handler, so it holds no queue, mints nothing and counts for nothing.
pub(super) fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    if is_in_process_call(ctx) {
        return None;
    }
    let region = crate::state::request_region(ctx.parts());
    if crate::state::region_opt_in::region_is_enabled_for_account(
        engine,
        &region,
        SystemTime::now(),
    ) {
        return None;
    }
    Some(refusal_response(req))
}

/// Whether the request arrived through the IN-PROCESS callback one emulated service calls
/// another with, rather than from a client outside the emulator.
///
/// Such a call carries the chain-depth extension the framework stamps on every callback
/// ([`::smithy_server_runtime::CallbackRecursionDepth`]), which is the one thing about a
/// request a caller outside this process cannot state for itself; the stamp is always the
/// NEXT depth of the chain, so it is never zero. A delivery another service hands a queue —
/// a notification fanned out to a subscriber, an event bus target, a poller reading a queue
/// for a function — is this process reaching its own store on behalf of a client it already
/// served at that service's own front door, and presents the emulator's own root credential
/// rather than this account's at a regional one.
///
/// Shared with the endpoint's other front-door refusal
/// ([`super::credential_admission`]), which holds a CLIENT's request to its own rule for the
/// same reason, and with the authorization gate, which answers the condition keys a request's own
/// NETWORK PATH fills from it ([`crate::state::authorization`]): the crate's ONE reading of where
/// a request came from, so the two cannot answer differently.
pub(crate) fn is_in_process_call(ctx: &OperationContext<'_>) -> bool {
    ctx.parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
        .is_some_and(|depth| depth.0 > 0)
}

/// That refusal as this endpoint answers it, in the error envelope of the request form the
/// request ARRIVED in, through the one rendering of a front-door refusal this endpoint has
/// ([`super::query_json::authentication_refusal`]).
///
/// The status and the sentence are the same either way
/// ([`crate::state::unresolved_credential`]); WHICH name the class is stated by is the
/// protocol family's, exactly as it is for every other class of this `awsQueryCompatible`
/// endpoint.
fn refusal_response(req: &RtRequest) -> RtResponse {
    super::query_json::authentication_refusal(
        req,
        crate::state::region_opt_in::REGION_NOT_ENABLED_CLASS,
        crate::state::region_opt_in::REGION_NOT_ENABLED_QUERY_CODE,
    )
}

/// The legacy query code of the class this admission answers, for the report every error
/// answer of this `awsQueryCompatible` endpoint carries beside the class its body names
/// (`super::legacy_query_code`, the one place that reports a code off a rendered answer) —
/// and `None` for every other name, which this layer answers for none of.
pub(super) fn legacy_query_code_of_shape(shape: &str) -> Option<&'static str> {
    (shape == crate::state::region_opt_in::REGION_NOT_ENABLED_CLASS)
        .then_some(crate::state::region_opt_in::REGION_NOT_ENABLED_QUERY_CODE)
}
