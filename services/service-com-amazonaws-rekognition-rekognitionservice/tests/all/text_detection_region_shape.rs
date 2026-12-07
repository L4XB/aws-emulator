// SPDX-License-Identifier: CC0-1.0

//! How a stored-video TEXT analysis may be narrowed to AREAS OF THE FRAME, end to end over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: RekognitionService.StartTextDetection`),
//! dispatched through the same [`MultiServiceRouter`] the production emulator mounts, with this
//! service and the emulator's own Amazon S3 on ONE engine — the video an analysis runs on is
//! always an object of the object store.
//!
//! THE RULE UNDER TEST: a text analysis is narrowed to RECTANGLES, one per region. Its
//! `Filters.RegionsOfInterest` "uses a `BoundingBox` object to set the region of the screen"
//! (`smithy_query(query="shape",shape="StartTextDetectionFilters")`), while the
//! `RegionOfInterest` shape the list is of models both a `BoundingBox` and a `Polygon` member,
//! because it is the one shape every region of this API is stated by. Both are optional in the
//! shape, so neither a region stated by a polygon nor a region stating no box violates a
//! modelled constraint and the OPERATION is what refuses each — with
//! `InvalidParameterException` (HTTP 400, `__type` and the body's own `Code` alike) and the
//! condition's own fixed sentence: the one naming the API that does not support polygons, and
//! the one stating that a region cannot leave its box out. Both are refused by the request's own
//! validation, BEFORE the video it names is resolved, so which object the request names cannot
//! change the answer. A list whose every region states its box is admitted and starts its job,
//! and a refused start records nothing.
//!
//! The table spans what the rule generalises over: WHICH of the two conditions the region breaks,
//! WHERE the region sits in the list (its only region, the second of two, the last of as many
//! regions as the model admits), how many points a polygon carries (one, three, the most the
//! shape admits, a point stating no coordinate, and none at all), whether a box is stated beside
//! the polygon, how the box is left out (the member absent, the member explicitly null, a box
//! stating not one coordinate), and
//! whether the video the request names is one the object store serves. The admitted half spans
//! the region lists the rule leaves alone: none at all, the empty list, one box, two boxes and
//! the most boxes the model admits.
//!
//! Nothing here waits on the clock: a refusal is answered at the instant it is asked, and an
//! admitted start is read back from the job store rather than polled.

use serde_json::{json, Value};
use service_com_amazonaws_rekognition_rekognitionservice::state;
use smithy_server_runtime::MultiServiceRouter;

// The router harness with the object store mounted, the dispatch helpers and the reduced reply
// come from the suites that already own them rather than being built again here.
use crate::face_collections::{call, Reply};
use crate::face_detection::{harness_with_object_store_on_engine, s3};

/// The operation under test, and a bucket and key this suite stages its video at — plus a bucket
/// the store never holds, so a row can name a video the object store does not serve.
const TEXT_ANALYSIS: &str = "StartTextDetection";
const BUCKET: &str = "rekognition-region-shape-videos";
const ABSENT_BUCKET: &str = "rekognition-region-shape-videos-missing";
const KEY: &str = "readings/clip.mp4";

/// The most regions a start may name: `RegionsOfInterest` is `length 0..10`
/// (`smithy_query(query="shape",shape="StartTextDetectionFilters")`).
const MAX_REGIONS_OF_INTEREST: usize = 10;

/// The most points a region's polygon is made of: `Polygon` "specifies a shape made up of up to
/// 10 `Point` objects to define a region of interest"
/// (`smithy_query(query="shape",shape="RegionOfInterest",member="Polygon")`).
const MAX_POLYGON_POINTS: usize = 10;

/// The token every refused row carries, which no refusal may commit. It satisfies the modelled
/// `ClientRequestToken` (`len 1..64`, `pattern ^[a-zA-Z0-9-_]+$`), so a row is refused for the
/// region it states and never for its token.
const TOKEN: &str = "region-shape-token";

/// The sentence a polygon region of interest is refused with: fixed text naming the API that
/// refused it, with nothing taken from the request.
fn polygon_unsupported_message(api: &str) -> String {
    format!(
        "The {api} API does not support polygons as a region of interest, only rectangles are \
         currently supported"
    )
}

/// The sentence a region of interest that states no bounding box is refused with. Fixed text for
/// the condition: it names neither the region nor the member path.
const MISSING_BOUNDING_BOX_MESSAGE: &str =
    "Region of Interest cannot contain null as value for Bounding Box.";

/// `Video` naming the object this suite staged, and one naming an object the store never held.
fn staged_video() -> Value {
    json!({ "S3Object": { "Bucket": BUCKET, "Name": KEY } })
}

fn unserved_video() -> Value {
    json!({ "S3Object": { "Bucket": ABSENT_BUCKET, "Name": KEY } })
}

/// One region of interest stated by its BOUNDING BOX — `[Width, Height, Left, Top]`.
fn boxed_region(geometry: [f64; 4]) -> Value {
    let [width, height, left, top] = geometry;
    json!({ "BoundingBox": { "Width": width, "Height": height, "Left": left, "Top": top } })
}

