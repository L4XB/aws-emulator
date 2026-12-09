// SPDX-License-Identifier: CC0-1.0

//! ONE reading of the `userId` member per request, driven through every inference
//! operation.
//!
//! A `UserID` is read through this crate's single presence rule
//! (`crate::state::present`, which reads the empty string as the member not being
//! supplied), and the value that reading produces is what every consumer of the member
//! inside a handler is handed: the gate that asks whether the personalization input the
//! operation needs was supplied, the interaction rows a filter clause over an interaction
//! dataset reads, and the seed of the prediction score. A handler that read the raw
//! member a second time for one of those consumers would have two readings of one member,
//! which can drift apart.
//!
//! The rows span what the rule generalizes over: which operation serves the request
//! (`GetRecommendations`, `GetPersonalizedRanking` and `GetActionRecommendations` — the
//! three that take a `userId`), which interaction stream its filter clause reads, whether
//! the clause includes or excludes, and the form the member takes (a user with several
//! recorded rows, a user with one, a user with none, and a user differing from another
//! only in case). The other end of the same reading — the empty string refused naming the
//! member, before anything consumes it — is owned by `required_personalization_input.rs`
//! and `empty_string_member_constraints.rs`, so it is pinned in one place and not here.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::{json, Value};

use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;
use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType,
};

use crate::support::{
    actions, ids, items, scores_by_id, Emulator, ACTION_RECOMMENDATIONS, PERSONALIZE_RANKING,
    RECOMMENDATIONS,
};

/// The dataset group every campaign of this suite is fitted to, and whose ingested
/// interactions its filter clauses read.
const GROUP: &str = "arn:aws:personalize:us-east-1:000000000000:dataset-group/one-user-reading";
/// The tracking id the group's event tracker is addressed by.
const TRACKING_ID: &str = "tracker-one-user-reading";

/// `PutEvents`: `POST /events` on the Amazon Personalize Events data plane.
const EVENTS: &str = "/events";
/// `PutActionInteractions`: `POST /action-interactions` on the same data plane.
const ACTION_INTERACTIONS: &str = "/action-interactions";

/// `Event$sentAt` / `ActionInteraction$timestamp`: the client-side instant of a recorded
/// interaction, in the Unix time those members carry. Fixed, so nothing here reads the
/// wall clock.
const SENT_AT: i64 = 1_764_000_000;

/// The `USER_PERSONALIZATION` campaign `GetRecommendations` reads.
const CAMPAIGN_USER: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/one-user-reading";
/// The `PERSONALIZED_RANKING` campaign `GetPersonalizedRanking` re-ranks over.
const CAMPAIGN_RANKING: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/one-user-reading-ranking";
/// The `PERSONALIZED_ACTIONS` campaign `GetActionRecommendations` reads.
const CAMPAIGN_ACTIONS: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/one-user-reading-actions";

/// `EXCLUDE ItemID WHERE Interactions.EVENT_TYPE IN ("purchase")`.
const FILTER_ITEMS_EXCLUDE: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/one-user-reading-items-exclude";
/// Its `INCLUDE` counterpart, so the clause is read from both sides.
const FILTER_ITEMS_INCLUDE: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/one-user-reading-items-include";
/// The same pair over the Action interactions dataset.
const FILTER_ACTIONS_EXCLUDE: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/one-user-reading-actions-exclude";
const FILTER_ACTIONS_INCLUDE: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/one-user-reading-actions-include";

/// How many entries each seeded Items catalog holds. Small on purpose: the subject is
/// which user a handler reads, not catalog size.
const CATALOG_SIZE: usize = 8;
/// How many entries the seeded Actions catalog holds.
const ACTION_CATALOG_SIZE: usize = 6;

/// The event type the Items clauses select on.
const EVENT_TYPE_PURCHASE: &str = "purchase";
/// An event type of the same stream the clauses do NOT select on, so a user's rows are
/// not all selected rows.
const EVENT_TYPE_WATCH: &str = "watch";
/// The event type the Actions clauses select on.
const EVENT_TYPE_TAKEN: &str = "Taken";

