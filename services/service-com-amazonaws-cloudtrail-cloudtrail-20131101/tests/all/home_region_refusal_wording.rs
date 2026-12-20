// SPDX-License-Identifier: CC0-1.0

//! The wording of `InvalidHomeRegionException`: "This exception is thrown when an
//! operation is called on a trail from a Region other than the Region in which the trail
//! was created" (the model doc for the shape, `smithy_query` query="shape"
//! shape="InvalidHomeRegionException"; errorKind client, httpError 400).
//!
//! The service states that refusal as ONE sentence, whichever operation raised it and
//! whichever trail it was raised for: the Region the request was made in, then the Region
//! the trail was created in — the Region the caller has to call again in. It carries no
//! trail name and no per-operation explanation, so every operation that writes to a trail
//! answers the same text with its own two Region names interpolated.
//!
//! The table below spans that class along what the rule generalises over: the operation
//! raising it (every trail write the model gives this error), the FORM the identifier was
//! written in — a bare name, which addresses the Region the call was made in, and the
//! trail's home-Region ARN, which pins another Region — and the Region pair involved. The
//! recorded case (`PutEventConfiguration`, by home-Region ARN, from a second Region) is
//! one row of it.
//!
//! The rule holds for a MULTI-Region trail: that is the trail a call made elsewhere can
//! address at all, through the shadow copy it has in every Region. A single-Region trail
//! is no part of another Region's CloudTrail, so from there the identifier names no trail
//! and the refusal is `TrailNotFoundException` instead — which
//! `tests/all/trail_region_isolation.rs` holds the same operations to, so neither refusal
//! drifts into the other.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, INSIGHT_TYPE_VALUES, READ_WRITE_TYPE_VALUES, TEMPLATE_VALUES,
};

// The emulator-under-test harness is shared with this crate's other suites; see
// `tests/all/emulator.rs`.
use super::emulator::Emulator;

/// The sentence the service words for this error class, written out here so the suite
/// pins the TEMPLATE rather than whatever the handlers happen to build: fixed text plus
/// the Region the request was made in and the trail's home Region, in that order.
fn expected_message(called_region: &str, home_region: &str) -> String {
    format!(
        "This operation is not supported in {called_region}. \
         Try the operation again in your home region, {home_region}."
    )
}

/// One row of [`TRAIL_WRITES`]: the operation's name, and the otherwise well-formed
/// request body that addresses the trail `identifier` names.
type TrailWrite = (&'static str, fn(&str) -> Value);

/// Every operation that writes to a trail — each one models
/// `InvalidHomeRegionException` (see this crate's `OPERATIONS.md`) — with a request body
/// that is otherwise well formed, so the home-Region rule is what refuses it.
const TRAIL_WRITES: &[TrailWrite] = &[
    ("DeleteTrail", |identifier| json!({"Name": identifier})),
    ("StartLogging", |identifier| json!({"Name": identifier})),
    ("StopLogging", |identifier| json!({"Name": identifier})),
    ("UpdateTrail", |identifier| {
        json!({"Name": identifier, "S3KeyPrefix": "logs"})
    }),
    ("PutEventSelectors", |identifier| {
        json!({
            "TrailName": identifier,
            "EventSelectors": [{"ReadWriteType": READ_WRITE_TYPE_VALUES[0]}],
        })
    }),
    ("PutInsightSelectors", |identifier| {
        json!({
            "TrailName": identifier,
            "InsightSelectors": [{"InsightType": INSIGHT_TYPE_VALUES[0]}],
        })
    }),
    ("PutEventConfiguration", |identifier| {
        json!({
            "TrailName": identifier,
            "AggregationConfigurations": [{
                "Templates": [TEMPLATE_VALUES[0]],
                "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
            }],
        })
    }),
];

/// Create a trail in `home_region` and hand back the ARN the service minted for it.
async fn create_trail(
    emulator: &Emulator,
    home_region: &str,
    name: &str,
    multi_region: bool,
) -> String {
    let created = emulator
        .call_in(
            "CreateTrail",
            home_region,
            &json!({
                "Name": name,
                "S3BucketName": format!("bucket-for-{name}"),
                "IsMultiRegionTrail": multi_region,
            }),
        )
        .await;
    created
        .expect_ok(&format!("CreateTrail {name} in {home_region}"))
        .get("TrailARN")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn every_trail_write_refused_outside_the_home_region_states_the_home_region() {
    let emulator = Emulator::new();

    // (home Region, the Region the call is made from)
    let region_pairs = [
        ("us-west-2", "us-east-1"),
        ("us-east-1", "eu-west-1"),
        ("ap-southeast-2", "eu-central-1"),
    ];

    for (pair, (home_region, called_region)) in region_pairs.into_iter().enumerate() {
        // A MULTI-Region trail: the trail a call made elsewhere can address at all, so
        // it is the trail this error class is raised for. The single-Region trail, which
        // another Region's CloudTrail does not hold, is refused as a trail that does not
        // exist — asserted in `tests/all/trail_region_isolation.rs`.
        let name = format!("home-bound-{pair}");
        let arn = create_trail(&emulator, home_region, &name, true).await;
        // A bare name addresses the Region the call is made in, and the home-Region ARN
        // pins the Region the trail was created in; for a multi-Region trail both
        // address the shadow copy that lives here, which is driven from its home Region
        // only. Both are the one error class.
        let identifiers = [("a bare name", name.clone()), ("the home ARN", arn.clone())];

        for (form, identifier) in identifiers {
            for (operation, body) in TRAIL_WRITES {
                let case = format!(
                    "{operation} by {form} from {called_region} for a multi-Region trail \
                     homed in {home_region}"
                );
                let reply = emulator
                    .call_in(operation, called_region, &body(&identifier))
                    .await;
                reply.expect_error(&case, 400, "InvalidHomeRegionException");
                let want = expected_message(called_region, home_region);
                assert_eq!(
                    reply.message(),
                    want,
                    "case {case:?}: expected {want:?}, got {:?}",
                    reply.message()
                );
            }
        }

        // The refusals changed nothing: the trail is still there, in its home
        // Region, for the next row to be refused against.
        let fetched = emulator
            .call_in("GetTrail", home_region, &json!({"Name": name}))
            .await;
        assert_eq!(
            fetched.expect_ok(&name).pointer("/Trail/TrailARN"),
            Some(&json!(arn)),
            "case {name:?}: a refused write must leave the trail alone, got {fetched:?}"
        );
    }
}
