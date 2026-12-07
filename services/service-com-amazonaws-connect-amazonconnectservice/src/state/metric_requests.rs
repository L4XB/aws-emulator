// SPDX-License-Identifier: CC0-1.0

//! The rules a metric request's own members are held to, and the sentences Amazon Connect
//! states for them.
//!
//! One concern, so one file: the real-time and the historical metric endpoints share the
//! grouping rule, and a rule stated once cannot drift between them. The rules here are the ones
//! the service states in ITS OWN words, so they are applied by the handler rather than at the
//! request boundary (`skip_validation` in `crate::ops::types`), which can only report the member
//! path and the rule it broke:
//!
//! * the number of dimensions a metric request may aggregate by ([`groupings_refusal`],
//!   [`groupings_v2_refusal`]), which the service answers with the sentence it publishes for
//!   that endpoint's limit;
//! * the resources a v1 metric request's filter has to name ([`queue_filter_refusal`],
//!   [`current_queue_filter_refusal`]) — the queue the historical endpoint narrows by, or the
//!   queue OR routing profile the real-time endpoint does, each endpoint answering the
//!   whole-sentence wording it publishes for its own rule; and
//! * the filter list a metric request narrows by ([`filters_refusal`]) — a list that names the
//!   same key twice is refused by NAMING that key, a rule the model states only in prose and one
//!   the service checks ahead of the list's own modelled bound, so a caller repeating a key is
//!   told to de-duplicate rather than to shorten its list.
//!
//! A member value the model itself rules out — a grouping outside the set its enum declares — is
//! a body this service could not read, worded by [`super::invalid_request_body`] like every
//! other such refusal, because the handler is where that value now arrives.

use std::collections::BTreeSet;

use crate::ops::types::{
    FilterV2, Filters, InvalidParameterException, InvalidRequestException, GROUPING_VALUES,
};

use super::invalid_request_body;

/// The modelled `@length` maximum of `com.amazonaws.connect#Groupings`
/// (`smithy_query(query="shape",shape="Groupings")` -> length min 0 max 2): how many dimensions
/// one metric request may aggregate by. It is the LIMIT the sentence below publishes, not a
/// value read off any one request.
pub const GROUPINGS_MAXIMUM: usize = 2;

/// Which of a metric operation's two modelled 400s a refusal of its request members is, so the
/// rule and the order its halves are applied in live here and every endpoint that applies them
/// answers the same class for the same cause.
#[derive(Debug)]
pub enum MetricRequestRefusal {
    /// A value the model itself rules out: the body this service could not read.
    Request(InvalidRequestException),
    /// A limit this service publishes its own sentence for: the parameter that broke it.
    Parameter(InvalidParameterException),
}

/// Connect's refusal for a metric request that asks to aggregate by more dimensions than it
/// admits: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `You can specify a maximum of <n> groupings.`
///
/// Fixed text whose one variable part is [`GROUPINGS_MAXIMUM`], the member's own modelled bound
/// — nothing the request carried is quoted back, neither the grouping list's length nor any
/// value in it.
pub fn too_many_groupings() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!(
            "You can specify a maximum of {GROUPINGS_MAXIMUM} groupings."
        )),
    }
}

/// How a metric operation judges the grouping list a request carries, or `None` for a list it
/// can aggregate by.
///
/// A value outside the set the model declares for a grouping is not one this service can read at
/// all, so the whole body is reported as the thing it could not read; a readable list longer
/// than the bound is the limit's own sentence. In that order, because a value the service cannot
/// read is not a value it can count towards a limit.
pub fn groupings_refusal(groupings: Option<&[String]>) -> Option<MetricRequestRefusal> {
    let groupings = groupings?;
    if groupings
        .iter()
        .any(|grouping| !GROUPING_VALUES.contains(&grouping.as_str()))
    {
        return Some(MetricRequestRefusal::Request(invalid_request_body()));
    }
    (groupings.len() > GROUPINGS_MAXIMUM)
        .then(|| MetricRequestRefusal::Parameter(too_many_groupings()))
}