/// One region of interest stated by its POLYGON: `count` points along the frame's diagonal.
fn polygon_region(count: usize) -> Value {
    let points: Vec<Value> = (0..count)
        .map(|index| {
            let along = index as f64 / MAX_POLYGON_POINTS as f64;
            json!({ "X": along, "Y": along })
        })
        .collect();
    json!({ "Polygon": points })
}

/// `Filters` narrowing the analysis to `regions`, with the word filter the whole table carries so
/// a row differs from the others only in the regions it states.
fn filters(regions: Vec<Value>) -> Value {
    json!({
        "WordFilter": { "MinConfidence": 80.0 },
        "RegionsOfInterest": regions,
    })
}

/// One row of the refusal table: the video the start names, the regions it states and the
/// sentence the condition they break is refused with.
struct RefusedRow {
    case: &'static str,
    video: Value,
    regions: Vec<Value>,
    message: String,
}

/// Every way a start states a region this analysis cannot be narrowed to.
fn refused_rows() -> Vec<RefusedRow> {
    let boxes = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|index| {
                let step = index as f64 / 100.0;
                boxed_region([0.5, 0.25, step, step])
            })
            .collect()
    };
    let mut polygon_last_of_ten = boxes(MAX_REGIONS_OF_INTEREST - 1);
    polygon_last_of_ten.push(polygon_region(3));
    let mut boxless_last_of_ten = boxes(MAX_REGIONS_OF_INTEREST - 1);
    boxless_last_of_ten.push(json!({}));
    let polygon = polygon_unsupported_message(TEXT_ANALYSIS);
    let no_box = MISSING_BOUNDING_BOX_MESSAGE.to_string();

    vec![
        RefusedRow {
            case: "its only region, stated by a three-point polygon",
            video: staged_video(),
            regions: vec![polygon_region(3)],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "its only region, stated by a polygon of a single point",
            video: staged_video(),
            regions: vec![polygon_region(1)],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "its only region, stated by the most points the shape admits",
            video: staged_video(),
            regions: vec![polygon_region(MAX_POLYGON_POINTS)],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "a polygon whose one point states neither coordinate",
            video: staged_video(),
            regions: vec![json!({ "Polygon": [{}] })],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "a polygon stated with no point at all",
            video: staged_video(),
            regions: vec![json!({ "Polygon": [] })],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "a box first and a polygon second",
            video: staged_video(),
            regions: vec![boxed_region([1.0, 1.0, 0.0, 0.0]), polygon_region(4)],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "a polygon in the last of as many regions as the model admits",
            video: staged_video(),
            regions: polygon_last_of_ten,
            message: polygon.clone(),
        },
        RefusedRow {
            case: "one region stating a box and a polygon at once",
            video: staged_video(),
            regions: vec![json!({
                "BoundingBox": { "Width": 0.5, "Height": 0.5, "Left": 0.0, "Top": 0.0 },
                "Polygon": [{ "X": 0.0, "Y": 0.0 }, { "X": 0.5, "Y": 0.5 }],
            })],
            message: polygon.clone(),
        },
        RefusedRow {
            case: "a polygon on a video the object store does not serve",
            video: unserved_video(),
            regions: vec![polygon_region(3)],
            message: polygon.clone(),
        },
        RefusedRow {
            // A region stating a polygon is refused for the polygon it states, not for the box it
            // leaves out, so a list breaking both conditions is answered the polygon's sentence.
            case: "a region stating nothing beside a region stating a polygon",
            video: staged_video(),
            regions: vec![json!({}), polygon_region(2)],
            message: polygon,
        },
        RefusedRow {
            case: "its only region, stating neither a box nor a polygon",
            video: staged_video(),
            regions: vec![json!({})],
            message: no_box.clone(),
        },
        RefusedRow {
            case: "its only region, stating its box as null",
            video: staged_video(),
            regions: vec![json!({ "BoundingBox": null })],
            message: no_box.clone(),
        },
        RefusedRow {
            case: "its only region, whose box states not one coordinate",
            video: staged_video(),
            regions: vec![json!({ "BoundingBox": {} })],
            message: no_box.clone(),
        },
        RefusedRow {
            case: "a box first and a region stating no box second",
            video: staged_video(),
            regions: vec![boxed_region([0.5, 0.5, 0.0, 0.0]), json!({})],
            message: no_box.clone(),
        },
        RefusedRow {
            case: "a region stating no box in the last of as many regions as the model admits",
            video: staged_video(),
            regions: boxless_last_of_ten,
            message: no_box.clone(),
        },
        RefusedRow {
            case: "a region stating no box on a video the object store does not serve",
            video: unserved_video(),
            regions: vec![json!({})],
            message: no_box,
        },
    ]
}

