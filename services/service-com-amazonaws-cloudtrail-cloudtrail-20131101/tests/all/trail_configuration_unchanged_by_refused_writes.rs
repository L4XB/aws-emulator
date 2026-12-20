// SPDX-License-Identifier: CC0-1.0

//! What a trail READS BACK as after a write to it was refused, driven end to end over
//! the wire through the shared harness (`tests/all/emulator.rs`).
//!
//! THE RULE UNDER TEST: a refused write to a trail changes nothing a later read of that
//! trail reports — the read answers the configuration the trail already held, with the
//! modelled list member still reported (an EMPTY list for a trail configured with
//! nothing, never an absent member;
//! `smithy_query(query="operation",operation="GetEventConfiguration")` models
//! `AggregationConfigurations` on the answer). So the no-op guarantee of a refusal is
//! something a client can VERIFY: it reads a list it can iterate, whatever the refusal
//! was, and "configured with nothing" is told apart from "not reported".
//!
//! The rows span what the rule generalises over: the CLASS of refusal (a malformed
//! identifier, the home-Region rule, a parameter combination, a missing configuration
//! member), the FORM the identifier was written in (a bare name, the trail's home-Region
//! ARN), the Region the refused call was made from, the state the trail was in when the
//! refusal arrived (never configured, configured with one entry, configured back to an
//! empty list), and the form the read addresses the trail by.
//!
//! The second case is the same rule on the other configuration a trail carries — its
//! event selectors — where the refusal is the home-Region one, whose wording this crate
//! pins for every trail write in `tests/all/home_region_refusal_wording.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, READ_WRITE_TYPE_VALUES, TEMPLATE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::{Emulator, HOME_REGION};

/// A Region the trail under test is NOT homed in, for the home-Region rows.
const AWAY_REGION: &str = "us-west-2";

/// A second Region the trail is not homed in, so the home-Region rows span more than
/// one away Region.
const FAR_REGION: &str = "eu-west-1";

/// The trail every case addresses.
const TRAIL_NAME: &str = "refused-write-trail";

/// The bucket it delivers to; the harness records it before the create.
const BUCKET: &str = "refused-write-logs";

/// An event data store id, for the row that names a trail AND a store: that
/// combination is refused before either resource is resolved, so no store need exist.
const STORE_ID: &str = "77777777-7777-4777-8777-777777777777";

/// The sentence the service words for the home-Region error class, written out here so
/// this suite pins the TEMPLATE: fixed text plus the Region the request was made in and
/// the trail's home Region, in that order, and no trail name.
fn home_region_message(called_region: &str, home_region: &str) -> String {
    format!(
        "This operation is not supported in {called_region}. \
         Try the operation again in your home region, {home_region}."
    )
}

/// One aggregation configuration, as the wire carries it; both member value sets come
/// from the model's own enums.
fn aggregation() -> Value {
    json!({
        "Templates": [TEMPLATE_VALUES[0]],
        "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
    })
}

/// Create the trail the cases address, in [`HOME_REGION`].
///
/// A MULTI-Region trail, so a call made in another Region addresses it at all — through
/// the shadow copy such a trail has in every Region — and the home-Region rows below are
/// refused by the home-Region rule rather than as a trail that Region does not hold.
async fn create_trail(emulator: &Emulator) {
    emulator
        .call(
            "CreateTrail",
            &json!({ "Name": TRAIL_NAME, "S3BucketName": BUCKET, "IsMultiRegionTrail": true }),
        )
        .await
        .expect_ok("CreateTrail");
}

/// The list member `name` a reply reports, asserting it is PRESENT and a list.
fn reported_list<'a>(case: &str, body: &'a Value, name: &str) -> &'a Vec<Value> {
    let Some(reported) = body.get(name) else {
        panic!("case {case:?}: expected the member {name} to be reported, got {body:?}");
    };
    reported
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected {name} to be a list, got {reported:?}"))
}

/// Read the trail's aggregation configuration back, by each form an identifier is
/// written in, and assert the answer reports `expected`.
async fn assert_reads_back(emulator: &Emulator, case: &str, arn: &str, expected: &[Value]) {
    for (form, identifier) in [
        ("by name", TRAIL_NAME.to_string()),
        ("by ARN", arn.to_string()),
    ] {
        let case = format!("{case}, read {form}");
        let read = emulator
            .call("GetEventConfiguration", &json!({ "TrailName": identifier }))
            .await;
        let read = read.expect_ok(&case).clone();
        assert_eq!(
            reported_list(&case, &read, "AggregationConfigurations"),
            expected,
            "case {case:?}: the read must report the configuration the trail already \
             held, {expected:?}, got {read:?}"
        );
        assert_eq!(
            read.get("TrailARN"),
            Some(&json!(arn)),
            "case {case:?}: the answer must name the trail it reports on, got {read:?}"
        );
    }
}