/// The modelled `@length` maximum of `com.amazonaws.connect#GroupingsV2`
/// (`smithy_query(query="shape",shape="GroupingsV2")` -> length min 0 max 4): how many
/// dimensions the v2 metric endpoint may aggregate by. Its member targets an unconstrained
/// string (`GroupingV2`), so the count is the whole rule for that list.
pub const GROUPINGS_V2_MAXIMUM: usize = 4;

/// Connect's refusal for a v2 metric request that asks to aggregate by more dimensions than that
/// endpoint admits: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `You exceeded the maximum of groupings allowed.`
///
/// Entirely fixed text, with no variable part at all — the limit is not spelled out and neither
/// the list's length nor any value in it is quoted back. It is a DIFFERENT sentence from
/// [`too_many_groupings`], which the v1 endpoints state for their own smaller limit; the two are
/// not interchangeable.
pub fn too_many_groupings_v2() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(TOO_MANY_GROUPINGS_V2_MESSAGE.to_string()),
    }
}

/// See [`too_many_groupings_v2`].
pub const TOO_MANY_GROUPINGS_V2_MESSAGE: &str = "You exceeded the maximum of groupings allowed.";

/// How the v2 metric endpoint judges the grouping list a request carries, or `None` for a list it
/// can aggregate by: the count alone, because that list's member admits any string.
pub fn groupings_v2_refusal(groupings: Option<&[String]>) -> Option<InvalidParameterException> {
    let groupings = groupings?;
    (groupings.len() > GROUPINGS_V2_MAXIMUM).then(too_many_groupings_v2)
}

/// Whether a filter list names anything at all: an absent list and an empty one narrow nothing,
/// so neither of them satisfies a rule that asks for a resource to be named.
///
/// Stated once here because both halves of the filter rule below, and the report each endpoint
/// narrows with it ([`super::historical_metrics`]), ask the same question of a list.
#[must_use]
pub(super) fn names_anything(values: Option<&Vec<String>>) -> bool {
    values.is_some_and(|values| !values.is_empty())
}

/// The `Message` Amazon Connect's HISTORICAL metric endpoint states for a `Filters` that names
/// no queue.
///
/// Entirely fixed text, with no variable part: it names the member the request has to add and
/// quotes nothing it carried. The rule is the one that endpoint's own `Filters` member publishes
/// — "The queues, up to 100, or channels, to use to filter the metrics returned. Metric data is
/// retrieved only for the resources associated with the queues or channels included in the
/// filter."
/// (`smithy_query(query="doc",shape="GetMetricDataRequest",member="Filters")`) — so the queue is
/// the one resource dimension it narrows by, and `Filters` is a member it requires, so a request
/// of its always includes a filter and always has to name a queue in it.
pub const QUEUE_REQUIRED_MESSAGE: &str =
    "You must include at least one QueueId when you include a Filter in your request.";

/// Connect's refusal for a historical metric request whose filter names no queue: the modelled
/// `InvalidParameterException` (HTTP 400) carrying [`QUEUE_REQUIRED_MESSAGE`].
///
/// The queue list is the parameter the caller has to correct, so the refusal is the parameter
/// class these endpoints answer for a member they cannot act on rather than the invalid
/// REQUEST one, which they reserve for a body they could not read at all.
#[must_use]
pub fn queue_required() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(QUEUE_REQUIRED_MESSAGE.to_string()),
    }
}

/// How the historical metric operation judges the queues its request's `Filters` names, or `None`
/// for a filter that names at least one.
///
/// A filter holding an empty queue list names no queue either — the list's own modelled
/// `@length` minimum refuses that at the request boundary, so this is the same rule stated
/// once for every way the filter can reach the handler without a queue.
#[must_use]
pub fn queue_filter_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    (!names_anything(filters.queues.as_ref())).then(queue_required)
}

