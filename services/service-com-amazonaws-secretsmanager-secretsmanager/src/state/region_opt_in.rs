// SPDX-License-Identifier: CC0-1.0

//! Whether the REGIONAL endpoint a request reached serves this account at all.
//!
//! Secrets Manager is reached through a regional endpoint, and an account reaches a Region
//! only once that Region is on for it: the Regions AWS turns on for every account, plus the
//! opt-in Regions the account has enabled for itself. A request addressed to a Region the
//! account has NOT turned on is refused rather than served — never answered with an empty
//! listing, which is byte-for-byte what an enabled Region holding no secret answers, so a
//! client sweeping the partition to inventory or rotate its secrets would read a Region it
//! cannot reach at all as one it examined and found clean.
//!
//! Which Regions are on for an account is not this service's state: the Account API owns it
//! (`EnableRegion`, `DisableRegion`, `GetRegionOptStatus`), so the status is read from that
//! service's store on the shared engine — the same records that API answers from. A Region
//! enabled through it therefore serves this service's requests from the moment the opt-in
//! settles, and one disabled again stops serving them, with no second copy of the opt-in kept
//! here.
//!
//! The admission itself is applied ahead of every operation
//! ([`crate::service::region_admission`]), because it is a fact of the endpoint the request
//! reached rather than a rule of the operation it named.

use std::time::SystemTime;

/// The code a request addressed to a Region the account has not turned on is refused with:
/// the unknown-credential code of this `awsJson` service — the same code it answers a
/// credential it cannot resolve with (`crate::service` names it for the authentication
/// layer), because a credential presented at a Region the account cannot use speaks for no
/// caller there.
///
/// Not an error any operation of this model declares: the opt-in is a rule about the
/// account's credential at a regional front door rather than a modelled Secrets Manager
/// failure, so it is answered as the wire refusal it is.
pub const REGION_NOT_ENABLED_CODE: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: AWS's fixed wording for a credential that resolves to
/// nothing, stated once for the whole tree
/// (`service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`).
///
/// Wholly fixed — neither the Region, nor the operation, nor anything else of the request
/// appears in it — so a caller addressing a Region it may not use learns nothing about this
/// account from the answer.
pub const REGION_NOT_ENABLED_MESSAGE: &str =
    ::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;

/// Whether a request addressed to `region` reaches this account's Secrets Manager at all, as
/// of `at`.
///
/// A Region is open to the account when the Account API reports it `ENABLED_BY_DEFAULT` or
/// `ENABLED`, the two statuses of a Region an account can use. An opt-in that has not settled
/// yet (`ENABLING`), an opt-out in flight (`DISABLING`) and a Region never opted into
/// (`DISABLED`) are Regions the account cannot reach yet or any more, so the endpoint refuses
/// a request addressed to them.
///
/// Opt-in is a fact of a REGION, and only a Region the Account API's published catalog holds
/// carries one: a well-formed code naming no Region of that catalog has no opt-in status to
/// refuse on, so it is not closed here — the credential scope a request is read as addressing
/// is caller-controlled text ([`super::request_region`]), and this gate answers what AWS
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
/// LOCKING: this takes the ACCOUNT store's lock and none of this service's own, so it is asked
/// before a handler takes ours. The work under that lock is one lookup.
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
