// SPDX-License-Identifier: CC0-1.0

//! The Region an ARN this API addresses a resource by has to name.
//!
//! RULE: DataSync is a REGIONAL service — each endpoint holds the agents, locations and
//! tasks of the one Region it serves — so a request carrying an ARN of one of this service's
//! own resources whose Region field is not that Region is refused as the modelled client
//! error (`InvalidRequestException`, HTTP 400) with the bad-parameter class in `errorCode`
//! and the message `"Invalid parameter: ARN region (<region>) must match service endpoint
//! region."`, whose one variable part is the Region field copied out of the caller's own ARN.
//! The refusal is decided from the request alone, so it is answered BEFORE the member's
//! declared `@length` bound is weighed and BEFORE this service resolves anything: an ARN that
//! is too long reports its Region rather than its length, and an ARN naming a resource this
//! endpoint really holds mutates nothing.
//!
//! The rule is about the VALUE, not about the member: it holds wherever the request carries
//! such an ARN — a member of its own, an element of a list of them, a member of a nested
//! configuration structure.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, signed for the Region
//! the endpoint serves and dispatched by the multi-service router. Nothing reaches into the
//! state struct.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request in this suite signs for, which is therefore the Region the
/// endpoint serving them serves.
const SIGNED_REGION: &str = "us-west-2";

/// The class this service puts in `errorCode` for a request whose parameters are wrong.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The declared maximum of every resource-ARN member of this model (`AgentArn`,
/// `LocationArn`, `TaskArn`, `TaskExecutionArn` and `TaggableResourceArn` are each
/// `@length(min: 0, max: 128)`), the bound the Region rule is read ahead of.
const MAX_ARN_LENGTH: usize = 128;

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// An ARN of this service, in `region`, from the account the emulator answers for:
/// `resource` is the ARN's resource part (`agent/agent-…`, `location/loc-…`).
fn datasync_arn(region: &str, resource: &str) -> String {
    format!(
        "arn:aws:datasync:{region}:{account}:{resource}",
        account = engine::emulator_account_id()
    )
}

/// A syntactically legal Region label of `length` characters that is not this endpoint's.
///
/// The modelled resource-ARN patterns admit `[a-z\-0-9]+` in the Region field, so a run of
/// one lower-case letter is a Region segment the model itself accepts and only the endpoint
/// rejects — which is what keeps these rows about the Region rule rather than about the
/// pattern.
fn bogus_region(length: usize) -> String {
    "q".repeat(length)
}

/// How long a Region label has to be for `datasync_arn(region, resource)` to be exactly
/// `total` characters.
fn region_length_for(resource: &str, total: usize) -> usize {
    let around_the_region = datasync_arn("", resource).len();
    total
        .checked_sub(around_the_region)
        .unwrap_or_else(|| panic!("{resource} leaves no room for a {total}-character ARN"))
}

/// Assert `parsed` is the whole envelope an ARN naming `named_region` earns.
fn assert_region_refusal(status: u16, parsed: &Value, named_region: &str, case: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {parsed}"
    );
    assert!(
        parsed["__type"]
            .as_str()
            .unwrap_or_default()
            .ends_with("InvalidRequestException"),
        "case {case:?}: expected the modelled client error, got {parsed}"
    );
    assert_eq!(
        parsed["errorCode"].as_str(),
        Some(INVALID_PARAMETER),
        "case {case:?}: expected errorCode {INVALID_PARAMETER:?}, got {parsed}"
    );
    // The Region is read ahead of the layer that resolves a DataSync resource, and that
    // layer is the one which sets the second code member as well.
    assert!(
        parsed.get("datasyncErrorCode").is_none(),
        "case {case:?}: this class carries errorCode alone, got {parsed}"
    );
    assert_eq!(
        parsed["message"].as_str(),
        Some(
            format!("Invalid parameter: ARN region ({named_region}) must match service endpoint region.")
                .as_str()
        ),
        "case {case:?}: wrong refusal wording, got {parsed}"
    );
}

/// Assert `parsed` is NOT the Region refusal — whatever else this operation answers for the
/// request.
fn assert_not_a_region_refusal(parsed: &Value, case: &str) {
    assert!(
        !parsed["message"]
            .as_str()
            .unwrap_or_default()
            .contains("ARN region"),
        "case {case:?}: an ARN of the Region this endpoint serves is not refused for its \
         Region, got {parsed}"
    );
}

/// One request carrying an ARN of this service, and where in it that ARN sits.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The resource part of the ARN the request carries.
    resource: &'static str,
    /// The whole request body, built around that ARN.
    body: fn(&str) -> Value,
}

/// A resource part of each ARN kind this model declares a member for.
const AGENT: &str = "agent/agent-0a1b2c3d4e5f6a7b8";
const LOCATION: &str = "location/loc-0abcdef1234567890";
const TASK: &str = "task/task-0123456789abcdef0";
const EXECUTION: &str = "task/task-0123456789abcdef0/execution/exec-0fedcba98765432a1";

