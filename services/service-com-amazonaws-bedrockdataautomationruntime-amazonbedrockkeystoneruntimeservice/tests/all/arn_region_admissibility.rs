// SPDX-License-Identifier: CC0-1.0

//! Which caller-supplied resource ARNs the endpoint being called will resolve at all.
//!
//! Every assertion goes through `MultiServiceRouter::dispatch`, so it exercises the same
//! awsJson1_1 path a real SDK takes.
//!
//! The rule under test: an endpoint serves ONE region, and a resource ARN names the region
//! its resource lives in, so an ARN whose region field is not the region being called
//! addresses a resource this endpoint could never hold — an INPUT fault, refused with the
//! modelled `ValidationException` before the store is asked, rather than reported as an
//! absent resource. The rows span the partition, the region label and the resource-id form,
//! and they run over every operation of this service that resolves a caller-supplied ARN,
//! because the rule is the service's and not one operation's. The other side of it is here
//! too: an ARN naming the region being called is resolved, whether it names a retained
//! invocation (served) or none (a lookup miss).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, tag_key_router, tag_key_submission, REGION};

/// The error code an ARN that cannot belong to the serving region earns (`smithy_query`
/// operation `GetDataAutomationStatus`, which declares `ValidationException` with
/// `@httpError 400`).
const VALIDATION_CODE: &str = "ValidationException";

/// The message that refusal carries. Spelled out rather than read off the crate, so a
/// wording change fails here: it is a fixed sentence with no variable parts — neither the
/// region the ARN named nor the one being served appears in it.
const FOREIGN_REGION_MESSAGE: &str = "The provided ARN is invalid for the service region";

/// What an ARN naming the serving region but no retained invocation earns instead: the
/// service's own not-found refusal, which is what tells "this endpoint cannot address that
/// ARN at all" from "nothing of that name is here".
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The message that refusal carries (`unknown_invocation_refusal` is the suite about it).
const NOT_FOUND_MESSAGE: &str = "Data Automation Invocation ARN not found.";

/// Where the submission below writes its output.
const OUTPUT_PREFIX: &str = "s3://out-bucket/arn-region/";

