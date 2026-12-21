// SPDX-License-Identifier: CC0-1.0

//! How Patch Manager refuses a `BaselineId` it cannot build an ARN from, and a `Filters` key a
//! baseline listing is narrowed by twice.
//!
//! Two rules, each as a table whose rows differ along what it generalises over:
//!
//! 1. **A `BaselineId` whose id part is not the form Patch Manager publishes for a baseline id
//!    (`pb-` and seventeen lowercase hexadecimal digits) is no name an ARN of a baseline can be
//!    built from, so the call cannot be authorized against one: it is refused HTTP 400
//!    `AccessDeniedException` with `One or more request parameters are invalid. Invalid ARN.`,
//!    before anything is looked up — while a value of that published form reaches the lookup
//!    and is answered by what the endpoint holds under it.** The rows differ along the WAY the
//!    id part misses the form (padded past it, too few digits, upper-case digits, another
//!    prefix, a name rather than an id) and along WHICH operation carries the member — every
//!    operation of this service whose input carries a `baselineId`.
//! 2. **A `Filters` key a baseline listing names more than once is refused HTTP 400
//!    `ValidationException` with one `<key> should not be specified more than one time.`
//!    sentence per REPEAT, joined by a comma and a newline — including when the list is longer
//!    than the model admits, where the repeats are reported rather than the list's length.**
//!    The rows differ along HOW MANY times a key is repeated (twice, three times, six times —
//!    past the modelled ceiling of five), along WHICH key is repeated, and against a request
//!    naming two distinct keys, which is served.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and every baseline a row reads back was created here, so
//! each answer is computed from persisted state.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, error_message, router, ACCOUNT, REGION};

/// The sentence Systems Manager refuses a reference it cannot read as a baseline ARN with:
/// fixed text, with nothing of the request in it.
const INVALID_ARN: &str = "One or more request parameters are invalid. Invalid ARN.";

/// The error class that refusal travels under.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// An id of the form Patch Manager publishes for a baseline id, which no baseline is held
/// under: the value every "still reaches the lookup" row is built from.
const UNHELD_BASELINE_ID: &str = "pb-0123456789abcdef0";

/// The patch group the two registration rows name, so their inputs carry the member each
/// requires.
const A_PATCH_GROUP: &str = "arn-guard fleet";

/// The ARN of the patch baseline `baseline_id` names in [`REGION`], the form Patch Manager
/// names one by (`arn:aws:ssm:<region>:<account>:patchbaseline/<id>`).
fn baseline_arn(baseline_id: &str) -> String {
    format!("arn:aws:ssm:{REGION}:{ACCOUNT}:patchbaseline/{baseline_id}")
}

/// Every operation of this service whose input carries a `baselineId`
/// (`smithy_query(query="operation", operation="DeletePatchBaseline,GetPatchBaseline,
/// UpdatePatchBaseline,RegisterDefaultPatchBaseline,RegisterPatchBaselineForPatchGroup,
/// DeregisterPatchBaselineForPatchGroup,DescribeEffectivePatchesForPatchBaseline")`), each
/// with the OTHER members its input requires.
fn operations_carrying_a_baseline_id() -> Vec<(&'static str, Value)> {
    vec![
        ("DeletePatchBaseline", json!({})),
        ("GetPatchBaseline", json!({})),
        ("UpdatePatchBaseline", json!({ "Description": "a write" })),
        ("RegisterDefaultPatchBaseline", json!({})),
        (
            "RegisterPatchBaselineForPatchGroup",
            json!({ "PatchGroup": A_PATCH_GROUP }),
        ),
        (
            "DeregisterPatchBaselineForPatchGroup",
            json!({ "PatchGroup": A_PATCH_GROUP }),
        ),
        ("DescribeEffectivePatchesForPatchBaseline", json!({})),
    ]
}

