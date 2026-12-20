// SPDX-License-Identifier: CC0-1.0

//! A trail belongs to ONE Region's CloudTrail, and only a multi-Region trail reaches
//! beyond it.
//!
//! THE RULE UNDER TEST: a single-Region trail — one created without
//! `IsMultiRegionTrail`, "which creates a trail only in the Region where you are signed
//! in" — exists only in the Region it was created in. From any other Region an identifier
//! naming it names nothing, whether it is written as a bare name or as that trail's own
//! ARN, so every operation that addresses a trail answers `TrailNotFoundException` (which
//! `smithy_query` gives as a client error for each of them; CloudTrail answers HTTP 400
//! for it, `state::TRAIL_NOT_FOUND_STATUS`), with the subject that operation states for a
//! trail it cannot find.
//!
//! A MULTI-Region trail is the one a call made elsewhere can address: it has a shadow copy
//! in every other Region, so its ARN is READ there, while a write is still refused with
//! `InvalidHomeRegionException` — the Region the caller has to call again in
//! (`tests/all/home_region_refusal_wording.rs` pins that wording). The two refusals are
//! asserted side by side here so a client branching on `TrailNotFoundException` can rely
//! on the difference.
//!
//! The rows span what the rule generalises over: the OPERATION (every one that takes a
//! trail identifier, reads and writes alike), the FORM the identifier is written in (a
//! bare name, the trail's home-Region ARN), the Region the call is made from, and whether
//! the trail applies to one Region or to all of them.
//!
//! Every case goes over the wire through the shared harness (`tests/all/emulator.rs`).

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, INSIGHT_TYPE_VALUES, READ_WRITE_TYPE_VALUES, TEMPLATE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::{Emulator, HOME_REGION};

/// The status CloudTrail answers a not-found trail with on this awsJson1_1 API, where the
/// model annotates `@httpError(404)` (`state::TRAIL_NOT_FOUND_STATUS`).
const NOT_FOUND_STATUS: u16 = 400;

/// The bucket every trail in this suite delivers into.
const BUCKET: &str = "region-isolation-bucket";

/// WHICH trail a not-found refusal names: the operations that take the member as a trail
/// NAME to look up state the name, the ones that resolve it to one Region's trail in order
/// to drive it state that trail's fully-qualified ARN
/// (`tests/all/trail_not_found_identifier_echo.rs` holds that rule for both families).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Name,
    Arn,
}

