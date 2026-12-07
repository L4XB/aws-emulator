// SPDX-License-Identifier: CC0-1.0

//! `DetectLabels` on a frame a client ordinarily submits — a plain field of one colour, a
//! photograph's drift, a portrait — end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: RekognitionService.DetectLabels`), submitted inline and read back out of this
//! emulator's own Amazon S3, through the same [`MultiServiceRouter`] the production emulator
//! mounts.
//!
//! THE RULE UNDER TEST: "for each object, scene, and concept the API returns one or more labels",
//! and every OUTCOME a reading of a frame has is a reading of that frame rather than the absence of
//! one, so a frame this service decoded is answered by a PLURAL scored set of labels — even the
//! simplest valid picture, one nothing in which varies — and the two narrowing members then narrow
//! that one set and nothing else: "the service returns the specified number of highest confidence
//! labels" (`MaxLabels`) keeps a prefix of it, and "Amazon Rekognition doesn't return any labels
//! with confidence lower than this specified value" (`MinConfidence`) keeps the labels of it that
//! clear the floor, at the confidences already measured for them. Neither re-scores a label,
//! neither adds one, and a rising floor can only ever remove labels, so the answers at two floors
//! are nested.
//!
//! Every frame below is DRAWN by the test, and every expectation is computed from the WIDE answer
//! the same frame measures at the floor of the scale — never from a recorded value. The table spans
//! what the rule generalises over: how the frame is drawn (a flat field, a drift, fine detail, a
//! portrait an object is located in), the colour drawn, the size of the frame, both formats the
//! operation reads, how the image was submitted (inline or as an `S3Object`) and the narrowing
//! asked for: every published bound of `MinConfidence` and of `MaxLabels`, and one past each.

use image::{ImageFormat, RgbImage};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::face_collections::{bytes_image, call, harness, Reply};
use crate::face_detection::{harness_with_object_store, s3, Portrait, BUCKET};
// Drawn with the kit the measurement suite owns, so one frame is drawn one way for the crate.
use crate::measured_labels_cover_every_frame::{detailed, encoded, flat, graded};

/// `MinConfidence` is `Percent`, `range 0..100`, and `MaxLabels` is `UInteger`, `range 0..` with a
/// published ceiling of "1000 labels"
/// (`smithy_query(query="operation",operation="DetectLabels")`).
const PERCENT_MIN: f64 = 0.0;
const PERCENT_MAX: f64 = 100.0;
const MAX_LABELS_LIMIT: i64 = 1_000;

/// The floor a request naming no `MinConfidence` is narrowed to: "if MinConfidence is not
/// specified, the operation returns labels with a confidence values greater than or equal to 55
/// percent".
const DEFAULT_MIN_CONFIDENCE: f64 = 55.0;

/// The floors a client ranking labels reaches for, and the two this operation's narrowing
/// relations are most often exercised at.
const A_RAISED_FLOOR: f64 = 70.0;
const A_HIGH_FLOOR: f64 = 95.0;

/// One `DetectLabels` call.
async fn detect(router: &MultiServiceRouter, body: Value) -> Reply {
    call(router, "DetectLabels", body).await
}

/// The request for one image, narrowed the way a row asks.
fn request(image: Value, floor: Option<f64>, cap: Option<i64>) -> Value {
    let mut body = json!({ "Image": image });
    let members = body.as_object_mut().expect("the request is an object");
    if let Some(floor) = floor {
        members.insert("MinConfidence".to_string(), json!(floor));
    }
    if let Some(cap) = cap {
        members.insert("MaxLabels".to_string(), json!(cap));
    }
    body
}

/// The `Labels` of a successful answer, with the model that produced them named.
fn labels_of(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: DetectLabels answers a frame it can decode, got {} with {:?}",
        reply.status, reply.body
    );
    assert!(
        reply
            .string("LabelModelVersion")
            .is_some_and(|version| !version.is_empty()),
        "case {case:?}: label detection ran, so the model that ran is named, got {:?}",
        reply.body
    );
    reply
        .field("Labels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: Labels is present, got {:?}", reply.body))
}

/// One label's measured confidence.
fn confidence(case: &str, label: &Value) -> f64 {
    label
        .get("Confidence")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a label carries the confidence measured for it, got {label:?}")
        })
}