/// Every place a request of this service carries an ARN of one of its own resources: one
/// operation per ARN member the model declares, including the two that carry it inside a
/// LIST and the one that carries it inside a nested configuration STRUCTURE.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a run to stop",
            operation: "CancelTaskExecution",
            resource: EXECUTION,
            body: |arn| json!({ "TaskExecutionArn": arn }),
        },
        Row {
            case: "a run to read",
            operation: "DescribeTaskExecution",
            resource: EXECUTION,
            body: |arn| json!({ "TaskExecutionArn": arn }),
        },
        Row {
            case: "an agent to delete",
            operation: "DeleteAgent",
            resource: AGENT,
            body: |arn| json!({ "AgentArn": arn }),
        },
        Row {
            case: "an agent to read",
            operation: "DescribeAgent",
            resource: AGENT,
            body: |arn| json!({ "AgentArn": arn }),
        },
        Row {
            case: "an agent to rename",
            operation: "UpdateAgent",
            resource: AGENT,
            body: |arn| json!({ "AgentArn": arn, "Name": "renamed" }),
        },
        Row {
            case: "a location to delete",
            operation: "DeleteLocation",
            resource: LOCATION,
            body: |arn| json!({ "LocationArn": arn }),
        },
        Row {
            case: "a location to read",
            operation: "DescribeLocationS3",
            resource: LOCATION,
            body: |arn| json!({ "LocationArn": arn }),
        },
        Row {
            case: "a task to read",
            operation: "DescribeTask",
            resource: TASK,
            body: |arn| json!({ "TaskArn": arn }),
        },
        Row {
            case: "a task to start",
            operation: "StartTaskExecution",
            resource: TASK,
            body: |arn| json!({ "TaskArn": arn }),
        },
        Row {
            case: "a task whose runs are listed",
            operation: "ListTaskExecutions",
            resource: TASK,
            body: |arn| json!({ "TaskArn": arn }),
        },
        Row {
            case: "a taggable resource read",
            operation: "ListTagsForResource",
            resource: TASK,
            body: |arn| json!({ "ResourceArn": arn }),
        },
        Row {
            case: "a taggable resource tagged",
            operation: "TagResource",
            resource: LOCATION,
            body: |arn| json!({ "ResourceArn": arn, "Tags": [{ "Key": "team", "Value": "a" }] }),
        },
        Row {
            case: "a taggable resource untagged",
            operation: "UntagResource",
            resource: AGENT,
            body: |arn| json!({ "ResourceArn": arn, "Keys": ["team"] }),
        },
        Row {
            case: "both ends of a task",
            operation: "CreateTask",
            resource: LOCATION,
            body: |arn| json!({ "SourceLocationArn": arn, "DestinationLocationArn": arn }),
        },
        Row {
            case: "an agent in a list",
            operation: "CreateLocationObjectStorage",
            resource: AGENT,
            body: |arn| {
                json!({
                    "ServerHostname": "storage.example.com",
                    "BucketName": "region-scope",
                    "AgentArns": [arn],
                })
            },
        },
        Row {
            case: "an agent in a list inside a configuration structure",
            operation: "CreateLocationNfs",
            resource: AGENT,
            body: |arn| {
                json!({
                    "Subdirectory": "/export/home",
                    "ServerHostname": "nfs.example.com",
                    "OnPremConfig": { "AgentArns": [arn] },
                })
            },
        },
    ]
}

/// RULE: every request carrying an ARN of one of this service's resources in a Region other
/// than the one the endpoint serves is refused with the bad-parameter class and the sentence
/// naming that Region, whichever operation took it and wherever in the request it sat.
///
/// The rows span what the rule generalises over: every ARN member the model declares (the
/// four resource kinds and the ARN that may name any of them), a member carrying one value,
/// a member carrying two, a LIST of them and a list nested in a configuration STRUCTURE —
/// each crossed with Regions that differ in kind: another Region of this partition, a Region
/// of another partition, the Region an unsigned caller would fall back to, and a Region
/// segment the model admits that no endpoint has.
#[tokio::test]
async fn an_arn_naming_another_region_is_refused_as_an_invalid_parameter() {
    let router = service();

    // Published Region identifiers other than the signed one, plus one legal-but-nonexistent
    // segment: the rule is "not this endpoint's Region", not "not a Region".
    let regions = [
        "eu-west-1",
        "ap-southeast-2",
        "cn-north-1",
        "us-east-1",
        "qqqqqqqqqqqq",
    ];

    for row in rows() {
        for region in regions {
            let case = format!("{}: {} in {region}", row.operation, row.case);
            let arn = datasync_arn(region, row.resource);
            let (status, parsed) = call(&router, row.operation, (row.body)(&arn)).await;
            assert_region_refusal(status, &parsed, region, &case);
        }

        // The control: the SAME request with the Region this endpoint serves is not refused
        // for its Region — it is answered by the operation, which refuses it for its state
        // or serves it.
        let case = format!("{}: {} in the endpoint's own Region", row.operation, row.case);
        let arn = datasync_arn(SIGNED_REGION, row.resource);
        let (_status, parsed) = call(&router, row.operation, (row.body)(&arn)).await;
        assert_not_a_region_refusal(&parsed, &case);
    }
}

