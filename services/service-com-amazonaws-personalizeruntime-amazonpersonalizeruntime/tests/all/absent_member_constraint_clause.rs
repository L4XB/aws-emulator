// SPDX-License-Identifier: CC0-1.0

//! How this service states a member a HANDLER requires the request to carry and the
//! request left out.
//!
//! Being present is one more requirement this service measures a request member against,
//! so it is stated the way every other handler-checked requirement of this crate is stated
//! (`constraint_clause_value_withholding.rs` owns that dialect): the one constraint clause
//! `Value at '<member path>' failed to satisfy constraint: <requirement>`, with the
//! requirement the framework words for an absent member — the very sentence the BOUNDARY
//! answers for a member the model marks `@required` — and no byte of the value the request
//! sent.
//!
//! And the MEMBER PATH is the one the framework's own walk spells, so a member inside a
//! list entry is named exactly as the boundary names it: `promotions.1.member.name`, the
//! 1-based position and the collection step. One member therefore comes back under ONE
//! path spelling and ONE dialect whichever of its requirements the request broke — the
//! absent-member requirement a handler checks, or the modelled constraint the boundary
//! checks.
//!
//! The members under test are the three a `Promotion` has to carry for a promoted subset to
//! be defined at all (`Promotion$name`, `Promotion$percentPromotedItems`,
//! `Promotion$filterArn`: `smithy_query(query="shape",shape="Promotion")` marks none of
//! them `@required`, so each arrives at the handler), over which of them the request leaves
//! out, the values the others carry, and whatever else the request sends — the
//! personalization input the RESOLVED resource requires (`userId` / `itemId`, which
//! `smithy_query(query="shape",shape="GetRecommendationsRequest,GetActionRecommendationsRequest")`
//! leaves optional and `GetPersonalizedRankingRequest` marks `@required` with a `@length`
//! from 0, so an empty one reaches the handler there too), over all three operations, both
//! resource kinds and both forms such a member is not supplied in.
//!
//! The INFERENCE TARGET `GetActionRecommendations$campaignArn` is NOT one of them, and the
//! last suite is what holds that line: a member naming the resource an operation acts on is
//! refused for the reference it makes rather than for the requirement it broke, so a request
//! that supplies none earns the operation's invalid-reference sentence with the value it did
//! not send reported as `null`.

use serde_json::{json, Map, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType, Recommender,
};

use crate::support::{
    actions, items, Emulator, ACTION_RECOMMENDATIONS, COLUMN_GENRE, PERSONALIZE_RANKING,
    RECOMMENDATIONS,
};

/// The registered `USER_PERSONALIZATION` campaign every request below names, with metadata
/// in recommendations enabled so a row may ask for a metadata column.
const CAMPAIGN: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/user-personalization";

/// How many entries the seeded catalog holds.
const CATALOG_SIZE: usize = 4;

/// A well-formed filter ARN, for the rows whose subject is some other promotion member.
const FILTER: &str = "arn:aws:personalize:us-east-1:000000000000:filter/promoted";

/// The promotion name those rows carry. Deliberately no substring of the member path a
/// clause names, so an assertion that it is not quoted back cannot pass or fail on the path.
const PROMOTION_NAME: &str = "seasonal-sale";

/// The share those rows promote, inside the modelled `range 1..100`.
const PERCENT: i64 = 50;

/// The code this service answers a requirement one of its HANDLERS checked with.
const HANDLER_CODE: &str = "InvalidInputException";

/// The code the BOUNDARY answers a constraint the model carries with.
const BOUNDARY_CODE: &str = "ValidationException";

/// The requirement half of a clause about a member the request left out — the framework's
/// own sentence for that class (`ViolationKind::MissingRequiredMember`).
const ABSENT_MEMBER: &str = "Member must not be null";