/// The `Message` Amazon Connect's REAL-TIME metric endpoint states for a `Filters` that names
/// neither of the two resource dimensions that endpoint narrows metrics by.
///
/// Entirely fixed text, with no variable part: it names the two dimensions either of which
/// satisfies the rule and quotes nothing the request carried — no instance id, no queue, no
/// member path and no limit. It is a DIFFERENT sentence from [`QUEUE_REQUIRED_MESSAGE`], which
/// the historical endpoint beside it states for its own narrower rule, and the two are not
/// interchangeable.
pub const QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE: &str = "You must include at least one \
     Queue or Routing ProfileId when you include a Filter in your request.";

/// Connect's refusal for a real-time metric request whose filter names neither a queue nor a
/// routing profile: the modelled `InvalidParameterException` (HTTP 400) carrying
/// [`QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE`].
#[must_use]
pub fn queue_or_routing_profile_required() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE.to_string()),
    }
}

/// How the real-time metric operation judges the resources its request's `Filters` names, or
/// `None` for a filter that names at least one of them.
///
/// That endpoint narrows its metrics by EITHER of two resource dimensions — "Metric data is
/// retrieved only for the resources associated with the queues or routing profiles, and by any
/// channels included in the filter"
/// (`smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="Filters")`) — so a
/// filter naming a routing profile and no queue is one it can narrow by, and only a filter
/// naming neither is refused. Lists of other kinds (channels, subtypes, agent statuses) narrow a
/// scope rather than name one, so none of them satisfies the rule on its own.
#[must_use]
pub fn current_queue_filter_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    (!names_anything(filters.queues.as_ref())
        && !names_anything(filters.routing_profiles.as_ref()))
    .then(queue_or_routing_profile_required)
}

/// The modelled `@length` bounds of `com.amazonaws.connect#FiltersV2List`/// (`smithy_query(query="shape",shape="FiltersV2List")` -> length min 1 max 5), which the
/// `FilterKey` doc states in prose as well ("There must be at least 1 key and a maximum 5
/// keys").
pub const FILTERS_V2_MINIMUM: usize = 1;
/// See [`FILTERS_V2_MINIMUM`].
pub const FILTERS_V2_MAXIMUM: usize = 5;

/// Connect's refusal for a filter list that names one key twice: the modelled
/// `InvalidRequestException` (HTTP 400) carrying
/// `Invalid request with duplicate filter: <filterKey>`.
///
/// Fixed text plus one variable part — the repeated key, taken from the request, because WHICH
/// key was repeated is what the caller has to drop.
pub fn duplicate_filter(filter_key: &str) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(format!("Invalid request with duplicate filter: {filter_key}")),
        reason: None,
    }
}

/// Connect's refusal for a filter list outside the bound its member declares: the modelled
/// `InvalidRequestException` (HTTP 400) carrying
/// `Request does not contain a valid list of filters`.
///
/// Entirely fixed text — it reports neither how many filters the request carried nor which of
/// them it read — so the list is named as the one thing the request got wrong and nothing the
/// caller sent is quoted back.
pub fn invalid_filter_list() -> InvalidRequestException {
    InvalidRequestException {
        message: Some(INVALID_FILTER_LIST_MESSAGE.to_string()),
        reason: None,
    }
}

/// See [`invalid_filter_list`].
pub const INVALID_FILTER_LIST_MESSAGE: &str = "Request does not contain a valid list of filters";

/// The first `FilterKey` `filters` carries more than once, in the order the request listed them,
/// or `None` when every key is distinct. A filter that names no key at all is not a key, so it
/// neither repeats nor is repeated.
#[must_use]
pub fn duplicate_filter_key(filters: &[FilterV2]) -> Option<&str> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    filters.iter().find_map(|filter| {
        let key = filter.filter_key.as_deref()?;
        (!seen.insert(key)).then_some(key)
    })
}