/// The item interactions this suite records, as `(userId, itemId, eventType)`: a user with
/// two selected rows and one unselected row, and a second user with one.
const ITEM_ROWS: [(&str, &str, &str); 4] = [
    ("user-1", "item-1", EVENT_TYPE_PURCHASE),
    ("user-1", "item-3", EVENT_TYPE_PURCHASE),
    ("user-1", "item-6", EVENT_TYPE_WATCH),
    ("user-2", "item-2", EVENT_TYPE_PURCHASE),
];

/// The action interactions this suite records, as `(userId, actionId)`.
const ACTION_ROWS: [(&str, &str); 3] = [
    ("user-1", "action-1"),
    ("user-1", "action-4"),
    ("user-2", "action-2"),
];

/// The `userId`s every row below is driven for: a user with several recorded rows, a user
/// with one, a user differing from the first only in case (which identifies ANOTHER user,
/// so it recorded nothing), and a user that recorded nothing at all.
const USERS: [&str; 4] = ["user-1", "user-2", "USER-1", "user-one-user-reading-unknown"];

/// One inference operation under test: its route, the campaign it serves, the response
/// members carrying its recommendations, and the two filters whose clauses read its
/// interaction stream.
struct Operation {
    case: &'static str,
    route: &'static str,
    campaign: &'static str,
    list_member: &'static str,
    id_member: &'static str,
    exclude_filter: &'static str,
    include_filter: &'static str,
}

/// Every operation that takes a `userId`.
fn operations() -> [Operation; 3] {
    [
        Operation {
            case: "GetRecommendations",
            route: RECOMMENDATIONS,
            campaign: CAMPAIGN_USER,
            list_member: "itemList",
            id_member: "itemId",
            exclude_filter: FILTER_ITEMS_EXCLUDE,
            include_filter: FILTER_ITEMS_INCLUDE,
        },
        Operation {
            case: "GetPersonalizedRanking",
            route: PERSONALIZE_RANKING,
            campaign: CAMPAIGN_RANKING,
            list_member: "personalizedRanking",
            id_member: "itemId",
            exclude_filter: FILTER_ITEMS_EXCLUDE,
            include_filter: FILTER_ITEMS_INCLUDE,
        },
        Operation {
            case: "GetActionRecommendations",
            route: ACTION_RECOMMENDATIONS,
            campaign: CAMPAIGN_ACTIONS,
            list_member: "actionList",
            id_member: "actionId",
            exclude_filter: FILTER_ACTIONS_EXCLUDE,
            include_filter: FILTER_ACTIONS_INCLUDE,
        },
    ]
}

/// A request body for `operation`: the campaign, the `userId` the row carries, every
/// candidate of the catalog it ranks or recommends from, and the row's filter.
fn request(operation: &Operation, user_id: &str, filter_arn: Option<&str>) -> Value {
    let mut body = json!({ "campaignArn": operation.campaign, "userId": user_id });
    if operation.route == PERSONALIZE_RANKING {
        // This operation answers with the request's OWN list re-ordered, so the candidate
        // set is named here: the whole stored catalog. It models no `numResults`.
        body["inputList"] = json!(catalog_ids());
    } else {
        // Every candidate the catalog holds, so the response reports the whole scored
        // catalog and nothing is left out by a result count.
        body["numResults"] = json!(CATALOG_SIZE);
    }
    if let Some(filter_arn) = filter_arn {
        body["filterArn"] = json!(filter_arn);
    }
    body
}

/// The ids of the seeded Items catalog, sorted.
fn catalog_ids() -> Vec<String> {
    sorted(items(CATALOG_SIZE).into_iter().map(|item| item.item_id).collect())
}

/// The ids of the seeded Actions catalog, sorted.
fn action_catalog_ids() -> Vec<String> {
    sorted(
        actions(ACTION_CATALOG_SIZE)
            .into_iter()
            .map(|action| action.action_id)
            .collect(),
    )
}

