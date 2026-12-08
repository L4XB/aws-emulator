// SPDX-License-Identifier: CC0-1.0

//! The `metadataColumns` requirement that needs the RESOLVED resource — metadata in
//! recommendations has to have been enabled on it — stated in this service's one
//! constraint dialect.
//!
//! The rule: every requirement a handler of this service measures a request member
//! against is answered as that member's constraint-violation clause — `Value at
//! '<member path>' failed to satisfy constraint: <requirement>`, with no byte of the
//! value the request sent — whether the requirement is readable from the request alone
//! or only from the resource the request resolved to. So the ONE member
//! `metadataColumns` is answered in one dialect under every one of its requirements:
//! a client that lifts the clause out of the message reads the member path and the
//! requirement for each of them.
//!
//! The rows below span what the requirement generalises over — which operation was
//! called, whether the resolved resource is a campaign or a domain recommender, which
//! recipe type or use case it serves, how many columns the map named and whether those
//! columns are ones the Items dataset carries — because none of that changes the
//! statement: the resource the request resolved to does not have metadata in
//! recommendations enabled.

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType, Recommender, MAX_METADATA_COLUMNS,
    METADATA_DATASET_ITEMS,
};

use crate::support::{
    items, Emulator, COLUMN_GENRE, COLUMN_YEAR, PERSONALIZE_RANKING, RECOMMENDATIONS,
};

/// A `USER_PERSONALIZATION` campaign WITHOUT metadata in recommendations enabled.
const CAMPAIGN_USER: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/user-personalization";
/// A `RELATED_ITEMS` campaign without metadata enabled, which takes `itemId`.
const CAMPAIGN_RELATED: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/related-items";
/// A `PERSONALIZED_RANKING` campaign without metadata enabled, for
/// `GetPersonalizedRanking`.
const CAMPAIGN_RANKING: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/ranking";
/// A `USER_PERSONALIZATION` campaign WITH metadata enabled, which the one-dialect
/// comparison refuses for the OTHER resource-dependent requirement.
const CAMPAIGN_WITH_METADATA: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/metadata";
/// A domain recommender whose use case requires `userId`, without metadata enabled.
const RECOMMENDER_TOP_PICKS: &str =
    "arn:aws:personalize:us-east-1:000000000000:recommender/top-picks";
/// A domain recommender whose use case requires no personalization input at all,
/// without metadata enabled.
const RECOMMENDER_MOST_POPULAR: &str =
    "arn:aws:personalize:us-east-1:000000000000:recommender/most-popular";

/// How many entries every seeded catalog holds.
const CATALOG_SIZE: usize = 6;

/// A column name no seeded Items catalog carries (its columns are `GENRE` and `YEAR`).
const COLUMN_NOT_IN_CATALOG: &str = "DIRECTOR";

/// The requirement a `metadataColumns` map breaks when the resolved campaign or
/// recommender does not have metadata in recommendations enabled: the model states the
/// member as "If you enabled metadata in recommendations when you created or updated the
/// campaign or recommender, specify the metadata columns from your Items dataset"
/// (`GetRecommendationsRequest$metadataColumns`,
/// `smithy_query(query="doc", shape="GetRecommendationsRequest", member="metadataColumns")`).
const METADATA_REQUIREMENT: &str =
    "metadata in recommendations must be enabled on the campaign or recommender";

/// The requirement the SIBLING resource-dependent rule states, for the one-dialect
/// comparison.
const COLUMN_REQUIREMENT: &str = "the column is not in the Items dataset";

/// The member path every `metadataColumns` clause names.
const MEMBER: &str = "metadataColumns";

/// The code this service answers a requirement one of its handlers checked with.
const CODE: &str = "InvalidInputException";

/// How a clause that QUOTED the value would start, which no refusal of this service states.
const QUOTED_VALUE: &str = "Value '";

/// The clause half a refusal of this member must end with.
fn clause(requirement: &str) -> String {
    format!("Value at '{MEMBER}' failed to satisfy constraint: {requirement}")
}