/// RULE 1: a reference whose id part is not the published form is refused for the ARN it is
/// not, at every operation that carries one.
#[tokio::test]
async fn a_reference_no_baseline_arn_can_be_built_from_is_refused_wherever_it_is_carried() {
    let router = router();

    // (case, the id part the ARN carries). Every row below is inside the character set and the
    // length band the member publishes, and opens with `arn`, so the grammar the service
    // publishes for the member admits it and the value reaches the handler.
    let resources: Vec<(&str, String)> = vec![
        (
            "an id of the published form padded past it",
            format!("pb-{}", "0".repeat(79 - 3)),
        ),
        (
            "an id with one hexadecimal digit too few",
            "pb-0123456789abcdef".to_string(),
        ),
        (
            "an id with one hexadecimal digit too many",
            "pb-0123456789abcdef01".to_string(),
        ),
        (
            "an id whose digits are upper-case hexadecimal",
            "pb-0123456789ABCDEF0".to_string(),
        ),
        (
            "an id whose digits are not hexadecimal",
            "pb-0123456789abcdefg".to_string(),
        ),
        (
            "seventeen hexadecimal digits under no prefix",
            "xy-0123456789abcdef0".to_string(),
        ),
        (
            "a baseline NAME rather than an id",
            "AWS-DefaultPatchBaseline".to_string(),
        ),
    ];

    for (case, resource) in &resources {
        let reference = baseline_arn(resource);
        assert!(
            reference.chars().count() <= 128,
            "case {case:?}: the row must stay inside the member's published band, got {} \
             characters",
            reference.chars().count()
        );
        for (operation, rest) in operations_carrying_a_baseline_id() {
            let mut body = rest;
            body["BaselineId"] = json!(reference);
            let (status, response) = call_in_region(&router, REGION, operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, ACCESS_DENIED),
                "case {case:?} at {operation}: expected 400 {ACCESS_DENIED} for {reference:?}, \
                 got {status} {response}"
            );
            assert_eq!(
                error_message(&response),
                INVALID_ARN,
                "case {case:?} at {operation}: expected {INVALID_ARN:?}, got {response}"
            );
        }
    }
}

