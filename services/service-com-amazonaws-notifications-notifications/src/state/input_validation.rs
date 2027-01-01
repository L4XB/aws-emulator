// SPDX-License-Identifier: CC0-1.0

//! The checks this service makes about a request's VALUES, and the refusals they
//! answer with.
//!
//! A modelled constraint — a `@length`, a `@pattern`, an enumerated value set — is
//! enforced by the centralized request walk before any handler runs, and worded by
//! [`crate::service::validation`]. What is left is the values whose admissibility
//! the model cannot state: a Region code that is shaped like one but names no
//! Region, a pagination token that is shaped like one but was not issued by the
//! listing that is being resumed, and a pair of filter values whose RELATION is
//! wrong — the two ends of a time window in the wrong order. All are facts about
//! the REQUEST rather than about the store, so a handler asks them BEFORE it
//! resolves the resource the request names — otherwise a caller that mistyped a
//! Region or carried a stale page token is told the resource it named does not
//! exist, and branches on the wrong error class.
//!
//! The refusals are built here, once per class, so every operation carrying the
//! same member states the same sentence: the `ValidationException` (HTTP 400) the
//! model declares for each of these operations, with its `reason` and `fieldList`
//! populated where the service populates them. WHICH Regions exist and WHICH
//! partition this endpoint answers in are facts about the endpoint rather than
//! wording, and live beside this file in [`super::partition_regions`].
//!
//! Split out of the [`crate::state`] module root so each file holds one concern,
//! and re-exported from it, so a handler reaches these as `crate::state::<item>`
//! like every other primitive there.

use super::partition_regions::{endpoint_partition, is_catalog_region};
use crate::ops::types::{ValidationException, ValidationExceptionField};

/// `fieldValidationFailed`, the `ValidationExceptionReason` a refusal about ONE
/// member of the request carries — "the request has one or more validation errors
/// in the fields it carried", as opposed to `other`. It is what makes the
/// accompanying `fieldList` meaningful: the member each entry names is the member
/// that failed.
pub const VALIDATION_REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// `regions`, the name a `fieldList` entry about the Region LIST of an EventRule
/// carries: the member the request named, as `CreateEventRule` and
/// `UpdateEventRule` both spell it.
pub const REGIONS_FIELD_NAME: &str = "regions";

/// `region`, the name a `fieldList` entry about a single Region carries.
///
/// The member is `notificationHubRegion`, and the field is named by that member's
/// own noun with the resource's name dropped from it — the same reading
/// [`crate::state::not_found_message`]'s identifier labels follow, where a
/// NotificationHub's `notificationHubRegion` is stated as `region`.
pub const REGION_FIELD_NAME: &str = "region";

/// A list of Region codes as this service renders one into a sentence: the entries
/// in the order the request listed them, separated by a comma and a space, inside
/// square brackets.
fn rendered_region_list(regions: &[&str]) -> String {
    format!("[{}]", regions.join(", "))
}

/// The refusal of a `regions` list naming something that is not a Region, or
/// `None` when every entry of it is one.
///
/// The message states the Regions that are not of this partition and the partition
/// they are not of; the `fieldList` names the member that carried them beside the
/// same list, so a client that reads `fieldList` to point at the offending member
/// is pointed at `regions`.
pub fn regions_outside_the_partition(regions: &[String]) -> Option<ValidationException> {
    let outside: Vec<&str> = regions
        .iter()
        .map(String::as_str)
        .filter(|region| !is_catalog_region(region))
        .collect();
    if outside.is_empty() {
        return None;
    }
    let rendered = rendered_region_list(&outside);
    let partition = endpoint_partition();
    Some(ValidationException {
        message: format!("Regions '{rendered}' are not supported in the {partition} partition"),
        reason: Some(VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: REGIONS_FIELD_NAME.to_string(),
            message: rendered,
        }]),
    })
}