/// One row of [`trail_operations`]: the operation, the subject its not-found refusal
/// states, and an otherwise well-formed body addressing the trail `identifier` names.
type TrailOperation = (&'static str, Subject, fn(&str) -> Value);

/// Every operation that addresses ONE trail by an identifier — the reads and the writes
/// alike — with a body that is otherwise well formed, so the Region rule is what decides
/// it. `DeleteTrail` is driven on its own below, since a served call removes the trail the
/// other rows address.
const TRAIL_OPERATIONS: &[TrailOperation] = &[
    ("GetTrail", Subject::Name, |identifier| {
        json!({ "Name": identifier })
    }),
    ("GetInsightSelectors", Subject::Name, |identifier| {
        json!({ "TrailName": identifier })
    }),
    ("GetEventConfiguration", Subject::Name, |identifier| {
        json!({ "TrailName": identifier })
    }),
    ("PutEventConfiguration", Subject::Name, |identifier| {
        json!({
            "TrailName": identifier,
            "AggregationConfigurations": [{
                "Templates": [TEMPLATE_VALUES[0]],
                "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
            }],
        })
    }),
    ("PutInsightSelectors", Subject::Name, |identifier| {
        json!({
            "TrailName": identifier,
            "InsightSelectors": [{ "InsightType": INSIGHT_TYPE_VALUES[0] }],
        })
    }),
    ("GetTrailStatus", Subject::Arn, |identifier| {
        json!({ "Name": identifier })
    }),
    ("GetEventSelectors", Subject::Arn, |identifier| {
        json!({ "TrailName": identifier })
    }),
    ("PutEventSelectors", Subject::Arn, |identifier| {
        json!({
            "TrailName": identifier,
            "EventSelectors": [{ "ReadWriteType": READ_WRITE_TYPE_VALUES[0] }],
        })
    }),
    ("UpdateTrail", Subject::Arn, |identifier| {
        json!({ "Name": identifier, "S3BucketName": BUCKET })
    }),
    ("StartLogging", Subject::Arn, |identifier| {
        json!({ "Name": identifier })
    }),
    ("StopLogging", Subject::Arn, |identifier| {
        json!({ "Name": identifier })
    }),
];

/// Create `name` in `region`, applying to all Regions when `multi_region` is set, and hand
/// back the ARN the service minted for it.
async fn create_trail(
    emulator: &Emulator,
    region: &str,
    name: &str,
    multi_region: bool,
) -> String {
    let created = emulator
        .call_in(
            "CreateTrail",
            region,
            &json!({
                "Name": name,
                "S3BucketName": BUCKET,
                "IsMultiRegionTrail": multi_region,
            }),
        )
        .await;
    created
        .expect_ok(&format!("CreateTrail {name} in {region}"))
        .get("TrailARN")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The refusal text a not-found names `subject` with.
fn unknown_trail(subject: &str) -> String {
    format!(
        "Unknown trail: {subject} for the user: {}",
        engine::emulator_account_id()
    )
}

/// The sentence the home-Region refusal carries: the Region the request was made in, then
/// the trail's home Region.
fn home_region_message(called_region: &str, home_region: &str) -> String {
    format!(
        "This operation is not supported in {called_region}. \
         Try the operation again in your home region, {home_region}."
    )
}

/// A single-Region trail answers every trail operation called from another Region as a
/// trail that does not exist — by bare name and by its own ARN — and still answers them in
/// its home Region.
#[tokio::test]
async fn a_single_region_trail_is_unknown_outside_its_home_region() {
    // (the Region the trail is homed in, the Region the calls are made from)
    let region_pairs = [
        ("us-west-2", HOME_REGION),
        (HOME_REGION, "eu-west-1"),
        ("ap-southeast-2", "eu-central-1"),
    ];

    for (pair, (home_region, away_region)) in region_pairs.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("region-bound-{pair}");
        let arn = create_trail(&emulator, home_region, &name, false).await;

        // (the form, the identifier as the request writes it, the ARN a refusal that
        // names one states — the ARN in the Region the identifier addressed)
        let forms: [(&str, String, String); 2] = [
            (
                "a bare name",
                name.clone(),
                trail_arn(away_region, &name),
            ),
            ("the home-Region ARN", arn.clone(), arn.clone()),
        ];

        for (form, identifier, addressed_arn) in forms {
            for (operation, subject, body) in TRAIL_OPERATIONS {
                let case =
                    format!("{operation} by {form} from {away_region}, trail homed in {home_region}");
                let reply = emulator
                    .call_in(operation, away_region, &body(&identifier))
                    .await;
                reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
                let expected = match subject {
                    Subject::Name => unknown_trail(&name),
                    Subject::Arn => unknown_trail(&addressed_arn),
                };
                assert_eq!(
                    reply.message(),
                    expected,
                    "case {case}: expected {expected:?}, got {:?}",
                    reply.body
                );
            }
        }

        // Nothing the refusals touched: the trail still answers in its home Region, by
        // both forms of its identifier, and the write refused from away is served here.
        for (form, identifier) in [("a bare name", name.clone()), ("its ARN", arn.clone())] {
            let fetched = emulator
                .call_in("GetTrail", home_region, &json!({ "Name": identifier }))
                .await;
            assert_eq!(
                fetched
                    .expect_ok(&format!("GetTrail by {form} in {home_region}"))
                    .pointer("/Trail/TrailARN"),
                Some(&json!(arn)),
                "case GetTrail by {form} in {home_region}: expected the stored trail, \
                 got {fetched:?}"
            );
            let status = emulator
                .call_in("GetTrailStatus", home_region, &json!({ "Name": identifier }))
                .await;
            assert_eq!(
                status
                    .expect_ok(&format!("GetTrailStatus by {form} in {home_region}"))
                    .get("IsLogging"),
                Some(&json!(false)),
                "case GetTrailStatus by {form} in {home_region}: a StartLogging refused \
                 from {away_region} must have moved nothing, got {status:?}"
            );
        }
        emulator
            .call_in("StartLogging", home_region, &json!({ "Name": name }))
            .await
            .expect_ok(&format!("StartLogging in {home_region}"));

        // `DeleteTrail` reads the same way: unknown from away, served at home — and the
        // trail is gone for the home Region too afterwards.
        for (form, identifier, addressed_arn) in [
            ("a bare name", name.clone(), trail_arn(away_region, &name)),
            ("the home-Region ARN", arn.clone(), arn.clone()),
        ] {
            let case = format!("DeleteTrail by {form} from {away_region}");
            let reply = emulator
                .call_in("DeleteTrail", away_region, &json!({ "Name": identifier }))
                .await;
            reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
            let expected = unknown_trail(&addressed_arn);
            assert_eq!(
                reply.message(),
                expected,
                "case {case}: expected {expected:?}, got {:?}",
                reply.body
            );
        }
        emulator
            .call_in("DeleteTrail", home_region, &json!({ "Name": name }))
            .await
            .expect_ok(&format!("DeleteTrail in {home_region}"));
        emulator
            .call_in("GetTrail", home_region, &json!({ "Name": name }))
            .await
            .expect_error(
                "GetTrail after the delete",
                NOT_FOUND_STATUS,
                "TrailNotFoundException",
            );
    }
}

/// A multi-Region trail's shadow copy IS addressable from another Region by its ARN: the
/// reads answer there, and the writes are refused with the home-Region rule rather than as
/// a trail that does not exist.
#[tokio::test]
async fn a_multi_region_trail_is_addressable_by_arn_from_every_region() {
    let emulator = Emulator::new();
    let away_region = "eu-west-1";
    let arn = create_trail(&emulator, HOME_REGION, "all-regions", true).await;
    // So the Insights read has a statement to report rather than the not-enabled refusal.
    emulator
        .call(
            "PutInsightSelectors",
            &json!({
                "TrailName": "all-regions",
                "InsightSelectors": [{ "InsightType": INSIGHT_TYPE_VALUES[0] }],
            }),
        )
        .await
        .expect_ok("the Insights statement the read reports");

    // The reads: answered from the shadow Region, about the trail the ARN names.
    for (operation, member) in [
        ("GetTrail", "Name"),
        ("GetTrailStatus", "Name"),
        ("GetEventSelectors", "TrailName"),
        ("GetInsightSelectors", "TrailName"),
        ("GetEventConfiguration", "TrailName"),
    ] {
        let case = format!("{operation} by ARN from {away_region}");
        let reply = emulator
            .call_in(operation, away_region, &json!({ member: arn }))
            .await;
        reply.expect_ok(&case);
    }

    // The writes: the trail is addressable here, and driven from its home Region only.
    for (operation, _subject, body) in TRAIL_OPERATIONS
        .iter()
        .filter(|(operation, ..)| operation.starts_with("Put") || *operation == "UpdateTrail")
    {
        let case = format!("{operation} by ARN from {away_region}");
        let reply = emulator.call_in(operation, away_region, &body(&arn)).await;
        reply.expect_error(&case, 400, "InvalidHomeRegionException");
        let expected = home_region_message(away_region, HOME_REGION);
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.body
        );
    }
}