/// RULE 1, the other side: a value of the published form reaches the lookup, so it is answered
/// by what the endpoint holds under it — the baseline a create persisted, or the refusal for a
/// baseline nothing holds — rather than by the ARN refusal.
#[tokio::test]
async fn a_reference_of_the_published_form_reaches_the_lookup() {
    let router = router();
    let (status, created) = call_in_region(
        &router,
        REGION,
        "CreatePatchBaseline",
        &json!({
            "Name": "Arn.Form.Baseline",
            "OperatingSystem": "WINDOWS",
            "ApprovedPatches": ["KB2032276"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the baseline the rows read back must be created first, got {status} {created}"
    );
    let held = created["BaselineId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports a BaselineId, got {created}"))
        .to_string();

    // (case, the value the read carries, the error class it is answered with — `None` for one
    // the read serves)
    let cases: Vec<(&str, String, Option<&str>)> = vec![
        ("the id of a baseline this endpoint holds", held.clone(), None),
        ("the ARN of that baseline", baseline_arn(&held), None),
        (
            "an id of the published form nothing is held under",
            UNHELD_BASELINE_ID.to_string(),
            Some("DoesNotExistException"),
        ),
        (
            "the ARN of an id nothing is held under",
            baseline_arn(UNHELD_BASELINE_ID),
            Some("DoesNotExistException"),
        ),
        (
            // The endpoint is read before the id's own form: a well-formed id at another
            // endpoint is the invalid resource id it has always been.
            "the ARN of a baseline of another Region",
            format!("arn:aws:ssm:eu-central-1:{ACCOUNT}:patchbaseline/{held}"),
            Some("InvalidResourceId"),
        ),
    ];
    for (case, value, expected) in &cases {
        let (status, response) = call_in_region(
            &router,
            REGION,
            "GetPatchBaseline",
            &json!({ "BaselineId": value }),
        )
        .await;
        match expected {
            None => assert_eq!(
                (status, response["Name"].as_str()),
                (200, Some("Arn.Form.Baseline")),
                "case {case:?}: the read must report the baseline held under {value:?}, got \
                 {status} {response}"
            ),
            Some(class) => assert_eq!(
                (status, error_code(&response).as_str()),
                (400, *class),
                "case {case:?}: expected 400 {class} for {value:?}, got {status} {response}"
            ),
        }
    }
}

/// The sentence a listing refuses a key it is narrowed by more than once with.
fn repeated(key: &str) -> String {
    format!("{key} should not be specified more than one time.")
}

/// One `DescribePatchBaselines` narrowed by `filters`.
async fn listing(router: &MultiServiceRouter, filters: Value) -> (u16, Value) {
    call_in_region(
        router,
        REGION,
        "DescribePatchBaselines",
        &json!({ "Filters": filters }),
    )
    .await
}

/// One `Filters` entry on `key`.
fn filter(key: &str, value: &str) -> Value {
    json!({ "Key": key, "Values": [value] })
}

/// RULE 2: a repeated filter key is refused with one sentence per repeat, whatever the length
/// of the filter list — and two distinct keys narrow the listing rather than being refused.
#[tokio::test]
async fn a_filter_key_named_more_than_once_is_refused_once_per_repeat() {
    let router = router();

    // (case, the filters the listing carries, the sentences the refusal must state in order)
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "one key named twice",
            json!([
                filter("NAME_PREFIX", "AWS-"),
                filter("NAME_PREFIX", "My-"),
            ]),
            vec![repeated("NAME_PREFIX")],
        ),
        (
            "one key named three times",
            json!([
                filter("NAME_PREFIX", "AWS-"),
                filter("NAME_PREFIX", "My-"),
                filter("NAME_PREFIX", "Our-"),
            ]),
            vec![repeated("NAME_PREFIX"), repeated("NAME_PREFIX")],
        ),
        (
            // Past the length the model admits for the list (`PatchOrchestratorFilterList`,
            // `length 0..5`): the repeats are what the request is refused for, not the length.
            "one key named six times",
            json!([
                filter("NAME_PREFIX", "a"),
                filter("NAME_PREFIX", "b"),
                filter("NAME_PREFIX", "c"),
                filter("NAME_PREFIX", "d"),
                filter("NAME_PREFIX", "e"),
                filter("NAME_PREFIX", "f"),
            ]),
            vec![repeated("NAME_PREFIX"); 5],
        ),
        (
            "another key named twice",
            json!([
                filter("OPERATING_SYSTEM", "WINDOWS"),
                filter("OPERATING_SYSTEM", "SUSE"),
            ]),
            vec![repeated("OPERATING_SYSTEM")],
        ),
        (
            "two keys repeated between them",
            json!([
                filter("OWNER", "AWS"),
                filter("NAME_PREFIX", "AWS-"),
                filter("OWNER", "Self"),
                filter("NAME_PREFIX", "My-"),
            ]),
            vec![repeated("OWNER"), repeated("NAME_PREFIX")],
        ),
    ];
    for (case, filters, sentences) in &cases {
        let (status, response) = listing(&router, filters.clone()).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {response}"
        );
        let expected = sentences.join(",\n");
        assert_eq!(
            error_message(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {response}"
        );
    }

    // Two DISTINCT keys name two properties to narrow by, which is what a filter list is: the
    // listing is served.
    let (status, response) = listing(
        &router,
        json!([
            filter("OWNER", "AWS"),
            filter("OPERATING_SYSTEM", "WINDOWS"),
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case two distinct keys: the listing must be served, got {status} {response}"
    );
    assert!(
        response["BaselineIdentities"].is_array(),
        "case two distinct keys: the listing reports the baselines it narrowed to, got \
         {response}"
    );
}
