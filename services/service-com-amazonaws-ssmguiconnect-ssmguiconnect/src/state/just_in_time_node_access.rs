// SPDX-License-Identifier: CC0-1.0

//! Whether the account is enrolled in just-in-time node access in the Region a request was
//! signed for — the account-level precondition `UpdateConnectionRecordingPreferences` is
//! gated on.
//!
//! Recording RDP connections is a just-in-time node access feature: an account that has not
//! set that workflow up cannot configure the recording of its sessions, which is the refusal
//! [`super::JUST_IN_TIME_NODE_ACCESS_DISABLED`] reports. The gate is therefore a question
//! about the ACCOUNT's own persisted state, and it is answered from the one place this
//! emulator holds that state: Systems Manager's access-request approval policies, the
//! documents of type `AutoApprovalPolicy` / `ManualApprovalPolicy` whose presence is what
//! turns the workflow on for a Region
//! ([`ssm_store::ComAmazonawsSsmAmazonssmState::has_access_request_approval_policy`], the
//! same predicate that service's own just-in-time node access operations are decided by).
//!
//! Reading that service's store — rather than keeping a second copy of the answer here — is
//! what makes the gate's input reachable by a request: a caller enrolls the account by
//! creating the approval policy through Systems Manager's own `CreateDocument`, and
//! withdraws the enrollment by deleting it, and the next Update sees either. It is the same
//! shape as [`super::authorization`], which reads the IAM and STS stores through their own
//! accessors to decide what the caller may do.
//!
//! The decision is taken per REGION, because an approval policy is a regional document and
//! the recording preferences are themselves a per-account/per-Region singleton: the Region
//! is the one the request's SigV4 credential scope names, read through this crate's ONE
//! reading of that scope ([`super::request_region`]) so this gate and the IAM decision that
//! precedes it answer for the SAME Region, and so the Region a policy is looked up under is
//! exactly the one a `CreateDocument` signed for the same scope stored it under — that
//! reading is Systems Manager's own for precisely this reason.
//!
//! Nothing here writes to either store, and the question is asked with no guard of this
//! service's own state held.
//!
//! ## An answer this emulator could not obtain is not an answer
//!
//! The gate is a question about PERSISTED state, so it has three outcomes rather than two:
//! enrolled, not enrolled, and "this emulator could not reach the store that holds the
//! enrollment at all". The third is an infrastructure failure of the emulator and nothing
//! about the account, so it is never folded into either of the first two — reporting it as
//! "not enrolled" would state as a fact about the account something nothing established,
//! and reporting it as "enrolled" would let a call past a precondition nothing checked. It
//! is answered `None` here and reported by the caller as the modelled server error, which
//! is the rule this crate states for every store handle it cannot obtain
//! ([`super::service_state`]).

use ::service_com_amazonaws_ssm_amazonssm::state as ssm_store;

/// The `message` of the modelled server error a call gets when the store holding the
/// account's enrollment cannot be reached on this engine, i.e. when
/// [`account_is_enrolled`] answers `None`.
///
/// It names the store that could not be read, so it is not mistaken for the one this
/// service holds its own record in: the two are different stores and a call can fail on
/// either.
pub const ENROLLMENT_STORE_UNAVAILABLE: &str =
    "the just-in-time node access enrollment store is unavailable";

/// Whether the account this request speaks for is enrolled in just-in-time node access in
/// the Region the request was signed for, and `None` when the store that holds the
/// enrollment cannot be reached on this engine.
///
/// `Some(false)` for a fresh account, which holds no approval policy anywhere — the state
/// AWS leaves an account in until the workflow is set up — and `Some(false)` again once the
/// policy that enrolled a Region is gone.
///
/// `None` is NOT one of those: it says the question was not answered, because the handle
/// for the store holding the approval policies could not be obtained (see the module docs),
/// and a caller reports it as the modelled server error with
/// [`ENROLLMENT_STORE_UNAVAILABLE`] rather than as a denial.
#[must_use]
pub fn account_is_enrolled<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
) -> Option<bool> {
    let region = super::request_region(parts);
    let ssm = ssm_store::service_state(engine)?;
    let enrolled = ssm.lock().has_access_request_approval_policy(&region);
    Some(enrolled)
}