/// The refusal of a single Region member naming something that is not a Region, or
/// `None` when it names one. The singular counterpart of
/// [`regions_outside_the_partition`], worded in the singular because one Region is
/// what the member carries.
pub fn region_outside_the_partition(region: &str) -> Option<ValidationException> {
    if is_catalog_region(region) {
        return None;
    }
    let partition = endpoint_partition();
    Some(ValidationException {
        message: format!("Region '{region}' is not supported in the {partition} partition"),
        reason: Some(VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: REGION_FIELD_NAME.to_string(),
            message: region.to_string(),
        }]),
    })
}

/// `Invalid nextToken`, the whole sentence a listing refuses a `nextToken` it did
/// not issue with.
///
/// ONE fixed sentence with nothing interpolated: the token a caller submitted is
/// not rendered back out, so a 4 KB token produces the same four words a garbled
/// short one does.
pub const INVALID_PAGE_TOKEN_MESSAGE: &str = "Invalid nextToken";

/// The refusal every paginated listing of this service answers a `nextToken` that
/// is shaped like a token but was not issued by this listing with — a token from
/// another process, a forged cursor, or one whose bytes were mangled in transit.
///
/// Spelled once, so the listings cannot drift apart, and asked BEFORE the resource
/// a listing is scoped to is resolved: whether the token is one this service issued
/// does not depend on which resource the request named, so a caller holding a stale
/// page token is told its token is stale rather than that the resource is gone.
///
/// It carries the message alone: this refusal is about the pagination the caller is
/// resuming rather than about a field of the request it could correct, so no
/// `reason` and no `fieldList` travel with it.
pub fn invalid_page_token() -> ValidationException {
    ValidationException {
        message: INVALID_PAGE_TOKEN_MESSAGE.to_string(),
        reason: None,
        field_list: None,
    }
}

/// The clause a refusal of a time window states ahead of the two instants it was
/// given, and the one between them.
///
/// Fixed text: `Invalid filter values. Start time <startTime> must be before end
/// time <endTime>`, whose only variable parts are the two instants, which are the
/// request's own.
const REVERSED_WINDOW_OPENING: &str = "Invalid filter values. Start time ";
const REVERSED_WINDOW_REQUIREMENT: &str = " must be before end time ";

/// One bound of that sentence: the instant as the `date-time` string the window
/// members are modelled in (`@timestampFormat date-time`, so RFC 3339 read in UTC)
/// — the form the request wrote it in, rather than a second spelling of the same
/// moment.
fn window_bound(at: &::aws_smithy_types::DateTime) -> String {
    at.fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|_| at.secs().to_string())
}