/// How a metric operation judges the filter list a request carries, or `None` for a list it can
/// filter by: the repeated key first, then the list's own modelled bound, so a caller that
/// repeated a key is told to de-duplicate rather than to shorten.
pub fn filters_refusal(filters: &[FilterV2]) -> Option<InvalidRequestException> {
    if let Some(repeated) = duplicate_filter_key(filters) {
        return Some(duplicate_filter(repeated));
    }
    (!(FILTERS_V2_MINIMUM..=FILTERS_V2_MAXIMUM).contains(&filters.len()))
        .then(invalid_filter_list)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of a refusal, whichever of the two classes it is.
    fn sentence(refusal: Option<MetricRequestRefusal>) -> Option<String> {
        match refusal {
            Some(MetricRequestRefusal::Request(held)) => held.message,
            Some(MetricRequestRefusal::Parameter(held)) => held.message,
            None => None,
        }
    }

    /// A grouping list inside the bound is accepted, a longer one is the limit's own sentence,
    /// and a value the model's set does not carry is the body this service could not read.
    #[test]
    fn the_grouping_rule_spans_the_bound_and_the_value_set() {
        let valid: Vec<String> = GROUPING_VALUES
            .iter()
            .take(GROUPINGS_MAXIMUM)
            .map(|value| (*value).to_string())
            .collect();
        assert!(
            groupings_refusal(Some(&valid)).is_none(),
            "case a list at the bound: expected no refusal, got {:?}",
            groupings_refusal(Some(&valid))
        );
        assert!(
            groupings_refusal(None).is_none(),
            "case no grouping list: expected no refusal"
        );

        let mut over: Vec<String> = valid.clone();
        over.push(GROUPING_VALUES[GROUPINGS_MAXIMUM].to_string());
        let message = sentence(groupings_refusal(Some(&over)));
        assert_eq!(
            message.as_deref(),
            Some("You can specify a maximum of 2 groupings."),
            "case one past the bound: got {message:?}"
        );
        assert!(
            matches!(
                groupings_refusal(Some(&over)),
                Some(MetricRequestRefusal::Parameter(_))
            ),
            "case one past the bound: expected the parameter class"
        );

        let unknown = vec!["NOT_A_GROUPING".to_string()];
        let message = sentence(groupings_refusal(Some(&unknown)));
        assert_eq!(
            message.as_deref(),
            Some(super::super::INVALID_REQUEST_BODY_MESSAGE),
            "case a value the set does not carry: got {message:?}"
        );
        assert!(
            matches!(
                groupings_refusal(Some(&unknown)),
                Some(MetricRequestRefusal::Request(_))
            ),
            "case a value the set does not carry: expected the request class"
        );
    }

    /// The repeated key is the one the sentence names, and it is reported ahead of the list's
    /// own bound.
    #[test]
    fn the_filter_rule_names_the_repeated_key_before_the_bound() {
        let filter = |key: &str| FilterV2 {
            filter_key: Some(key.to_string()),
            ..FilterV2::default()
        };
        let distinct: Vec<FilterV2> = ["QUEUE", "CHANNEL"].iter().map(|key| filter(key)).collect();
        assert!(
            filters_refusal(&distinct).is_none(),
            "case distinct keys: expected no refusal"
        );

        // Past the bound AND repeating a key: the repetition is what is reported.
        let repeated: Vec<FilterV2> = [
            "QUEUE",
            "CHANNEL",
            "AGENT",
            "ROUTING_PROFILE",
            "QUEUE",
            "AGENT_HIERARCHY_LEVEL_ONE",
        ]
        .iter()
        .map(|key| filter(key))
        .collect();
        let message = filters_refusal(&repeated).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some("Invalid request with duplicate filter: QUEUE"),
            "case a repeated key past the bound: got {message:?}"
        );

        let too_many: Vec<FilterV2> = [
            "QUEUE",
            "CHANNEL",
            "AGENT",
            "ROUTING_PROFILE",
            "AGENT_HIERARCHY_LEVEL_ONE",
            "AGENT_HIERARCHY_LEVEL_TWO",
        ]
        .iter()
        .map(|key| filter(key))
        .collect();
        let message = filters_refusal(&too_many).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some(INVALID_FILTER_LIST_MESSAGE),
            "case distinct keys past the bound: got {message:?}"
        );

        let none: Vec<FilterV2> = Vec::new();
        let message = filters_refusal(&none).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some(INVALID_FILTER_LIST_MESSAGE),
            "case no filter at all: got {message:?}"
        );
    }

    /// The v2 endpoint's grouping limit is its own sentence, at its own larger bound.
    #[test]
    fn the_v2_grouping_limit_is_its_own_sentence() {
        let list = |count: usize| -> Vec<String> {
            (0..count).map(|slot| format!("GROUPING_{slot}")).collect()
        };
        for count in 0..=GROUPINGS_V2_MAXIMUM {
            let groupings = list(count);
            assert!(
                groupings_v2_refusal(Some(&groupings)).is_none(),
                "case {count} groupings: expected no refusal, got {:?}",
                groupings_v2_refusal(Some(&groupings))
            );
        }
        let over = list(GROUPINGS_V2_MAXIMUM + 1);
        let message = groupings_v2_refusal(Some(&over)).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some(TOO_MANY_GROUPINGS_V2_MESSAGE),
            "case one past the v2 bound: got {message:?}"
        );
        assert_ne!(
            TOO_MANY_GROUPINGS_V2_MESSAGE,
            too_many_groupings().message.unwrap_or_default(),
            "the two endpoints state different sentences for their own limits"
        );
    }

    /// Each v1 endpoint asks its filter for the resource dimensions IT narrows by, and refuses a
    /// filter naming none of them in its own sentence: the real-time endpoint takes either a
    /// queue or a routing profile, the historical one takes the queue.
    #[test]
    fn each_endpoint_asks_its_filter_for_the_resources_it_narrows_by() {
        let list = |values: &[&str]| Some(values.iter().map(|value| (*value).to_string()).collect());
        // (case, the filter, whether the real-time endpoint refuses it, whether the historical
        // one does). The rows span which resource list the filter names and what else it carries.
        let rows: [(&str, Filters, bool, bool); 6] = [
            ("a filter naming nothing at all", Filters::default(), true, true),
            (
                "a filter naming a queue",
                Filters {
                    queues: list(&["QUEUE-1"]),
                    ..Filters::default()
                },
                false,
                false,
            ),
            (
                "a filter naming a routing profile",
                Filters {
                    routing_profiles: list(&["PROFILE-1"]),
                    ..Filters::default()
                },
                false,
                true,
            ),
            (
                "a filter naming both",
                Filters {
                    queues: list(&["QUEUE-1"]),
                    routing_profiles: list(&["PROFILE-1"]),
                    ..Filters::default()
                },
                false,
                false,
            ),
            (
                "a filter naming only a channel",
                Filters {
                    channels: list(&["CHAT"]),
                    ..Filters::default()
                },
                true,
                true,
            ),
            (
                "a filter whose resource lists arrived empty",
                Filters {
                    queues: Some(Vec::new()),
                    routing_profiles: Some(Vec::new()),
                    ..Filters::default()
                },
                true,
                true,
            ),
        ];

        for (case, filters, real_time_refused, historical_refused) in rows {
            let real_time = current_queue_filter_refusal(&filters);
            assert_eq!(
                real_time.is_some(),
                real_time_refused,
                "case {case:?} on the real-time endpoint: expected refused={real_time_refused}, \
                 got {real_time:?}"
            );
            if real_time_refused {
                let message = real_time.and_then(|refusal| refusal.message);
                assert_eq!(
                    message.as_deref(),
                    Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
                    "case {case:?} on the real-time endpoint: got {message:?}"
                );
            }

            let historical = queue_filter_refusal(&filters);
            assert_eq!(
                historical.is_some(),
                historical_refused,
                "case {case:?} on the historical endpoint: expected \
                 refused={historical_refused}, got {historical:?}"
            );
            if historical_refused {
                let message = historical.and_then(|refusal| refusal.message);
                assert_eq!(
                    message.as_deref(),
                    Some(QUEUE_REQUIRED_MESSAGE),
                    "case {case:?} on the historical endpoint: got {message:?}"
                );
            }
        }

        assert_ne!(
            QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE, QUEUE_REQUIRED_MESSAGE,
            "the two endpoints state different sentences for their own filter rules"
        );
    }
}