/// An emulator serving one campaign `GetRecommendations` recommends from.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    assert!(
        registry::register_campaign(
            &*emulator.engine,
            Campaign::new(
                CAMPAIGN,
                "demo",
                RecipeType::UserPersonalization,
                items(CATALOG_SIZE)
            )
            .with_metadata_enabled()
        ),
        "the campaign seam must register the campaign the rows name"
    );
    emulator
}

/// The clause a refusal of this service states about `member_path`.
fn clause(member_path: &str, requirement: &str) -> String {
    format!("Value at '{member_path}' failed to satisfy constraint: {requirement}")
}

/// The clause half with no requirement: what every clause about `member_path` starts with,
/// whichever requirement the value broke.
fn clause_prefix(member_path: &str) -> String {
    clause(member_path, "")
}

/// The path the framework spells for `member` of the one entry a `promotions` list can
/// carry: the list member, the entry's 1-BASED position with the collection step, then the
/// member inside it.
fn promotion_member_path(member: &str) -> String {
    format!("promotions.1.member.{member}")
}

/// A promotion carrying every member, with the values `values` gives it.
fn whole_promotion(values: &PromotionValues) -> Value {
    json!({
        "name": values.name,
        "percentPromotedItems": values.percent,
        "filterArn": FILTER,
    })
}

/// The values the members a row does NOT drop carry. They are all well formed: the subject
/// is the member that is missing, so nothing else about the promotion may decide the clause.
struct PromotionValues {
    /// `Promotion$name`, inside its modelled `length 1..63` and `@pattern`.
    name: String,
    /// `Promotion$percentPromotedItems`, inside its modelled `range 1..100`.
    percent: i64,
}

/// Promotions whose kept members differ in value, size and form — at both ends of
/// `percentPromotedItems`'s modelled range and of `name`'s modelled length.
fn promotion_values() -> Vec<(&'static str, PromotionValues)> {
    vec![
        (
            "typical values",
            PromotionValues {
                name: PROMOTION_NAME.to_string(),
                percent: PERCENT,
            },
        ),
        (
            "the smallest share and a one-character name",
            PromotionValues {
                name: "a".to_string(),
                percent: 1,
            },
        ),
        (
            "the whole list and a name at the modelled length ceiling",
            PromotionValues {
                name: "n".repeat(63),
                percent: 100,
            },
        ),
    ]
}

/// [`whole_promotion`] with every member of `dropped` left out entirely.
///
/// Omission is the only way a request leaves one of these members out: the modelled types
/// admit no `null` (the deserializer refuses one before any handler runs), and a value the
/// member's own constraint refuses is the BOUNDARY's clause, not this one — which is the
/// subject of the second suite below.
fn promotion_dropping(values: &PromotionValues, dropped: &[&str]) -> Value {
    let mut promotion = whole_promotion(values);
    let object = promotion
        .as_object_mut()
        .expect("a promotion is a JSON object");
    for member in dropped {
        object.remove(*member).unwrap_or_else(|| {
            panic!("case {member}: the promotion must carry the member to drop")
        });
    }
    promotion
}

/// The rest of the request, around the `promotions` list: the rule holds whatever else the
/// caller sent, so the rows below are crossed with every one of these.
fn other_members() -> Vec<(&'static str, Value)> {
    vec![
        (
            "nothing but the target and the user",
            json!({ "campaignArn": CAMPAIGN, "userId": "user-1" }),
        ),
        (
            "a numResults and a context as well",
            json!({
                "campaignArn": CAMPAIGN,
                "userId": "user-1",
                "numResults": 3,
                "context": { COLUMN_GENRE: "Comedy" },
            }),
        ),
        (
            "a metadata column, a filter and an unused itemId as well",
            json!({
                "campaignArn": CAMPAIGN,
                "userId": "user-1",
                "numResults": 2,
                "itemId": "item-1",
                "filterArn": FILTER,
                "metadataColumns": { "ITEMS": [COLUMN_GENRE] },
            }),
        ),
    ]
}

/// `members` with the request's `promotions` list set to the one `promotion`.
fn request(members: &Value, promotion: &Value) -> Value {
    let mut body = members.clone();
    body["promotions"] = json!([promotion]);
    body
}