/// `ids` sorted, for a comparison against a SET of entries whose order the score decides.
fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids
}

/// The candidates `operation` scores at all, sorted.
fn candidates(operation: &Operation) -> Vec<String> {
    if operation.route == ACTION_RECOMMENDATIONS {
        action_catalog_ids()
    } else {
        catalog_ids()
    }
}

/// The entries `user` recorded a clause-selected interaction with, for `operation`'s
/// stream — the expectation side of the clause, read off the same tables the interactions
/// are recorded from.
fn selected_for(operation: &Operation, user: &str) -> Vec<String> {
    if operation.route == ACTION_RECOMMENDATIONS {
        sorted(
            ACTION_ROWS
                .iter()
                .filter(|(row_user, _)| *row_user == user)
                .map(|(_, action)| (*action).to_string())
                .collect(),
        )
    } else {
        sorted(
            ITEM_ROWS
                .iter()
                .filter(|(row_user, _, event_type)| {
                    *row_user == user && *event_type == EVENT_TYPE_PURCHASE
                })
                .map(|(_, item, _)| (*item).to_string())
                .collect(),
        )
    }
}

/// An emulator with the ingestion data plane mounted beside this service, the group's
/// event tracker registered, one campaign per operation FITTED to the group, and the four
/// interaction filters.
///
/// The tracker is minted by the Amazon Personalize control plane and the campaigns and
/// filters by its `CreateCampaign` / `CreateFilter`, so the fixture seeds them through the
/// seams those operations use.
fn seeded() -> Emulator {
    let emulator = Emulator::with_ingestion();
    let engine = &*emulator.engine;

    {
        let store = engine
            .state::<ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>();
        let mut store = store.lock();
        store
            .register_event_tracker(TRACKING_ID, Some(GROUP.to_string()))
            .expect("the ingestion store accepts the event tracker");
    }

    // Fitted BEFORE anything is recorded, so every interaction below is live data the
    // fitted catalogs do not already count.
    let fitted_at = SystemTime::now();
    for (arn, recipe_type) in [
        (CAMPAIGN_USER, RecipeType::UserPersonalization),
        (CAMPAIGN_RANKING, RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                engine,
                Campaign::new(arn, "one-user-reading", recipe_type, items(CATALOG_SIZE))
                    .fitted_to(GROUP, fitted_at),
            ),
            "case {arn}: the campaign seam must register the campaign"
        );
    }
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new_actions(
                CAMPAIGN_ACTIONS,
                "one-user-reading-actions",
                actions(ACTION_CATALOG_SIZE)
            )
            .fitted_to(GROUP, fitted_at),
        ),
        "the campaign seam must register the Actions campaign"
    );

    for (arn, expression) in [
        (
            FILTER_ITEMS_EXCLUDE,
            format!("EXCLUDE ItemID WHERE Interactions.EVENT_TYPE IN (\"{EVENT_TYPE_PURCHASE}\")"),
        ),
        (
            FILTER_ITEMS_INCLUDE,
            format!("INCLUDE ItemID WHERE Interactions.EVENT_TYPE IN (\"{EVENT_TYPE_PURCHASE}\")"),
        ),
        (
            FILTER_ACTIONS_EXCLUDE,
            format!(
                "EXCLUDE ActionID WHERE Action_Interactions.EVENT_TYPE IN (\"{EVENT_TYPE_TAKEN}\")"
            ),
        ),
        (
            FILTER_ACTIONS_INCLUDE,
            format!(
                "INCLUDE ActionID WHERE Action_Interactions.EVENT_TYPE IN (\"{EVENT_TYPE_TAKEN}\")"
            ),
        ),
    ] {
        assert_eq!(
            registry::register_filter(engine, arn, expression.clone()),
            Ok(true),
            "case {arn}: the filter seam must accept {expression:?}"
        );
    }

    emulator
}