/// The names reported, in the order they were reported.
fn names(labels: &[Value]) -> Vec<String> {
    labels
        .iter()
        .filter_map(|label| label.get("Name").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The whole measurement of a frame: its answer at the floor of the scale, where the request
/// narrows nothing away and nothing caps the list.
async fn whole_measurement(router: &MultiServiceRouter, case: &str, image: Value) -> Vec<Value> {
    labels_of(
        case,
        &detect(router, request(image, Some(PERCENT_MIN), None)).await,
    )
}

/// One row of the table: a frame, the key it is staged in Amazon S3 under, and its bytes.
struct Frame {
    case: &'static str,
    key: &'static str,
    bytes: Vec<u8>,
}

impl Frame {
    fn drawn(case: &'static str, key: &'static str, frame: &RgbImage, format: ImageFormat) -> Self {
        Self {
            case,
            key,
            bytes: encoded(frame, format),
        }
    }
}

/// The rows a flat field of one colour makes: the simplest valid picture a client stores and then
/// tags, in either format the operation reads and at several sizes and colours. Each is a frame
/// whose pixels do not vary, which is the case this suite was filed for.
fn plain_frames() -> Vec<Frame> {
    vec![
        // The shape of the recorded case: a small square of one solid colour, carried as a JPEG.
        Frame::drawn(
            "a flat field of one chromatic colour, as JPEG",
            "alpha.jpg",
            &flat(64, 64, [200, 30, 30]),
            ImageFormat::Jpeg,
        ),
        Frame::drawn(
            "the same flat field in the other format the service reads",
            "alpha.png",
            &flat(64, 64, [200, 30, 30]),
            ImageFormat::Png,
        ),
        Frame::drawn(
            "a larger flat field of an achromatic colour",
            "white.png",
            &flat(96, 96, [255, 255, 255]),
            ImageFormat::Png,
        ),
        Frame::drawn(
            "a wide flat field of a colour two families share a hue with",
            "brown.jpg",
            &flat(200, 120, [120, 70, 20]),
            ImageFormat::Jpeg,
        ),
    ]
}

/// Every row, one per thing the rule generalises over: the flat fields above, a frame whose tones
/// drift the way a photograph's do, one of fine detail, and a portrait an object is located in.
fn frames() -> Vec<Frame> {
    let mut rows = plain_frames();
    rows.extend([
        Frame::drawn(
            "a frame whose tones drift across it",
            "graded.png",
            &graded(120, 60),
            ImageFormat::Png,
        ),
        Frame::drawn(
            "a frame of fine detail, as a photograph's detail reads",
            "detailed.png",
            &detailed(96, 96, 0x4D2C_1A7B),
            ImageFormat::Png,
        ),
        Frame {
            case: "a portrait an object was located in",
            key: "portrait.png",
            bytes: Portrait::one_face().png(),
        },
    ]);
    rows
}

/// RULE: a frame this service decodes is answered by MORE THAN ONE scored label, so a client that
/// ranks or pages labels has something to rank. Every row is read at the floor of the scale, where
/// the request narrows nothing away, and the answer is ordered highest confidence first with every
/// confidence a percentage.
#[tokio::test]
async fn a_decoded_frame_is_answered_by_more_than_one_scored_label() {
    let router = harness();
    for frame in frames() {
        let case = frame.case;
        let wide = whole_measurement(&router, case, bytes_image(&frame.bytes)).await;
        assert!(
            wide.len() >= 2,
            "case {case:?}: a frame this service decoded establishes more than one concept or \
             entity, so the answer holds more than one label, got {wide:?}"
        );
        for label in &wide {
            let measured = confidence(case, label);
            assert!(
                (PERCENT_MIN..=PERCENT_MAX).contains(&measured),
                "case {case:?}: a confidence is a percentage, got {measured} in {label:?}"
            );
        }
        for pair in wide.windows(2) {
            assert!(
                confidence(case, &pair[0]) >= confidence(case, &pair[1]),
                "case {case:?}: \"the service returns the specified number of highest confidence \
                 labels\", so the answer is ordered highest first, got {:?}",
                names(&wide)
            );
        }
    }
}

/// RULE: `MaxLabels` is a CAP over that one scored set — it keeps the highest-confidence labels of
/// it and nothing else — so every cap from one up to past the whole answer leaves exactly a prefix
/// of the wide answer, at the confidences already measured. Every published bound of the member is
/// covered, and one past each.
#[tokio::test]
async fn max_labels_keeps_the_highest_confidence_prefix_of_that_answer() {
    let router = harness();
    for frame in frames() {
        let case = frame.case;
        let image = bytes_image(&frame.bytes);
        let wide = whole_measurement(&router, case, image.clone()).await;
        let caps: Vec<i64> = (1..=i64::try_from(wide.len() + 1).expect("the cap fits"))
            .chain([MAX_LABELS_LIMIT, MAX_LABELS_LIMIT + 1])
            .collect();
        for cap in caps {
            let case = format!("{case}, capped at {cap}");
            let capped = labels_of(
                &case,
                &detect(&router, request(image.clone(), Some(PERCENT_MIN), Some(cap))).await,
            );
            let kept = usize::try_from(cap).expect("the cap fits").min(wide.len());
            assert_eq!(
                capped,
                wide[..kept].to_vec(),
                "case {case:?}: a cap keeps the {kept} highest-confidence labels of the wide \
                 answer and re-scores none, got {capped:?} of {wide:?}"
            );
        }
    }
}

/// RULE: `MinConfidence` is a monotone FILTER over the same scores — raising it can only remove
/// labels — so the answer at any floor is exactly the labels of the wide answer that clear it, and
/// the answers at a rising sequence of floors are nested. The floors run every published bound of
/// the member, one past each, the documented default, the two a client reaches for, and the
/// confidences the frame itself measured with a midpoint between each pair.
#[tokio::test]
async fn min_confidence_only_removes_labels_of_that_answer() {
    let router = harness();
    for frame in frames() {
        let case = frame.case;
        let image = bytes_image(&frame.bytes);
        let wide = whole_measurement(&router, case, image.clone()).await;
        let measured: Vec<f64> = wide.iter().map(|label| confidence(case, label)).collect();
        // The floors every row is asked at: the published bounds, the documented default, the two
        // a client reaches for, each confidence the frame measured, and a midpoint between each
        // neighbouring pair of them — where a floor that splits the answer sits.
        let mut floors = vec![
            PERCENT_MIN,
            1.0,
            DEFAULT_MIN_CONFIDENCE,
            A_RAISED_FLOOR,
            A_HIGH_FLOOR,
            PERCENT_MAX,
        ];
        floors.extend(measured.iter().copied());
        floors.extend(
            measured
                .windows(2)
                .map(|pair| (pair[0] + pair[1]) / 2.0)
                .filter(|floor| floor.is_finite()),
        );
        floors.sort_by(f64::total_cmp);

        let mut narrower: Option<(f64, Vec<Value>)> = None;
        for floor in floors {
            let case = format!("{case}, floored at {floor}");
            let kept = labels_of(
                &case,
                &detect(&router, request(image.clone(), Some(floor), None)).await,
            );
            let expected: Vec<Value> = wide
                .iter()
                .filter(|label| confidence(&case, label) >= floor)
                .cloned()
                .collect();
            assert_eq!(
                kept, expected,
                "case {case:?}: a floor keeps the labels of the wide answer that clear it, at the \
                 confidences already measured for them, got {kept:?} of {wide:?}"
            );
            if let Some((lower, below)) = narrower.as_ref() {
                assert!(
                    kept.iter().all(|label| below.contains(label)),
                    "case {case:?}: raising the floor from {lower} to {floor} can only remove \
                     labels, got {kept:?} against {below:?}"
                );
            }
            narrower = Some((floor, kept));
        }
    }
}

/// The consequence a client observes, and the one this suite was filed for: the plain frame it
/// stores and then tags is answered by a set a cap and a floor really narrow — `MaxLabels` of one
/// selects the highest-confidence label of the wider answer, and a floor raised above part of that
/// answer removes those labels and no others — and the same holds for the frame read back out of
/// this emulator's own Amazon S3, which answers exactly as the same bytes submitted inline.
#[tokio::test]
async fn the_frame_a_client_stages_in_s3_narrows_by_max_labels_and_min_confidence() {
    let router = harness_with_object_store();
    assert_eq!(
        s3(&router, &format!("/{BUCKET}"), &[]).await,
        200,
        "the bucket the frames are staged in must be created"
    );
    for frame in plain_frames() {
        let case = frame.case;
        assert_eq!(
            s3(&router, &format!("/{BUCKET}/{}", frame.key), &frame.bytes).await,
            200,
            "case {case:?}: the frame must be staged"
        );
        let staged = json!({ "S3Object": { "Bucket": BUCKET, "Name": frame.key } });

        // The answer a client asking for the top ten labels above a raised floor gets.
        let wide = labels_of(
            case,
            &detect(
                &router,
                request(staged.clone(), Some(A_RAISED_FLOOR), Some(10)),
            )
            .await,
        );
        assert!(
            wide.len() >= 2,
            "case {case:?}: the frame establishes more than one label above {A_RAISED_FLOOR}, so \
             the cap and the floor have something to narrow, got {wide:?}"
        );
        for label in &wide {
            assert!(
                confidence(case, label) >= A_RAISED_FLOOR,
                "case {case:?}: no label below the floor the request named is reported, got \
                 {label:?}"
            );
        }
        assert_eq!(
            labels_of(
                case,
                &detect(
                    &router,
                    request(
                        bytes_image(&frame.bytes),
                        Some(A_RAISED_FLOOR),
                        Some(10)
                    ),
                )
                .await,
            ),
            wide,
            "case {case:?}: a frame read from an S3 object measures what the same bytes measure \
             inline"
        );

        // The cap of one selects the top of that same answer.
        assert_eq!(
            labels_of(
                case,
                &detect(&router, request(staged.clone(), Some(A_RAISED_FLOOR), Some(1))).await,
            ),
            wide[..1].to_vec(),
            "case {case:?}: a cap of one keeps the highest-confidence label of the wide answer, \
             got it against {wide:?}"
        );

        // A floor above part of that answer removes those labels and no others.
        let high = labels_of(
            case,
            &detect(&router, request(staged, Some(A_HIGH_FLOOR), Some(10))).await,
        );
        assert_eq!(
            high,
            wide.iter()
                .filter(|label| confidence(case, label) >= A_HIGH_FLOOR)
                .cloned()
                .collect::<Vec<Value>>(),
            "case {case:?}: a floor of {A_HIGH_FLOOR} keeps the labels of the wide answer that \
             clear it and adds none, got {high:?} of {wide:?}"
        );
        assert!(
            high.len() <= wide.len(),
            "case {case:?}: raising the floor can only remove labels, got {high:?} of {wide:?}"
        );
    }
}