/// How a clause that QUOTED the value would start, which no refusal of this service states.
const QUOTED_VALUE: &str = "Value '";

#[tokio::test]
async fn an_absent_promotion_member_is_the_one_constraint_clause_naming_that_member() {
    let emulator = seeded();

    // The rows span which of the three members a promoted subset needs the request leaves
    // out — one at a time, and several at once, where the clause names the first one the
    // documented order reaches — crossed with the values the kept members carry and with
    // what else the request sends.
    let dropped: [(&[&str], &str); 7] = [
        (&["name"], "name"),
        (&["percentPromotedItems"], "percentPromotedItems"),
        (&["filterArn"], "filterArn"),
        (&["name", "percentPromotedItems"], "name"),
        (&["name", "filterArn"], "name"),
        (
            &["percentPromotedItems", "filterArn"],
            "percentPromotedItems",
        ),
        (&["name", "percentPromotedItems", "filterArn"], "name"),
    ];

    for (left_out, reported) in dropped {
        for (valued, values) in promotion_values() {
            let promotion = promotion_dropping(&values, left_out);
            for (carrying, base) in other_members() {
                let case = format!("{left_out:?} left out, {valued}, {carrying}");
                let body = request(&base, &promotion);
                let refusal = emulator.refusal(RECOMMENDATIONS, body).await;
                assert_eq!(
                    (
                        refusal.status,
                        refusal.code.as_str(),
                        refusal.errortype.as_str()
                    ),
                    (400, HANDLER_CODE, HANDLER_CODE),
                    "case {case}: expected 400 {HANDLER_CODE}, got {refusal:?}"
                );
                // The whole message, so nothing of the promotion the request sent can be in
                // it: the member path the boundary spells for that member, the requirement an
                // absent member broke, and nothing else.
                let expected = clause(&promotion_member_path(reported), ABSENT_MEMBER);
                assert_eq!(
                    refusal.message, expected,
                    "case {case}: expected {expected:?}, got {:?}",
                    refusal.message
                );
                assert!(
                    !refusal.message.contains(QUOTED_VALUE),
                    "case {case}: no clause of this service quotes a value, got {:?}",
                    refusal.message
                );
            }
        }
    }
}

#[tokio::test]
async fn one_promotion_member_is_named_by_one_path_whichever_requirement_it_broke() {
    // Each row is one member under two requirements settled on two sides of the boundary:
    // the modelled constraint the member's own shape carries, which the request's validation
    // pass answers, and the absent-member requirement the handler answers. Both clauses name
    // that member by the same path and state no value, so a client that lifts the clause out
    // of the message reads one dialect and one path whichever side refused.
    let emulator = seeded();

    // The `value` of each row is one its member's own modelled constraint refuses:
    // `Promotion$name` targets `Name` (`pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$`, `length
    // 1..63`), `percentPromotedItems` targets `PercentPromotedItems` (`range 1..100`) and
    // `filterArn` targets `Arn` (`pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$`) —
    // `smithy_query(query="shape",shape="Promotion")`.
    let rows: [(&str, Value); 5] = [
        ("name", json!("-leading-hyphen")),
        ("name", json!("")),
        ("percentPromotedItems", json!(0)),
        ("percentPromotedItems", json!(101)),
        ("filterArn", json!("not-an-arn")),
    ];

    for (member, outside_the_constraint) in rows {
        let path = promotion_member_path(member);
        let prefix = clause_prefix(&path);
        let (_, values) = promotion_values()
            .into_iter()
            .next()
            .expect("the promotion values table is not empty");
        let base = other_members()
            .into_iter()
            .next()
            .expect("the request table is not empty")
            .1;

        let mut refused_value = whole_promotion(&values);
        refused_value[member] = outside_the_constraint.clone();
        let at_the_boundary = emulator
            .refusal(RECOMMENDATIONS, request(&base, &refused_value))
            .await;
        assert_eq!(
            (at_the_boundary.status, at_the_boundary.code.as_str()),
            (400, BOUNDARY_CODE),
            "case {member} outside its modelled constraint: expected 400 {BOUNDARY_CODE}, \
             got {at_the_boundary:?}"
        );
        assert!(
            at_the_boundary.message.contains(&prefix),
            "case {member} outside its modelled constraint: expected a clause naming \
             {path:?}, got {:?}",
            at_the_boundary.message
        );

        let in_the_handler = emulator
            .refusal(
                RECOMMENDATIONS,
                request(&base, &promotion_dropping(&values, &[member])),
            )
            .await;
        assert_eq!(
            (in_the_handler.status, in_the_handler.code.as_str()),
            (400, HANDLER_CODE),
            "case {member} absent: expected 400 {HANDLER_CODE}, got {in_the_handler:?}"
        );
        assert!(
            in_the_handler.message.contains(&prefix),
            "case {member} absent: expected a clause naming {path:?}, got {:?}",
            in_the_handler.message
        );

        // The one thing that may differ between the two is the requirement half.
        for (described, message) in [
            ("at the boundary", &at_the_boundary.message),
            ("in the handler", &in_the_handler.message),
        ] {
            assert!(
                !message.contains(QUOTED_VALUE),
                "case {member} {described}: no clause of this service quotes a value, got \
                 {message:?}"
            );
        }
    }
}

