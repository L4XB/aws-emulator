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
//! out, the values the others carry, and whatever else the request sends.

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType,
};

use crate::support::{items, Emulator, COLUMN_GENRE, RECOMMENDATIONS};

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
