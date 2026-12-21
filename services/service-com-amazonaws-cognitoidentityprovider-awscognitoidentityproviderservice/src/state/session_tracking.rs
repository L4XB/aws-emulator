// SPDX-License-Identifier: CC0-1.0

//! The POOL-WIDE session configuration a user pool holds: whether the pool
//! tracks its users' token sessions, and how many of them one user may hold at
//! once.
//!
//! A pool holds ONE such configuration, replaced whole by the operation that
//! sets it and rendered by the operation that reports it, so both read the
//! values here rather than assembling them twice. A pool that nothing has
//! configured holds NO configuration and reports the documented defaults:
//! "If you have never called SetUserPoolSessionConfiguration for the user pool,
//! this operation returns the default values: UserSessionTracking as DISABLED
//! and a MaxPerUser value of 20" (`GetUserPoolSessionConfiguration` in this
//! service's model).

use super::*;

/// `UserSessionTrackingType`'s value for a pool that does NOT track its users'
/// sessions server-side: "Set this value to ENABLED to turn on server-side
/// session tracking, or DISABLED to turn it off"
/// (`SetUserPoolSessionConfiguration.UserSessionTracking` in this service's
/// model); one of the modelled
/// [`crate::ops::types::USER_SESSION_TRACKING_TYPE_VALUES`], and the one a pool
/// nothing has configured reports ([`DEFAULT_USER_SESSION_TRACKING`]).
pub const USER_SESSION_TRACKING_DISABLED: &str = "DISABLED";

/// The `UserSessionTracking` a pool no `SetUserPoolSessionConfiguration` has
/// reached reports: that operation "returns the default values:
/// UserSessionTracking as DISABLED and a MaxPerUser value of 20"
/// (`GetUserPoolSessionConfiguration` in this service's model).
pub const DEFAULT_USER_SESSION_TRACKING: &str = USER_SESSION_TRACKING_DISABLED;

/// The `TokenSession.MaxPerUser` such a pool reports, from that same sentence —
/// also the documented default of the member itself ("The minimum value is 1 and
/// the maximum value is 100. The default is 20",
/// `UserPoolTokenSessionConfigType.MaxPerUser`).
pub const DEFAULT_MAX_SESSIONS_PER_USER: i32 = 20;

/// The feature a tier refusal names for pool-wide session tracking:
/// `SetUserPoolSessionConfiguration` is "The user pool must be in the Essentials
/// or Plus tier. Otherwise, this operation returns a
/// FeatureUnavailableInTierException" (this service's model), reported through
/// [`feature_unavailable_in_tier_message`] the way every other tier refusal of
/// this service is.
pub const USER_SESSION_TRACKING_FEATURE: &str = "User Session Tracking";

/// The pool-wide session configuration one `SetUserPoolSessionConfiguration`
/// stored, or the documented defaults for a pool none has reached.
///
/// It exists because the operation that sets this configuration and the one that
/// reports it model the same three members in two distinct generated output
/// structs, which would otherwise assemble the stored configuration twice —
/// exactly as [`MfaConfig`] does for the pool's MFA configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSessionConfiguration {
    /// Whether the pool tracks its users' sessions, a
    /// `UserSessionTrackingType` value.
    pub user_session_tracking: String,
    /// "The maximum number of active token sessions that a user can have across
    /// the user pool" (`UserPoolTokenSessionConfigType.MaxPerUser`).
    pub max_sessions_per_user: i32,
}

impl Default for PoolSessionConfiguration {
    /// The configuration a pool nothing has configured reports: the values
    /// `GetUserPoolSessionConfiguration` documents for a pool
    /// `SetUserPoolSessionConfiguration` has never been called for.
    fn default() -> Self {
        Self {
            user_session_tracking: DEFAULT_USER_SESSION_TRACKING.to_string(),
            max_sessions_per_user: DEFAULT_MAX_SESSIONS_PER_USER,
        }
    }
}

impl PoolSessionConfiguration {
    /// The `TokenSession` member this configuration renders as.
    #[must_use]
    pub fn to_token_session(&self) -> UserPoolTokenSessionConfigType {
        UserPoolTokenSessionConfigType {
            max_per_user: self.max_sessions_per_user,
        }
    }
}

impl UserPool {
    /// The pool-wide session configuration this pool REPORTS: the one a call
    /// stored, or the documented defaults while none has.
    ///
    /// A pure read — the defaults are computed rather than written, so the first
    /// report of them does not become a stored configuration and a later
    /// `SetUserPoolSessionConfiguration` is still the first call to configure the
    /// pool.
    #[must_use]
    pub fn session_configuration(&self) -> PoolSessionConfiguration {
        self.session_configuration
            .clone()
            .unwrap_or_default()
    }

    /// Replace this pool's session configuration with `configuration`.
    ///
    /// The operation that writes it "performs a full replacement of the
    /// pool-level session configuration; every request parameter is required"
    /// (`SetUserPoolSessionConfiguration` in this service's model), so the whole
    /// configuration is written at once and nothing of an earlier one survives.
    pub fn set_session_configuration(&mut self, configuration: PoolSessionConfiguration) {
        self.session_configuration = Some(configuration);
    }
}