/// The member `GetActionRecommendations` takes its one inference target in.
/// `smithy_query(query="operation",operation="GetActionRecommendations")` marks no member of
/// that request `@required`, so a request leaving it out reaches the handler, and the
/// campaign is "the campaign to use for getting action recommendations" — the one resource
/// the operation can recommend from, so a request that supplies none references nothing it
/// could act on.
const INFERENCE_TARGET: &str = "campaignArn";

/// A value that satisfies the modelled `@pattern` on `Arn` — so the boundary admits it — and
/// references no campaign: its resource type is another Personalize resource's
/// (`arn_resource_type.rs` owns that rule), which is the same condition a request supplying
/// no value at all is in.
const NOT_A_CAMPAIGN: &str = "arn:aws:personalize:us-east-1:000000000000:schema/not-a-campaign";

/// How the operation words its refusal of a value that references no campaign: with the
/// member's own resource kind and the value it was given.
fn invalid_campaign_arn(given: &str) -> String {
    format!("The given campaign ARN is invalid: {given}")
}

/// What that sentence reports for a reference the request did not make at all.
const ABSENT_REFERENCE: &str = "null";

/// Everything else a request can carry around the inference target it leaves out. Each one
/// is well formed on its own terms — `numResults` inside the documented maximum ("The
/// default is 5. The maximum is 100." per `GetActionRecommendationsRequest$numResults`), the
/// filter members well formed — so nothing but the absent member can decide the refusal.
fn requests_without_an_inference_target() -> Vec<(&'static str, Value)> {
    vec![
        ("nothing at all", json!({})),
        ("the user this call personalizes for", json!({ "userId": "user-1" })),
        (
            "a user and a numResults",
            json!({ "userId": "user-1", "numResults": 3 }),
        ),
        (
            "a numResults at the documented maximum",
            json!({ "userId": "user-1", "numResults": registry::MAX_NUM_ACTION_RESULTS }),
        ),
        (
            "a filter and its values, and no user at all",
            json!({ "filterArn": FILTER, "filterValues": { "CHANNEL": "App" } }),
        ),
        (
            "the user sent empty as well, so neither member is supplied",
            json!({ "userId": "" }),
        ),
        (
            "every other member the operation models",
            json!({
                "userId": "user-1",
                "numResults": 2,
                "filterArn": FILTER,
                "filterValues": { "CHANNEL": "App" },
            }),
        ),
    ]
}