/// RULE: the Region rule is read BEFORE the member's declared `@length` bound, so an ARN of
/// another Region earns the same Region refusal on both sides of that bound — the length of
/// the value never decides the refusal, and the whole Region segment is echoed however long
/// it is.
///
/// The rows walk each ARN kind across the published bound of its member
/// (`@length(min: 0, max: 128)`): one character under it, exactly on it, and one past it,
/// plus a Region far past it. The last row is the control for the bound itself: a member
/// whose value breaks a `@length` with no ARN in sight still earns the validation layer's own
/// constraint refusal, so the rule read first takes nothing away from the bound.
#[tokio::test]
async fn the_region_is_read_before_the_members_length_bound() {
    let router = service();

    // (the operation, the member it reads the ARN from, that ARN's resource part)
    let members: [(&str, &str, &str); 3] = [
        ("DeleteAgent", "AgentArn", AGENT),
        ("CancelTaskExecution", "TaskExecutionArn", EXECUTION),
        ("DeleteLocation", "LocationArn", LOCATION),
    ];

    for (operation, member, resource) in members {
        for total in [MAX_ARN_LENGTH - 1, MAX_ARN_LENGTH, MAX_ARN_LENGTH + 1] {
            let region = bogus_region(region_length_for(resource, total));
            let arn = datasync_arn(&region, resource);
            assert_eq!(
                arn.len(),
                total,
                "case {operation}: expected a {total}-character ARN, got {arn}"
            );
            let case = format!("{operation}: a {total}-character ARN of another Region");
            let (status, parsed) = call(&router, operation, json!({ member: &arn })).await;
            assert_region_refusal(status, &parsed, &region, &case);
            assert!(
                !parsed["message"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("length"),
                "case {case:?}: the fault is the Region, not the length, got {parsed}"
            );
        }

        // A Region segment far past the bound is still echoed whole.
        let region = bogus_region(MAX_ARN_LENGTH * 4);
        let arn = datasync_arn(&region, resource);
        let case = format!("{operation}: a Region segment of {} characters", region.len());
        let (status, parsed) = call(&router, operation, json!({ member: &arn })).await;
        assert_region_refusal(status, &parsed, &region, &case);
    }

    // The control: the declared bounds still refuse what they always did, in the validation
    // layer's own envelope. `ActivationKey` is `@length(min: 0, max: 29)`.
    let case = "an ActivationKey past its own bound";
    let (status, parsed) = call(
        &router,
        "CreateAgent",
        json!({ "ActivationKey": "A".repeat(30) }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {parsed}"
    );
    assert!(
        parsed["message"]
            .as_str()
            .unwrap_or_default()
            .contains("failed to satisfy constraint"),
        "case {case:?}: expected the validation layer's constraint clause, got {parsed}"
    );
}

/// RULE: the Region rule is read before this service resolves anything, so an ARN naming a
/// resource this endpoint really holds, with its Region replaced, is refused for that Region
/// — and the resource it named is left exactly as it was.
#[tokio::test]
async fn an_arn_of_another_region_resolves_nothing_and_changes_nothing() {
    let router = service();
    let case = "an activated agent addressed from another Region";

    let created = ok(
        &router,
        "CreateAgent",
        json!({ "ActivationKey": "AAAAA-BBBBB-CCCCC-DDDDD-EEEEE", "AgentName": "held" }),
        case,
    )
    .await;
    let held = created["AgentArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an AgentArn, got {created}"))
        .to_string();
    assert!(
        held.contains(&format!(":datasync:{SIGNED_REGION}:")),
        "case {case:?}: an agent this endpoint activated names the Region it serves, got {held}"
    );

    // The same agent, addressed through an ARN of another Region: the only difference from
    // the ARN that resolves is that one segment.
    let elsewhere = held.replacen(
        &format!(":datasync:{SIGNED_REGION}:"),
        ":datasync:eu-west-1:",
        1,
    );
    for operation in ["DescribeAgent", "UpdateAgent", "DeleteAgent"] {
        let mut body = json!({ "AgentArn": &elsewhere });
        if operation == "UpdateAgent" {
            body["Name"] = json!("renamed");
        }
        let (status, parsed) = call(&router, operation, body).await;
        assert_region_refusal(status, &parsed, "eu-west-1", &format!("{case}: {operation}"));
    }

    // Nothing the refusals touched: the agent still reads back under its own ARN, with the
    // name the activation gave it, and the delete that was refused did not happen.
    let described = ok(
        &router,
        "DescribeAgent",
        json!({ "AgentArn": &held }),
        case,
    )
    .await;
    assert_eq!(
        described["AgentArn"].as_str(),
        Some(held.as_str()),
        "case {case:?}: the agent still resolves under its own ARN, got {described}"
    );
    assert_eq!(
        described["Name"].as_str(),
        Some("held"),
        "case {case:?}: the refused rename left the stored name alone, got {described}"
    );

    // And the ARN of this endpoint's own Region still deletes it.
    ok(
        &router,
        "DeleteAgent",
        json!({ "AgentArn": &held }),
        case,
    )
    .await;
}
