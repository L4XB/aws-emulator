// SPDX-License-Identifier: CC0-1.0

//! What a trail has to LOG for Insights on data events, and the two refusals that
//! prerequisite carries.
//!
//! "For Data events Insights: To log CloudTrail Insights on the API call rate or API
//! error rate, the trail must log read or write data events" (model doc for
//! `PutInsightSelectors`). So Insights on the `Data` event category and the trail's data
//! event selectors hold together, and BOTH operations that can break the pair are held
//! to it:
//!
//! * `PutInsightSelectors` may not enable Insights on data events for a trail whose
//!   selectors log none ([`DATA_INSIGHTS_WITHOUT_DATA_EVENTS_MESSAGE`]);
//! * `PutEventSelectors` may not take the data event selectors away from a trail whose
//!   Insights are configured on data events
//!   ([`DATA_EVENT_SELECTORS_REMOVED_MESSAGE`]).
//!
//! It lives beside the registry both operations read, for the reason
//! [`super::channels`] does: one reading of "this trail logs data events", so the write
//! that enables Insights and the write that changes the selectors cannot answer
//! differently about the same trail.

use super::*;

/// How CloudTrail words the refusal of Insights on data events for a trail whose
/// selectors log no data event.
///
/// Entirely fixed text for this error class: it states the rule and interpolates no
/// value from the request or from state (no trail name, ARN, Insights type or category).
pub const DATA_INSIGHTS_WITHOUT_DATA_EVENTS_MESSAGE: &str =
    "Insights for data events can only be enabled for trails that log data events.";

/// How CloudTrail words the refusal of a selector set that would leave a trail running
/// Insights on data events with no data event selector left.
///
/// Fixed text for this error class in the same way
/// [`DATA_INSIGHTS_WITHOUT_DATA_EVENTS_MESSAGE`] is: the rule, with nothing taken from
/// the request or from state.
pub const DATA_EVENT_SELECTORS_REMOVED_MESSAGE: &str =
    "Data event selectors cannot be removed because Insights for data events is enabled \
     for this trail.";

/// Whether `selectors` log DATA events at all.
///
/// A trail logs data events only where a selector says so — "trails created without
/// specific event selectors will be configured to log all read and write management
/// events, and no data events" (model doc for `EventSelector`), which is why a trail
/// carrying NO configuration logs none. Both kinds of selector state it, each in its own
/// terms:
///
/// * a BASIC selector logs data events for the `DataResources` it names ("the resources
///   for which you want to log data events"), so one naming none logs no data event;
/// * an ADVANCED selector logs the event category its `eventCategory` field equals, so
///   it logs data events exactly when that category is [`DATA_INSIGHTS_EVENT_CATEGORY`].
pub fn logs_data_events(selectors: Option<&EventSelectorConfig>) -> bool {
    match selectors {
        None => false,
        Some(EventSelectorConfig::Basic(selectors)) => selectors
            .iter()
            .any(|selector| selector.data_resources.iter().flatten().next().is_some()),
        Some(EventSelectorConfig::Advanced(selectors)) => {
            selectors.iter().any(selects_data_category)
        }
    }
}

/// Whether an advanced selector selects the DATA event category — the field every
/// advanced selector pins, which says which category of events the selector is about.
fn selects_data_category(selector: &AdvancedEventSelector) -> bool {
    selector.field_selectors.iter().any(|field| {
        field.field == EVENT_CATEGORY_SELECTOR_FIELD
            && field.equals.iter().flatten().any(|value| {
                value == DATA_INSIGHTS_EVENT_CATEGORY
            })
    })
}

/// Whether `statement` enables Insights on the DATA event category.
///
/// An `InsightSelector` states the categories it applies to in `EventCategories`, and "if
/// EventCategories is not provided, the specified Insights types are enabled on
/// management API calls by default" ([`DEFAULT_INSIGHTS_EVENT_CATEGORY`]) — so a
/// statement is about data events exactly when one of its selectors names that category.
/// An EMPTY statement turns Insights off, and so is about no category at all.
pub fn covers_data_events(statement: &[InsightSelector]) -> bool {
    statement.iter().any(|selector| {
        selector
            .event_categories
            .iter()
            .flatten()
            .any(|category| category == DATA_INSIGHTS_EVENT_CATEGORY)
    })
}