#[tokio::test]
async fn an_absent_inference_target_is_the_invalid_reference_sentence_reporting_no_value() {
    // `GetActionRecommendations$campaignArn` is the member naming the resource the operation
    // acts on, which the model leaves optional: a request that supplies none makes no
    // complete reference to a campaign, and that is the condition the operation words with
    // the member's resource kind — with the value it did not send reported as `null`, not
    // through the constraint clause the members above earn.
    let emulator = seeded_inference();
    let expected = invalid_campaign_arn(ABSENT_REFERENCE);

    for (case, body) in requests_without_an_inference_target() {
        let refusal = emulator.refusal(ACTION_RECOMMENDATIONS, body).await;
        assert_eq!(
            (
                refusal.status,
                refusal.code.as_str(),
                refusal.errortype.as_str()
            ),
            (400, HANDLER_CODE, HANDLER_CODE),
            "case {case}: expected 400 {HANDLER_CODE}, got {refusal:?}"
        );
        assert_eq!(
            refusal.message, expected,
            "case {case}: expected {expected:?}, got {:?}",
            refusal.message
        );
        assert!(
            !refusal.message.contains(&clause_prefix(INFERENCE_TARGET)),
            "case {case}: the refusal is no constraint clause about the member, got {:?}",
            refusal.message
        );
    }

    // The complement, which is what keeps the rule to the class it is about: a value the
    // request DID send that references no campaign earns the same sentence reporting that
    // value, so one sentence covers every incomplete reference this member can carry.
    for (case, sent) in [
        ("another resource type", NOT_A_CAMPAIGN.to_string()),
        (
            "no resource named after the campaign type",
            "arn:aws:personalize:us-east-1:000000000000:campaign/".to_string(),
        ),
    ] {
        let refusal = emulator
            .refusal(
                ACTION_RECOMMENDATIONS,
                json!({ "campaignArn": sent, "userId": "user-1" }),
            )
            .await;
        let reported = invalid_campaign_arn(&sent);
        assert_eq!(
            refusal.message, reported,
            "case {case}: expected {reported:?}, got {:?}",
            refusal.message
        );
    }

    // And the condition that must stay DISTINCT from both: a COMPLETE reference the registry
    // holds no campaign for is the resolution sentence, because that condition changes by
    // itself once the create behind it completes, which a reference the request never made
    // does not.
    let unknown = "arn:aws:personalize:us-east-1:000000000000:campaign/never-created";
    let refusal = emulator
        .refusal(
            ACTION_RECOMMENDATIONS,
            json!({ "campaignArn": unknown, "userId": "user-1" }),
        )
        .await;
    let reported = format!("{unknown} does not exist or is not active yet.");
    assert_eq!(
        refusal.message, reported,
        "case a complete reference the registry does not hold: expected {reported:?}, got {:?}",
        refusal.message
    );
    assert_ne!(
        refusal.message, expected,
        "case a complete reference the registry does not hold: it must not read as the \
         reference a request never made, got {:?}",
        refusal.message
    );
}

/// The `RELATED_ITEMS` campaign the rows that vary `itemId` name.
const CAMPAIGN_RELATED: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/related-items";

/// The `PERSONALIZED_RANKING` campaign `GetPersonalizedRanking` serves.
const CAMPAIGN_RANKING: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/ranking";

/// The `PERSONALIZED_ACTIONS` campaign `GetActionRecommendations` serves.
const CAMPAIGN_ACTIONS: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/actions";

/// A domain recommender whose use case requires `userId`, and one whose use case requires
/// `itemId` — so the rule is driven through the other resource kind as well, under both
/// answers. Source for which input each use case needs: the registry's
/// `RECOMMENDER_USE_CASES` catalog.
const RECOMMENDER_USER: &str =
    "arn:aws:personalize:us-east-1:000000000000:recommender/recommended-for-you";
const USE_CASE_USER: &str = "Recommended for you";
const RECOMMENDER_ITEM: &str =
    "arn:aws:personalize:us-east-1:000000000000:recommender/frequently-bought-together";
const USE_CASE_ITEM: &str = "Frequently bought together";