/// The refusal a time-ranged listing answers a window that runs BACKWARDS with —
/// one whose latest instant precedes its earliest — or `None` for a window an
/// instant can sit in, including a request that names only one bound or neither.
///
/// Both bounds are inclusive ("the earliest time of events to return from this
/// call" and "the latest"), so a request naming one instant for both describes the
/// single moment it names and is a window: only an END BEFORE the start describes
/// no window at all, and that is invalid input rather than the empty page the
/// comparison would otherwise produce. Stated once here, so every listing of this
/// service that takes a window refuses the same class with the same sentence.
///
/// It carries the message alone: the refusal is about the RELATION between two
/// filter values rather than about either one on its own, so no `reason` and no
/// `fieldList` travel with it.
pub fn window_runs_backwards(
    start_time: Option<&::aws_smithy_types::DateTime>,
    end_time: Option<&::aws_smithy_types::DateTime>,
) -> Option<ValidationException> {
    let (start, end) = (start_time?, end_time?);
    if super::instant_key(end) >= super::instant_key(start) {
        return None;
    }
    Some(ValidationException {
        message: format!(
            "{REVERSED_WINDOW_OPENING}{}{REVERSED_WINDOW_REQUIREMENT}{}",
            window_bound(start),
            window_bound(end)
        ),
        reason: None,
        field_list: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::DateTime;

    /// RULE: a `regions` list naming something that is not a Region is refused, naming the
    /// offending codes as the request listed them, the member they arrived at, and the
    /// partition they are not of; a list of Regions the catalog holds is not refused at all.
    #[test]
    fn a_regions_list_is_refused_over_the_codes_that_are_not_regions() {
        let asked_for = [
            "us-east-1".to_string(),
            "us-east-9".to_string(),
            "eu-west-1".to_string(),
            "zz-nowhere-1".to_string(),
        ];
        let refusal = regions_outside_the_partition(&asked_for)
            .expect("a list naming codes that are no Regions is refused");
        assert_eq!(
            refusal.message,
            format!(
                "Regions '[us-east-9, zz-nowhere-1]' are not supported in the {} partition",
                endpoint_partition()
            ),
            "the sentence names the offending codes and the partition, got {:?}",
            refusal.message
        );
        assert_eq!(
            refusal.reason.as_deref(),
            Some(VALIDATION_REASON_FIELD_VALIDATION_FAILED),
            "the refusal states the reason, got {:?}",
            refusal.reason
        );
        assert!(
            regions_outside_the_partition(&["us-east-1".to_string(), "ca-central-1".to_string()])
                .is_none(),
            "a list of Regions the catalog holds is not refused"
        );
    }

    /// RULE: a window whose latest instant precedes its earliest describes no window at
    /// all and is refused, naming both instants as the request wrote them; a window an
    /// instant can sit in — including one whose bounds are the same moment, and one
    /// naming a single bound or none — is not refused.
    #[test]
    fn a_window_is_refused_exactly_when_its_end_precedes_its_start() {
        // (case, startTime, endTime, whether the window is refused). The rows differ in
        // how far apart the bounds are, on which side, and in how many bounds the
        // request names at all — including each side of the boundary the rule turns on.
        let rows: &[(&str, Option<DateTime>, Option<DateTime>, bool)] = &[
            (
                "the end precedes the start by an hour",
                Some(DateTime::from_secs(1_760_003_600)),
                Some(DateTime::from_secs(1_760_000_000)),
                true,
            ),
            (
                "the end precedes the start by one second",
                Some(DateTime::from_secs(1_760_000_001)),
                Some(DateTime::from_secs(1_760_000_000)),
                true,
            ),
            (
                "the end precedes the start by a fraction of a second",
                Some(DateTime::from_secs_and_nanos(1_760_000_000, 500_000_000)),
                Some(DateTime::from_secs(1_760_000_000)),
                true,
            ),
            (
                "the bounds name the same moment",
                Some(DateTime::from_secs(1_760_000_000)),
                Some(DateTime::from_secs(1_760_000_000)),
                false,
            ),
            (
                "the end follows the start by one second",
                Some(DateTime::from_secs(1_760_000_000)),
                Some(DateTime::from_secs(1_760_000_001)),
                false,
            ),
            (
                "the end follows the start by a year",
                Some(DateTime::from_secs(1_760_000_000)),
                Some(DateTime::from_secs(1_791_536_000)),
                false,
            ),
            (
                "only the earliest bound is named",
                Some(DateTime::from_secs(1_760_000_000)),
                None,
                false,
            ),
            (
                "only the latest bound is named",
                None,
                Some(DateTime::from_secs(1_760_000_000)),
                false,
            ),
            ("neither bound is named", None, None, false),
        ];

        for (case, start, end, refused) in rows {
            let answer = window_runs_backwards(start.as_ref(), end.as_ref());
            assert_eq!(
                answer.is_some(),
                *refused,
                "case {case:?}: expected refused = {refused}, got {:?}",
                answer.as_ref().map(|refusal| refusal.message.clone())
            );
            if let (Some(refusal), Some(start), Some(end)) = (&answer, start, end) {
                assert_eq!(
                    refusal.message,
                    format!(
                        "Invalid filter values. Start time {} must be before end time {}",
                        window_bound(start),
                        window_bound(end)
                    ),
                    "case {case:?}: the sentence states both instants, got {:?}",
                    refusal.message
                );
            }
        }
    }
}
