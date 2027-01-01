// SPDX-License-Identifier: CC0-1.0

//! The ON-DEMAND capacity ceiling a table carries: the maximum request units it serves.
//!
//! "Sets the maximum number of read and write units for the specified on-demand table. If
//! you use this parameter, you must specify `MaxReadRequestUnits`,
//! `MaxWriteRequestUnits`, or both" (the `OnDemandThroughput` doc), and each member is
//! set and cleared through the SAME member: "To specify a maximum `OnDemandThroughput` on
//! your table, set the value of `MaxReadRequestUnits` as greater than or equal to 1. To
//! remove the maximum `OnDemandThroughput` that is currently set on your table, set the
//! value of `MaxReadRequestUnits` to -1" (`OnDemandThroughput$MaxReadRequestUnits`, which
//! `MaxWriteRequestUnits` repeats).
//!
//! So the pair is TWO INDEPENDENT settings, each of which a request may set, clear or
//! leave alone — which is what this module holds, and what [`OnDemandCeilings::apply`]
//! moves. The removal value REMOVES the setting, so a dimension a request cleared with it
//! has no maximum and is reported as having none, exactly like a dimension no request ever
//! named — and a resource NEITHER dimension has a maximum for carries no such setting at
//! all, so it reports no `OnDemandThroughput` ([`OnDemandCeilings::describe`]).
//!
//! What the pair means to a REQUEST is here too: the maximum request units in force for an
//! on-demand resource, which is what admission holds its requests to
//! ([`OnDemandCeilings::write_in_force`] / [`OnDemandCeilings::read_in_force`]).

use crate::ops::types::OnDemandThroughput;

use super::RequestError;

/// The value that CLEARS a ceiling: "To remove the maximum `OnDemandThroughput` that is
/// currently set on your table, set the value of `MaxReadRequestUnits` to -1"
/// (`OnDemandThroughput$MaxReadRequestUnits`). It is how a request asks for the maximum to
/// be REMOVED rather than a maximum a resource can carry, so nothing reports it back.
pub const NO_ON_DEMAND_CEILING: i64 = -1;

/// The smallest ceiling that can be SET: "set the value of `MaxReadRequestUnits` as
/// greater than or equal to 1" (that member's doc).
pub const MIN_ON_DEMAND_CEILING: i64 = 1;

/// The on-demand ceilings in force for one table: the maximum read and write request
/// units it serves, each absent when the table has no maximum for that dimension.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OnDemandCeilings {
    /// "Maximum number of read request units for the specified table"
    /// (`OnDemandThroughput$MaxReadRequestUnits`).
    pub max_read_request_units: Option<i64>,
    /// "Maximum number of write request units for the specified table"
    /// (`OnDemandThroughput$MaxWriteRequestUnits`).
    pub max_write_request_units: Option<i64>,
}

impl OnDemandCeilings {
    /// The pair a request's `OnDemandThroughput` asks for, applied over the pair in force:
    /// a member the request names at `-1` clears that ceiling, a member it names at 1 or
    /// more sets it, and a member it leaves out leaves that ceiling exactly as it was.
    pub fn apply(self, requested: Option<&OnDemandThroughput>) -> Self {
        let Some(requested) = requested else {
            return self;
        };
        Self {
            max_read_request_units: moved(
                self.max_read_request_units,
                requested.max_read_request_units,
            ),
            max_write_request_units: moved(
                self.max_write_request_units,
                requested.max_write_request_units,
            ),
        }
    }

    /// The pair as `TableDescription$OnDemandThroughput` reports it, or `None` for a
    /// resource with NO maximum at all.
    ///
    /// `OnDemandThroughput` is the maximum-request-units SETTING — "to specify a maximum
    /// `OnDemandThroughput` on your table, set the value of `MaxReadRequestUnits` as
    /// greater than or equal to 1. To remove the maximum `OnDemandThroughput` that is
    /// currently set on your table, set the value of `MaxReadRequestUnits` to -1"
    /// (`OnDemandThroughput$MaxReadRequestUnits`) — so what is reported is the maximum IN
    /// FORCE for each dimension, and a dimension that has none is reported for no more than
    /// a dimension no request ever named: [`NO_ON_DEMAND_CEILING`] is how a request ASKS for
    /// the removal, not a maximum a resource holds. A resource with a maximum in neither
    /// dimension has no such setting at all.
    pub fn describe(self) -> Option<OnDemandThroughput> {
        (self.max_read_request_units.is_some() || self.max_write_request_units.is_some())
            .then_some(OnDemandThroughput {
                max_read_request_units: self.max_read_request_units,
                max_write_request_units: self.max_write_request_units,
            })
    }

    /// The WRITE ceiling in force for this on-demand resource, and what a request past it
    /// is refused for ([`in_force`]).
    pub fn write_in_force<T>(self, quota: i64, configured: T, account_quota: T) -> (i64, T) {
        in_force(
            self.max_write_request_units,
            quota,
            configured,
            account_quota,
        )
    }

    /// The READ ceiling in force for it, by the same rule ([`in_force`]).
    pub fn read_in_force<T>(self, quota: i64, configured: T, account_quota: T) -> (i64, T) {
        in_force(self.max_read_request_units, quota, configured, account_quota)
    }
}