/// An emulator serving one resource per (operation, required personalization input) pair
/// the rows below drive: [`seeded`]'s `USER_PERSONALIZATION` campaign, a campaign of each
/// remaining recipe type and a recommender under each use-case answer.
fn seeded_inference() -> Emulator {
    let emulator = seeded();
    let engine = &*emulator.engine;
    for (arn, recipe_type) in [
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
            Campaign::new_actions(CAMPAIGN_ACTIONS, "demo", actions(CATALOG_SIZE))
        ),
        "the campaign seam must register the action campaign"
    );
    for (arn, use_case) in [
        (RECOMMENDER_USER, USE_CASE_USER),
        (RECOMMENDER_ITEM, USE_CASE_ITEM),
    ] {
        assert!(
            registry::register_recommender(
                engine,
                Recommender::new(arn, "demo", use_case, items(CATALOG_SIZE))
            ),
            "case {arn}: the recommender seam must register the recommender"
        );
    }
    emulator
}

/// One personalization-input row: the operation, the member the resource it resolves
/// requires, and the request WITHOUT that member.
struct InputRow {
    /// How the row reads in an assertion message.
    case: &'static str,
    /// The operation's modelled route.
    route: &'static str,
    /// The member the resolved resource requires.
    member: &'static str,
    /// The resource the request names, which the clause may not report.
    arn: &'static str,
    /// Every other member of the request.
    base: Value,
    /// Whether the model marks `member` `@required` on this operation, in which case
    /// leaving it out is the BOUNDARY's refusal — the subject of the suite's last test —
    /// so only the empty form reaches the handler here.
    required: bool,
}

/// Every personalization-input row: each operation, each `RequiredInput` answer a resource
/// can give, and both resource kinds.
fn input_rows() -> Vec<InputRow> {
    vec![
        InputRow {
            case: "GetRecommendations userId on a USER_PERSONALIZATION campaign",
            route: RECOMMENDATIONS,
            member: "userId",
            arn: CAMPAIGN,
            base: json!({ "campaignArn": CAMPAIGN }),
            required: false,
        },
        InputRow {
            case: "GetRecommendations itemId on a RELATED_ITEMS campaign",
            route: RECOMMENDATIONS,
            member: "itemId",
            arn: CAMPAIGN_RELATED,
            base: json!({ "campaignArn": CAMPAIGN_RELATED }),
            required: false,
        },
        InputRow {
            case: "GetRecommendations userId on a recommender whose use case needs one",
            route: RECOMMENDATIONS,
            member: "userId",
            arn: RECOMMENDER_USER,
            base: json!({ "recommenderArn": RECOMMENDER_USER }),
            required: false,
        },
        InputRow {
            case: "GetRecommendations itemId on a recommender whose use case needs one",
            route: RECOMMENDATIONS,
            member: "itemId",
            arn: RECOMMENDER_ITEM,
            base: json!({ "recommenderArn": RECOMMENDER_ITEM }),
            required: false,
        },
        InputRow {
            case: "GetActionRecommendations userId on a PERSONALIZED_ACTIONS campaign",
            route: ACTION_RECOMMENDATIONS,
            member: "userId",
            arn: CAMPAIGN_ACTIONS,
            base: json!({ "campaignArn": CAMPAIGN_ACTIONS, "numResults": 2 }),
            required: false,
        },
        InputRow {
            case: "GetPersonalizedRanking userId on a PERSONALIZED_RANKING campaign",
            route: PERSONALIZE_RANKING,
            member: "userId",
            arn: CAMPAIGN_RANKING,
            base: json!({ "campaignArn": CAMPAIGN_RANKING, "inputList": ["item-1", "item-2"] }),
            required: true,
        },
    ]
}

/// The forms a member this service reads as NOT SUPPLIED arrives in: left out of the body,
/// or sent as the empty string — `UserID` / `ItemID` carry a `@length` from 0 and no
/// pattern, so the boundary admits an empty one and the handler is what reads it as naming
/// no user and no item (`crate::state::present`).
const NOT_SUPPLIED: [(&str, Option<&str>); 2] = [("left out", None), ("sent empty", Some(""))];