/// The emulator with this suite's video staged in [`BUCKET`], and the engine it is mounted on
/// handed back beside it: whether a refused start RECORDED anything is read from the job store
/// itself. The staged object is opaque bytes — what a start measures off the media is the
/// business of the start-and-report suite, not of this rule.
async fn seeded() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    let (router, engine) = harness_with_object_store_on_engine();
    assert_eq!(
        s3(&router, &format!("/{BUCKET}"), &[]).await,
        200,
        "the video bucket must be created first"
    );
    assert_eq!(
        s3(&router, &format!("/{BUCKET}/{KEY}"), b"stored-video-object").await,
        200,
        "the video object must be stored"
    );
    (router, engine)
}

/// What every refusal of this rule must carry: the status, the envelope's `__type`, the body's
/// own `Code` and the condition's wording.
fn assert_region_refusal(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "InvalidParameterException",
        "case {case:?}: expected __type InvalidParameterException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Code").as_deref(),
        Some("InvalidParameterException"),
        "case {case:?}: expected the body's own Code InvalidParameterException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Message").as_deref(),
        Some(expected),
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.body
    );
    assert!(
        reply.field("JobId").is_none(),
        "case {case:?}: a refused start answers with no JobId, got {:?}",
        reply.body
    );
}

/// RULE: a region of interest that is not a stated rectangle is a parameter this analysis cannot
/// be narrowed to, so the start is refused with `InvalidParameterException` and the condition's
/// fixed sentence — whatever the polygon looks like, however the box is left out, wherever the
/// region sits in the list and whichever object the video names, because the request is validated
/// before the video is resolved.
#[tokio::test]
async fn a_region_of_interest_that_is_no_rectangle_is_refused_before_the_video_is_resolved() {
    let (router, engine) = seeded().await;

    for RefusedRow {
        case,
        video,
        regions,
        message,
    } in refused_rows()
    {
        let reply = call(
            &router,
            TEXT_ANALYSIS,
            json!({
                "Video": video,
                "Filters": filters(regions),
                "ClientRequestToken": TOKEN,
            }),
        )
        .await;
        assert_region_refusal(case, &reply, &message);
    }

    // A refused start records nothing: the store holds no job, so no identifier of this analysis
    // was minted for any row above.
    let store = state::service_state(&*engine).expect("the service's own store on this engine");
    let recorded = store.lock().video_jobs.running_at(std::time::SystemTime::now());
    assert_eq!(
        recorded, 0,
        "a refused start records no job, got {recorded} running"
    );

    // Nor was the token the refused rows carried committed: the SAME token with a request the
    // service can carry out is a first use, answered by starting the job it asks for rather than
    // with the refusal a committed token would earn it.
    let reply = call(
        &router,
        TEXT_ANALYSIS,
        json!({
            "Video": staged_video(),
            "Filters": filters(vec![boxed_region([0.5, 0.5, 0.0, 0.0])]),
            "ClientRequestToken": TOKEN,
        }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "the token no refusal committed is a first use, got {} with {:?}",
        reply.status, reply.body
    );
}

/// RULE, the other half: what the operation refuses is a region that is not a stated rectangle,
/// so a list whose every region states its box — of any length the model admits, including none —
/// still starts its job, and the job is recorded under the identifier the start answered with.
#[tokio::test]
async fn regions_stated_by_their_boxes_still_start_their_job() {
    let (router, engine) = seeded().await;
    let every_box: Vec<Value> = (0..MAX_REGIONS_OF_INTEREST)
        .map(|index| {
            let step = index as f64 / 100.0;
            boxed_region([0.5, 0.25, step, step])
        })
        .collect();

    let cases: Vec<(&str, Value)> = vec![
        ("no Filters member at all", json!({ "Video": staged_video() })),
        (
            "the empty region list the model admits",
            json!({ "Video": staged_video(), "Filters": filters(Vec::new()) }),
        ),
        (
            "one region stated by its box",
            json!({
                "Video": staged_video(),
                "Filters": filters(vec![boxed_region([0.5, 0.25, 0.125, 0.75])]),
            }),
        ),
        (
            "two regions, each stated by a box of its own",
            json!({
                "Video": staged_video(),
                "Filters": filters(vec![
                    boxed_region([1.0, 1.0, 0.0, 0.0]),
                    boxed_region([0.125, 0.0625, 0.75, 0.25]),
                ]),
            }),
        ),
        (
            "as many regions as the model admits, every one a box",
            json!({
                "Video": staged_video(),
                "Filters": filters(every_box),
            }),
        ),
    ];

    let store = state::service_state(&*engine).expect("the service's own store on this engine");
    for (case, body) in cases {
        let reply = call(&router, TEXT_ANALYSIS, body).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a start narrowed to boxes must be carried out, got {} with {:?}",
            reply.status, reply.body
        );
        let job_id = reply.string("JobId").unwrap_or_else(|| {
            panic!("case {case:?}: a start answers with a JobId, got {:?}", reply.body)
        });
        let held = store.lock();
        let job = held
            .video_jobs
            .get(&job_id)
            .unwrap_or_else(|| panic!("case {case:?}: the start must have recorded a job"));
        assert_eq!(
            job.analysis, TEXT_ANALYSIS,
            "case {case:?}: expected the job of this analysis, got {:?}",
            job.analysis
        );
    }
}