/// RULE: a refused `PutEventConfiguration` leaves the trail's reported aggregation
/// configuration exactly as it was, still reported as a list.
#[tokio::test]
async fn a_refused_configuration_write_leaves_the_reported_set_unchanged() {
    let emulator = Emulator::new();
    create_trail(&emulator).await;
    let arn = trail_arn(HOME_REGION, TRAIL_NAME);
    // An ARN of this trail whose resource type is not `trail/`: a value shaped like a
    // CloudTrail ARN that names no trail at all.
    let malformed_arn = arn.replace(":trail/", ":trails/");

    // Each row: the case, the Region the refused call is made from, its body, and the
    // modelled error it is refused with. Every refusal this service words for a trail
    // write is HTTP 400.
    let refusals: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an ARN whose resource type is not trail/",
            HOME_REGION,
            json!({
                "TrailName": malformed_arn,
                "AggregationConfigurations": [aggregation()],
            }),
            "CloudTrailARNInvalidException",
        ),
        (
            "the trail's home ARN, from another Region",
            AWAY_REGION,
            json!({ "TrailName": arn, "AggregationConfigurations": [aggregation()] }),
            "InvalidHomeRegionException",
        ),
        (
            "the trail's bare name, from another Region",
            FAR_REGION,
            json!({ "TrailName": TRAIL_NAME, "AggregationConfigurations": [aggregation()] }),
            "InvalidHomeRegionException",
        ),
        (
            "a trail and an event data store at once",
            HOME_REGION,
            json!({
                "TrailName": TRAIL_NAME,
                "EventDataStore": STORE_ID,
                "AggregationConfigurations": [aggregation()],
            }),
            "InvalidParameterCombinationException",
        ),
        (
            "a trail carrying a store-level member",
            HOME_REGION,
            json!({
                "TrailName": TRAIL_NAME,
                "AggregationConfigurations": [aggregation()],
                "MaxEventSize": "Large",
            }),
            "InvalidParameterCombinationException",
        ),
        (
            "a trail with no configuration to apply",
            HOME_REGION,
            json!({ "TrailName": TRAIL_NAME }),
            "ValidationException",
        ),
    ];

    // The states the trail is in when a refusal arrives: nothing written at all, one
    // aggregation written, and the empty list written back over it.
    let states: Vec<(&str, Option<Vec<Value>>)> = vec![
        ("a trail nobody configured", None),
        (
            "a trail configured with one aggregation",
            Some(vec![aggregation()]),
        ),
        ("a trail configured with an empty list", Some(vec![])),
    ];

    for (state, written) in states {
        let expected = written.clone().unwrap_or_default();
        if let Some(configurations) = written {
            let echo = emulator
                .call(
                    "PutEventConfiguration",
                    &json!({
                        "TrailName": TRAIL_NAME,
                        "AggregationConfigurations": configurations,
                    }),
                )
                .await;
            echo.expect_ok(state);
        }
        // The state the refusals below must leave untouched is what the read reports
        // before any of them is made.
        assert_reads_back(&emulator, &format!("{state}, before any refusal"), &arn, &expected).await;

        for (refusal, region, body, code) in &refusals {
            let case = format!("{state}, refused by {refusal} from {region}");
            let reply = emulator.call_in("PutEventConfiguration", region, body).await;
            reply.expect_error(&case, 400, code);
            if *code == "InvalidHomeRegionException" {
                let want = home_region_message(region, HOME_REGION);
                assert_eq!(
                    reply.message(),
                    want,
                    "case {case:?}: expected {want:?}, got {:?}",
                    reply.message()
                );
            }
            assert_reads_back(&emulator, &case, &arn, &expected).await;
        }
    }
}

/// RULE: the same no-op guarantee on the OTHER configuration a trail carries — a
/// `PutEventSelectors` refused by the home-Region rule leaves the selectors a later
/// `GetEventSelectors` reports exactly as they were, and states the Region to call again
/// in rather than naming the trail.
#[tokio::test]
async fn a_refused_selector_write_leaves_the_reported_selectors_unchanged() {
    let emulator = Emulator::new();
    create_trail(&emulator).await;
    let arn = trail_arn(HOME_REGION, TRAIL_NAME);

    let read_selectors = |case: String| {
        let emulator = &emulator;
        async move {
            let read = emulator
                .call("GetEventSelectors", &json!({ "TrailName": TRAIL_NAME }))
                .await;
            read.expect_ok(&case)
                .get("EventSelectors")
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the reported event selectors, got {read:?}")
                })
        }
    };

    // The states the trail's selectors are in when a refusal arrives: the set it carries
    // before anything configured it, and a set written over it.
    let writes: Vec<(&str, Option<Value>)> = vec![
        ("the selectors a trail starts with", None),
        (
            "selectors configured in the home Region",
            Some(json!([{
                "ReadWriteType": READ_WRITE_TYPE_VALUES[0],
                "IncludeManagementEvents": true,
            }])),
        ),
    ];

    for (state, written) in writes {
        if let Some(selectors) = written {
            let echo = emulator
                .call(
                    "PutEventSelectors",
                    &json!({ "TrailName": TRAIL_NAME, "EventSelectors": selectors }),
                )
                .await;
            echo.expect_ok(state);
        }
        let before = read_selectors(format!("{state}, before any refusal")).await;

        for region in [AWAY_REGION, FAR_REGION] {
            for (form, identifier) in [
                ("a bare name", TRAIL_NAME.to_string()),
                ("the home ARN", arn.clone()),
            ] {
                let case = format!("{state}, refused by {form} from {region}");
                let reply = emulator
                    .call_in(
                        "PutEventSelectors",
                        region,
                        &json!({
                            "TrailName": identifier,
                            "EventSelectors": [{
                                "ReadWriteType": READ_WRITE_TYPE_VALUES[1],
                                "IncludeManagementEvents": true,
                            }],
                        }),
                    )
                    .await;
                reply.expect_error(&case, 400, "InvalidHomeRegionException");
                let want = home_region_message(region, HOME_REGION);
                assert_eq!(
                    reply.message(),
                    want,
                    "case {case:?}: expected {want:?}, got {:?}",
                    reply.message()
                );
                assert!(
                    !reply.message().contains(TRAIL_NAME),
                    "case {case:?}: this refusal names no trail, got {:?}",
                    reply.message()
                );
                assert_eq!(
                    read_selectors(case.clone()).await,
                    before,
                    "case {case:?}: a refused write must leave the reported selectors \
                     {before:?} alone"
                );
            }
        }
    }
}