/// `base` with `member` not supplied in the form `form`.
fn not_supplying(base: &Value, member: &str, form: Option<&str>) -> Value {
    let mut object: Map<String, Value> = base
        .as_object()
        .expect("a request body is a JSON object")
        .clone();
    match form {
        Some(value) => {
            object.insert(member.to_string(), Value::from(value));
        }
        None => {
            object.remove(member);
        }
    }
    Value::Object(object)
}

#[tokio::test]
async fn an_absent_personalization_input_is_the_one_constraint_clause_naming_that_member() {
    // The personalization input the RESOLVED resource requires is a member a HANDLER
    // requires the request to carry, so it is the same clause the promotion members earn
    // above: the member path the boundary names it by, the absent-member requirement, and
    // nothing of the request — not the resource it resolved, not the recipe or use case
    // behind it.
    let emulator = seeded_inference();

    for row in input_rows() {
        for (described, form) in NOT_SUPPLIED {
            if row.required && form.is_none() {
                continue;
            }
            let case = format!("{}: {described}", row.case);
            let body = not_supplying(&row.base, row.member, form);
            let refusal = emulator.refusal(row.route, body).await;
            assert_eq!(
                (
                    refusal.status,
                    refusal.code.as_str(),
                    refusal.errortype.as_str()
                ),
                (400, HANDLER_CODE, HANDLER_CODE),
                "case {case}: expected 400 {HANDLER_CODE}, got {refusal:?}"
            );
            let expected = clause(row.member, ABSENT_MEMBER);
            assert_eq!(
                refusal.message, expected,
                "case {case}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert!(
                !refusal.message.contains(row.arn) && !refusal.message.contains(QUOTED_VALUE),
                "case {case}: the clause states no value and no resource, got {:?}",
                refusal.message
            );
        }
    }
}

#[tokio::test]
async fn one_personalization_input_is_named_by_one_path_whichever_requirement_it_broke() {
    // The sharpest case of the same rule: `GetPersonalizedRanking$userId` is the one
    // personalization member the model marks `@required`, and its `@length` starts at 0 —
    // so leaving it out is the BOUNDARY's refusal and sending it empty is the HANDLER's.
    // Both state the clause about the same path with the same requirement, so one member
    // cannot come back in two dialects.
    let emulator = seeded_inference();
    let member = "userId";
    let expected = clause(member, ABSENT_MEMBER);

    let base = json!({ "campaignArn": CAMPAIGN_RANKING, "inputList": ["item-1"] });
    let at_the_boundary = emulator
        .refusal(PERSONALIZE_RANKING, not_supplying(&base, member, None))
        .await;
    assert_eq!(
        (at_the_boundary.status, at_the_boundary.code.as_str()),
        (400, BOUNDARY_CODE),
        "case {member} left out: expected 400 {BOUNDARY_CODE}, got {at_the_boundary:?}"
    );
    assert!(
        at_the_boundary.message.contains(&expected),
        "case {member} left out: expected a message carrying {expected:?}, got {:?}",
        at_the_boundary.message
    );

    let in_the_handler = emulator
        .refusal(PERSONALIZE_RANKING, not_supplying(&base, member, Some("")))
        .await;
    assert_eq!(
        (in_the_handler.status, in_the_handler.code.as_str()),
        (400, HANDLER_CODE),
        "case {member} sent empty: expected 400 {HANDLER_CODE}, got {in_the_handler:?}"
    );
    assert_eq!(
        in_the_handler.message, expected,
        "case {member} sent empty: expected {expected:?}, got {:?}",
        in_the_handler.message
    );

    for (described, message) in [
        ("left out", &at_the_boundary.message),
        ("sent empty", &in_the_handler.message),
    ] {
        assert!(
            !message.contains(QUOTED_VALUE),
            "case {member} {described}: no clause of this service quotes a value, got \
             {message:?}"
        );
    }
}