/// The ceiling in force for one direction of an ON-DEMAND resource, and what a request
/// past it is refused for: the maximum the resource CONFIGURES, where it has one no higher
/// than the quota, and otherwise the account-level quota.
///
/// "Sets the maximum number of read and write units for the specified on-demand table"
/// (the `OnDemandThroughput` doc) is a maximum a caller asks for, while the quota is the
/// one the account holds without asking — "per table – 40,000 read request units and
/// 40,000 write request units" ("Service, Account, and Table Quotas in Amazon DynamoDB",
/// "Throughput default quotas") — so the request rate the resource serves is bounded by
/// whichever of the two binds, and the refusal names that one: the model states them as
/// different limit types (`MaxOnDemandThroughputExceeded` and `AccountLimitExceeded` on
/// `ThrottlingReason$reason`), which is what `configured` and `account_quota` carry here. A
/// maximum set AT the quota is still the caller's own setting, so it is reported as the
/// configured one.
///
/// One rule for both directions, so a read and a write of one resource cannot resolve
/// their ceiling differently.
/// A dimension carrying the REMOVAL value has no maximum of its own — "to remove the
/// maximum `OnDemandThroughput` that is currently set on your table, set the value of
/// `MaxReadRequestUnits` to -1" — so it is held to the account-level quota, exactly like a
/// dimension no maximum was ever set for.
fn in_force<T>(maximum: Option<i64>, quota: i64, configured: T, account_quota: T) -> (i64, T) {
    match maximum {
        Some(maximum) if (MIN_ON_DEMAND_CEILING..=quota).contains(&maximum) => {
            (maximum, configured)
        }
        _ => (quota, account_quota),
    }
}

/// One ceiling after a request that may or may not have named it: the maximum the request
/// named where it named one, NO maximum where it named the removal value — that value
/// removes the setting rather than becoming it — and the one in force where the request
/// named neither.
fn moved(in_force: Option<i64>, requested: Option<i64>) -> Option<i64> {
    match requested {
        None => in_force,
        Some(NO_ON_DEMAND_CEILING) => None,
        Some(units) => Some(units),
    }
}

/// The pair the call that REMOVED a maximum answers with: the maxima in force (`reported`,
/// what every later read states) with the removal value put back for each dimension this
/// request asked to remove.
///
/// "To remove the maximum `OnDemandThroughput` that is currently set on your table, set the
/// value of `MaxReadRequestUnits` to -1" (`OnDemandThroughput$MaxReadRequestUnits`): the call
/// that performs such a removal states it, through the member it was asked through, so a
/// caller reads its own removal back off the answer — while a dimension with no maximum is
/// reported by no later read ([`OnDemandCeilings::describe`]). A dimension the request SET, or
/// left alone, is reported as the maximum in force in both places.
#[must_use]
pub fn stating_requested_removals(
    reported: Option<OnDemandThroughput>,
    requested: Option<&OnDemandThroughput>,
) -> Option<OnDemandThroughput> {
    let Some(requested) = requested else {
        return reported;
    };
    let removed = |asked: Option<i64>| asked == Some(NO_ON_DEMAND_CEILING);
    if !removed(requested.max_read_request_units) && !removed(requested.max_write_request_units) {
        return reported;
    }
    let mut stated = reported.unwrap_or_default();
    if removed(requested.max_read_request_units) {
        stated.max_read_request_units = Some(NO_ON_DEMAND_CEILING);
    }
    if removed(requested.max_write_request_units) {
        stated.max_write_request_units = Some(NO_ON_DEMAND_CEILING);
    }
    Some(stated)
}

/// Hold every `OnDemandThroughput` member a request names to the values the model's doc
/// gives it: 1 or more SETS the ceiling, and -1 REMOVES it. Anything else — zero, or a
/// negative number that is not the removal value — asks for a maximum the capacity model
/// has no meaning for, so the request is refused whatever the table's state.///
/// AWS states that as a RANGE refusal: the member the request asked the ceiling through,
/// the setting it belongs to and the resource it was asked for, and nothing of the value
/// sent or of the bounds it fell outside — the same sentence for a figure below the
/// minimum and for any other value the member does not take.
pub fn check_on_demand_ceiling_values(
    requested: Option<&OnDemandThroughput>,
) -> Result<(), RequestError> {
    let Some(requested) = requested else {
        return Ok(());
    };
    for (member, value) in [
        ("MaxReadRequestUnits", requested.max_read_request_units),
        ("MaxWriteRequestUnits", requested.max_write_request_units),
    ] {
        if let Some(value) = value {
            if value != NO_ON_DEMAND_CEILING && value < MIN_ON_DEMAND_CEILING {
                return Err(RequestError::Validation(
                    on_demand_ceiling_out_of_range_message(member),
                ));
            }
        }
    }
    Ok(())
}

/// AWS's text for a ceiling value the member does not take, over the member it was asked
/// through.
///
/// Fixed text around that one member name: the sentence states the request asked for a
/// figure outside the range the setting admits, and names the resource the ceiling was
/// asked for — the table — rather than echoing the figure or the bounds, so it reads the
/// same for every value no ceiling can hold.
pub fn on_demand_ceiling_out_of_range_message(member: &str) -> String {
    format!(
        "One or more parameter values were invalid: Requested {member} for OnDemandThroughput \
         for table is outside of valid range"
    )
}