/// An emulator whose registry holds the resources every row below resolves.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    let engine = &*emulator.engine;
    for (arn, recipe_type) in [
        (CAMPAIGN_USER, RecipeType::UserPersonalization),
        (CAMPAIGN_RELATED, RecipeType::RelatedItems),
        (CAMPAIGN_RANKING, RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                engine,
                Campaign::new(arn, "demo", recipe_type, items(CATALOG_SIZE))
            ),
            "case {arn}: the campaign seam must register the campaign"
        );
    }
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new(
                CAMPAIGN_WITH_METADATA,
                "demo",
                RecipeType::UserPersonalization,
                items(CATALOG_SIZE)
            )
            .with_metadata_enabled()
        ),
        "the campaign seam must register the metadata campaign"
    );
    // Both use cases come from the recommender catalog the crate carries
    // (`registry::RECOMMENDER_USE_CASES`): one requires `userId`, one requires nothing.
    for (arn, use_case) in [
        (RECOMMENDER_TOP_PICKS, "Top picks for you"),
        (RECOMMENDER_MOST_POPULAR, "Most popular"),
    ] {
        assert!(
            registry::register_recommender(
                engine,
                Recommender::new(arn, "domain", use_case, items(CATALOG_SIZE))
            ),
            "case {arn}: the recommender seam must register the recommender"
        );
    }
    emulator
}

/// `count` distinct Items-dataset column names, for a map that names several columns.
fn column_names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("COLUMN_{index}")).collect()
}

/// One request refused for this requirement: the route it was sent to, its body, and the
/// column names it carried — none of which the message may state.
struct Row {
    case: &'static str,
    route: &'static str,
    body: Value,
    submitted: Vec<String>,
}

/// A request asking for `columns` of the Items dataset on `route`, over `base`.
fn asking_for(case: &'static str, route: &'static str, base: Value, columns: Vec<String>) -> Row {
    let mut body = base;
    body[MEMBER] = json!({ METADATA_DATASET_ITEMS: columns.clone() });
    Row {
        case,
        route,
        body,
        submitted: columns,
    }
}

/// Every shape of request that reaches the requirement: both metadata-bounded
/// operations, a campaign of each recipe type the catalog serves and a recommender of
/// each input class, and column lists of one, two, several and the documented maximum
/// number of columns, naming columns the dataset carries and columns it does not.
fn rows() -> Vec<Row> {
    vec![
        asking_for(
            "a USER_PERSONALIZATION campaign, one column the dataset carries",
            RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_USER, "userId": "user-1", "numResults": 5 }),
            vec![COLUMN_GENRE.to_string()],
        ),
        asking_for(
            "a RELATED_ITEMS campaign, two columns the dataset carries",
            RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_RELATED, "itemId": "item-3" }),
            vec![COLUMN_GENRE.to_string(), COLUMN_YEAR.to_string()],
        ),
        asking_for(
            "a USER_PERSONALIZATION campaign, a column the dataset does not carry",
            RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_USER, "userId": "user-1" }),
            vec![COLUMN_NOT_IN_CATALOG.to_string()],
        ),
        asking_for(
            "a USER_PERSONALIZATION campaign, a column named in another spelling",
            RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_USER, "userId": "user-1" }),
            vec![COLUMN_GENRE.to_lowercase()],
        ),
        asking_for(
            "a USER_PERSONALIZATION campaign, as many columns as the cap admits",
            RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_USER, "userId": "user-1" }),
            column_names(MAX_METADATA_COLUMNS),
        ),
        asking_for(
            "a recommender whose use case requires a user",
            RECOMMENDATIONS,
            json!({ "recommenderArn": RECOMMENDER_TOP_PICKS, "userId": "user-7" }),
            vec![COLUMN_GENRE.to_string()],
        ),
        asking_for(
            "a recommender whose use case requires no personalization input",
            RECOMMENDATIONS,
            json!({ "recommenderArn": RECOMMENDER_MOST_POPULAR, "numResults": 3 }),
            column_names(3),
        ),
        asking_for(
            "GetPersonalizedRanking against a PERSONALIZED_RANKING campaign",
            PERSONALIZE_RANKING,
            json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": ["item-1", "item-2"],
            }),
            vec![COLUMN_GENRE.to_string()],
        ),
        asking_for(
            "GetPersonalizedRanking, columns the dataset does not carry",
            PERSONALIZE_RANKING,
            json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": ["item-4"],
            }),
            vec![COLUMN_NOT_IN_CATALOG.to_string(), COLUMN_YEAR.to_string()],
        ),
    ]
}

