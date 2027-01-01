// SPDX-License-Identifier: CC0-1.0

//! Which `@required` members a refusal of this service STATES when a request leaves several
//! of them unstated, and in what order.
//!
//! # The rule this module implements
//!
//! A request that leaves several required members unstated is one request with several
//! defects, and this service states them all in one envelope — `N validation errors detected:`
//! over one `Value null at '<member path>' failed to satisfy constraint: Member must not be
//! null` clause per member. The clauses come out in the member paths' own order, which is the
//! order the recorded refusal of an investment distribution states `accountId`,
//! `investmentAmount.currencyAmount` and `investmentAmount.currencyCode` in — not the order
//! the read reaches them in, since the model declares `currencyCode` before `currencyAmount`.
//!
//! # What this module does NOT do
//!
//! It does not find the members. Absence is raised while the request is READ, and a read stops
//! at the first member it cannot build, so the members behind that one are found by the
//! tree's own re-reading walk ([`::service_common::unstated_members`]): that walk drives the
//! operation's own generated deserializer, decides nothing for itself about which members a
//! shape requires, and is bounded both in passes and in the positions those passes read. This
//! module is the two things that are THIS service's: whether the walk is asked at all, and the
//! order the clauses it found are stated in.

use ::aws_smithy_schema_server::constraints::Violation;

/// Whether the re-reading walk could add anything to `violations`: the shared guard, asked
/// here so the validation layer states the question once.
pub(super) fn worth_walking(violations: &[Violation]) -> bool {
    ::service_common::unstated_members::worth_walking_absences(violations)
}

/// `violations` with every member `omitted` names stated, in the order this service's clauses
/// come out in — the member paths' own ([`::service_common::validation_message`] owns that
/// order, so it is not spelled again here).
///
/// A no-op for a refusal the walk could add nothing to, which is the shared guard's own answer
/// ([`worth_walking`]): the violations are then handed back exactly as the framework reported
/// them.
pub(super) fn stated_in_path_order(violations: Vec<Violation>, omitted: &[String]) -> Vec<Violation> {
    let stated = ::service_common::unstated_members::stating_every_absence(violations, omitted);
    ::service_common::validation_message::in_member_path_order(&stated)
        .into_iter()
        .cloned()
        .collect()
}