/// Record [`ITEM_ROWS`] and [`ACTION_ROWS`] through the ingestion data plane: the user is
/// a member of the call, so a row of another user is another call.
async fn record_interactions(emulator: &Emulator) {
    for (index, (user, item, event_type)) in ITEM_ROWS.iter().enumerate() {
        emulator
            .ingest(
                EVENTS,
                json!({
                    "trackingId": TRACKING_ID,
                    "sessionId": format!("session-{user}"),
                    "userId": user,
                    "eventList": [{
                        "eventId": format!("one-user-reading-event-{index}"),
                        "eventType": event_type,
                        "sentAt": SENT_AT,
                        "itemId": item,
                    }],
                }),
            )
            .await;
    }
    for (index, (user, action)) in ACTION_ROWS.iter().enumerate() {
        emulator
            .ingest(
                ACTION_INTERACTIONS,
                json!({
                    "trackingId": TRACKING_ID,
                    "actionInteractions": [{
                        "eventId": format!("one-user-reading-action-{index}"),
                        "actionId": action,
                        "sessionId": format!("session-{user}"),
                        "userId": user,
                        "eventType": EVENT_TYPE_TAKEN,
                        "timestamp": SENT_AT,
                    }],
                }),
            )
            .await;
    }
}

#[tokio::test]
async fn an_interaction_clause_reads_the_rows_of_the_user_the_request_names() {
    let emulator = seeded();
    record_interactions(&emulator).await;

    for operation in operations() {
        for user in USERS {
            let selected = selected_for(&operation, user);
            let kept: Vec<String> = candidates(&operation)
                .into_iter()
                .filter(|id| !selected.contains(id))
                .collect();
            let rows: [(&str, &str, Vec<String>); 2] = [
                ("an EXCLUDE clause", operation.exclude_filter, kept),
                (
                    "an INCLUDE clause",
                    operation.include_filter,
                    selected.clone(),
                ),
            ];
            for (clause, filter_arn, expected) in rows {
                let case = format!("{} for {user:?} with {clause}", operation.case);
                let response = emulator
                    .ok(operation.route, request(&operation, user, Some(filter_arn)))
                    .await;
                let reported = sorted(ids(&response, operation.list_member, operation.id_member));
                assert_eq!(
                    reported, expected,
                    "case {case}: the clause reads the rows the request's own userId \
                     recorded, so expected {expected:?}, got {reported:?} in {response}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_prediction_score_reads_the_user_the_request_names() {
    let emulator = seeded();
    record_interactions(&emulator).await;

    for operation in operations() {
        // The same user, asked twice: one reading of the member yields one score per
        // entry, so a repeated request reports exactly the same shares.
        let mut by_user: BTreeMap<&str, BTreeMap<String, f64>> = BTreeMap::new();
        for user in USERS {
            let case = format!("{} for {user:?}", operation.case);
            let first = emulator
                .ok(operation.route, request(&operation, user, None))
                .await;
            let again = emulator
                .ok(operation.route, request(&operation, user, None))
                .await;
            let scores = scores_by_id(&first, operation.list_member, operation.id_member);
            let repeated = scores_by_id(&again, operation.list_member, operation.id_member);
            assert_eq!(
                scores, repeated,
                "case {case}: the same userId must score the catalog the same way, got \
                 {scores:?} then {repeated:?}"
            );
            assert_eq!(
                sorted(scores.keys().cloned().collect()),
                candidates(&operation),
                "case {case}: expected every candidate scored, got {scores:?}"
            );
            by_user.insert(user, scores);
        }

        // Different users are different personalization inputs, so the member really does
        // reach the seed: no two of them score the catalog identically. `USER-1` differs
        // from `user-1` only in case, which names another user and therefore another seed.
        for (left, left_scores) in &by_user {
            for (right, right_scores) in &by_user {
                if left >= right {
                    continue;
                }
                assert_ne!(
                    left_scores, right_scores,
                    "case {} for {left:?} against {right:?}: the userId seeds the score, so \
                     two users may not score the catalog identically, got {left_scores:?}",
                    operation.case
                );
            }
        }
    }
}