/// One operation that resolves a caller-supplied invocation ARN: its name, and how it
/// carries that ARN. Every such operation of this service is here.
type ArnKeyedOperation = (&'static str, fn(&str) -> serde_json::Value);

/// Every operation this service has that resolves a caller-supplied invocation ARN, each
/// carrying a tag list the modelled constraints admit so that nothing but the ARN can decide
/// the answer.
const ARN_KEYED_OPERATIONS: [ArnKeyedOperation; 4] = [
    ("GetDataAutomationStatus", |arn| {
        json!({"invocationArn": arn})
    }),
    ("ListTagsForResource", |arn| json!({"resourceARN": arn})),
    ("TagResource", |arn| {
        json!({"resourceARN": arn, "tags": [{"key": "team", "value": "finance"}]})
    }),
    ("UntagResource", |arn| {
        json!({"resourceARN": arn, "tagKeys": ["team"]})
    }),
];

/// Submit one invocation in the served region and answer its minted `invocationArn`.
async fn submit(router: &MultiServiceRouter) -> String {
    let answer = call(
        router,
        "InvokeDataAutomationAsync",
        tag_key_submission(OUTPUT_PREFIX, None),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "a well-formed submission must be accepted, got {} / {}",
        answer.status, answer.body
    );
    answer.body["invocationArn"]
        .as_str()
        .expect("the submission must answer with an ARN")
        .to_string()
}

/// An invocation ARN in `partition` and `region`, for the account this emulator mints for.
fn invocation_arn(partition: &str, region: &str, id: &str) -> String {
    format!(
        "arn:{partition}:bedrock:{region}:{}:data-automation-invocation/{id}",
        emulator_server::EMULATOR_ACCOUNT_ID
    )
}

#[tokio::test]
async fn an_arn_outside_the_serving_region_is_an_input_fault_for_every_arn_keyed_operation() {
    let router = tag_key_router("arn-region-receipts");

    // Rows differ along the PARTITION (every one the modelled pattern admits), the region
    // LABEL (a deployed one of another geography, a partition-specific one, one past the
    // published label bound, and the empty field the pattern's `[a-zA-Z0-9-]*` admits) and
    // the resource-id form — none of which can make an ARN belong to the region being
    // called.
    //
    // (case, the ARN)
    let foreign: [(&str, String); 7] = [
        (
            "another region of the same partition",
            invocation_arn("aws", "eu-central-1", "7"),
        ),
        (
            "the neighbouring region of the same geography",
            invocation_arn("aws", "us-east-1", "absent"),
        ),
        (
            "the GovCloud partition",
            invocation_arn("aws-us-gov", "us-gov-east-1", "aZ_9-x"),
        ),
        (
            "the China partition, a long id",
            invocation_arn("aws-cn", "cn-northwest-1", &"7".repeat(40)),
        ),
        (
            "an ISO partition",
            invocation_arn("aws-iso", "us-iso-east-1", "abc"),
        ),
        (
            "a region label past the published bound",
            invocation_arn("aws", &"a".repeat(21), "abc"),
        ),
        ("no region field at all", invocation_arn("aws", "", "abc")),
    ];

    let expected = (400, VALIDATION_CODE, FOREIGN_REGION_MESSAGE);
    for (case, arn) in &foreign {
        for (operation, build) in ARN_KEYED_OPERATIONS {
            let answer = call(&router, operation, build(arn)).await;
            assert_eq!(
                (answer.status, answer.error_code(), answer.message()),
                expected,
                "case {case:?} ({arn}) on {operation}: expected {expected:?}, got {} / {}",
                answer.status,
                answer.body
            );
        }
    }
}

#[tokio::test]
async fn an_arn_of_the_serving_region_is_resolved_rather_than_refused_on_its_region() {
    // The other side of the rule, so it cannot be satisfied by refusing everything: an ARN
    // whose region IS the one being called reaches the store — and is answered by what the
    // store holds, not by the region check. One row names a retained invocation (served),
    // the others name none (the service's own not-found refusal).
    let router = tag_key_router("arn-region-served-receipts");
    let retained = submit(&router).await;

    for (operation, build) in ARN_KEYED_OPERATIONS {
        let answer = call(&router, operation, build(&retained)).await;
        assert_eq!(
            answer.status, 200,
            "case a retained ARN of the serving region on {operation}: expected 200, got {} / {}",
            answer.status, answer.body
        );
    }

    // (case, an ARN of the serving region that names no retained invocation)
    let absent: [(&str, String); 3] = [
        ("a plain id", invocation_arn("aws", REGION, "absent")),
        ("a single-digit id", invocation_arn("aws", REGION, "7")),
        (
            "every id character class",
            invocation_arn("aws", REGION, "aZ_9-x"),
        ),
    ];
    let expected = (400, NOT_FOUND_CODE, NOT_FOUND_MESSAGE);
    for (case, arn) in &absent {
        for (operation, build) in ARN_KEYED_OPERATIONS {
            let answer = call(&router, operation, build(arn)).await;
            assert_eq!(
                (answer.status, answer.error_code(), answer.message()),
                expected,
                "case {case:?} ({arn}) on {operation}: an ARN of the serving region must be \
                 resolved against the store, expected {expected:?}, got {} / {}",
                answer.status,
                answer.body
            );
        }
    }
}

#[tokio::test]
async fn the_region_check_runs_before_anything_is_read_or_edited() {
    // The refusal is an INPUT fault, so it is answered before the store is asked: a tag edit
    // naming an ARN of another region changes nothing, and the resource that ARN's id would
    // name in THIS region is untouched.
    let router = tag_key_router("arn-region-untouched-receipts");
    let retained = submit(&router).await;
    let id = crate::support::invocation_id(&retained);
    let foreign = invocation_arn("aws", "eu-central-1", id);

    let tagged = call(
        &router,
        "TagResource",
        json!({"resourceARN": foreign, "tags": [{"key": "team", "value": "finance"}]}),
    )
    .await;
    assert_eq!(
        (tagged.status, tagged.error_code(), tagged.message()),
        (400, VALIDATION_CODE, FOREIGN_REGION_MESSAGE),
        "case a tag edit on another region's ARN: expected the input fault, got {} / {}",
        tagged.status,
        tagged.body
    );

    let listed = call(
        &router,
        "ListTagsForResource",
        json!({"resourceARN": retained}),
    )
    .await;
    assert_eq!(
        listed.body["tags"],
        json!([]),
        "case a tag edit on another region's ARN: the resource of the serving region must \
         carry no tag the refused request named, got {}",
        listed.body
    );
}