#[tokio::test]
async fn the_metadata_enabled_requirement_is_stated_as_this_members_constraint_clause() {
    let emulator = seeded();
    let expected = clause(METADATA_REQUIREMENT);

    for row in rows() {
        let refusal = emulator.refusal(row.route, row.body).await;
        assert_eq!(
            (refusal.status, refusal.code.as_str()),
            (400, CODE),
            "case {}: expected 400 {CODE}, got {refusal:?}",
            row.case
        );
        assert!(
            refusal.message.ends_with(&expected),
            "case {}: expected a clause {expected:?}, got {:?}",
            row.case,
            refusal.message
        );
        assert!(
            !refusal.message.contains(QUOTED_VALUE),
            "case {}: no clause of this service quotes a value, got {:?}",
            row.case,
            refusal.message
        );
        for submitted in &row.submitted {
            assert!(
                !refusal.message.contains(submitted.as_str()),
                "case {}: the submitted {submitted:?} must never be quoted back, got {:?}",
                row.case,
                refusal.message
            );
        }
    }
}

#[tokio::test]
async fn both_resource_dependent_requirements_of_this_member_read_in_one_dialect() {
    // The same member, under the two requirements that need the resolved resource:
    // metadata in recommendations enabled on it, and the column being one its Items
    // dataset carries. Both name this member path and state no value, so the only thing
    // that differs between the two messages is the requirement itself.
    let emulator = seeded();

    let key_requirement = format!("the map key must be {METADATA_DATASET_ITEMS}");
    let rows: [(&str, &str, Value, String); 4] = [
        (
            "GetRecommendations, metadata not enabled",
            RECOMMENDATIONS,
            json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                MEMBER: { METADATA_DATASET_ITEMS: [COLUMN_GENRE] },
            }),
            METADATA_REQUIREMENT.to_string(),
        ),
        (
            "GetRecommendations, a column the dataset does not carry",
            RECOMMENDATIONS,
            json!({
                "campaignArn": CAMPAIGN_WITH_METADATA,
                "userId": "user-1",
                MEMBER: { METADATA_DATASET_ITEMS: [COLUMN_NOT_IN_CATALOG] },
            }),
            COLUMN_REQUIREMENT.to_string(),
        ),
        (
            "GetPersonalizedRanking, metadata not enabled",
            PERSONALIZE_RANKING,
            json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": ["item-1"],
                MEMBER: { METADATA_DATASET_ITEMS: [COLUMN_YEAR] },
            }),
            METADATA_REQUIREMENT.to_string(),
        ),
        (
            "GetRecommendations, the documented map key",
            RECOMMENDATIONS,
            json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                MEMBER: { "INTERACTIONS": [COLUMN_GENRE] },
            }),
            key_requirement,
        ),
    ];

    let template = clause("");
    for (case, route, body, requirement) in rows {
        let refusal = emulator.refusal(route, body).await;
        assert_eq!(
            (refusal.status, refusal.code.as_str()),
            (400, CODE),
            "case {case}: expected 400 {CODE}, got {refusal:?}"
        );
        assert!(
            refusal.message.starts_with(&template),
            "case {case}: every clause about this member reads {template:?}, got {:?}",
            refusal.message
        );
        let expected = clause(&requirement);
        assert_eq!(
            refusal.message, expected,
            "case {case}: expected {expected:?}, got {:?}",
            refusal.message
        );
    }
}
