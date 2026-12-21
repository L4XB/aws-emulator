// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::HealthImaging::Datastore` deploys: the data
//! store is created in AWS HealthImaging's own control plane, the stack publishes the identifier
//! that service minted and the values it reports for the store, the tags the stack propagates
//! are the ones that service's own tag read answers, and deleting the stack takes the store
//! away again.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and a client's own read of that service resolves
//! it.** Two crates have to agree for that to hold (CloudFormation submits the template and
//! makes the calls, AWS HealthImaging serves them), so the suite lives here: a crate-local test
//! can only ever see one side of it. The
//! `Template format error: Unrecognized resource types` a type CloudFormation does not know is
//! refused with must never be the answer for this type, which every row checks.
//!
//! The rows differ along what the rule generalises over: which published return value each
//! output reads (`Ref`, `Fn::GetAtt DatastoreId`, `DatastoreArn`, `DatastoreStatus`, `CreatedAt`
//! and `UpdatedAt`), whether the declaration carries the type's own `Tags`, the shape the
//! declared name takes (a plain name, one over the whole alphabet the type's schema admits), and
//! the template spelling (JSON with long-form intrinsics, YAML with the short-form tags).
//!
//! Every wait here is a poll for the CONDITION under a generous deadline: nothing sleeps for a
//! fixed time and nothing asserts how long a step took.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{
    authorization, block_of, form_encode, members_of, opt_element, outputs_of, query,
};

/// The region every request here is signed for, and so the region the stacks belong to.
const REGION: &str = "us-east-1";

/// CloudFormation's own wire identity: the signing name its calls are scoped for and the API
/// version its awsQuery bodies carry.
const CLOUDFORMATION: &str = "cloudformation";
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// AWS HealthImaging's signing name, which routes a `restJson1` call to it.
const MEDICAL_IMAGING: &str = "medical-imaging";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The error code and the sentence AWS HealthImaging answers a read of a data store it does not
/// hold with — that service's own fixed text, stated here rather than imported from the crate
/// under test, so a wrong constant in the implementation cannot make this suite pass.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const DATASTORE_NOT_FOUND: &str = "Datastore resource is not found.";

/// The `DatastoreStatus` a data store serves in, which is the status a stack's own create waits
/// the store out into.
const ACTIVE: &str = "ACTIVE";

/// How long a poll keeps looking before it gives up. Generous on purpose: the spans a stack and
/// a data store each owe the clock are short, the wait is on the CONDITION rather than on a
/// duration, and this deadline is only here so a failure is a failure rather than a hang.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks: short enough that a settled condition is seen
/// promptly, long enough not to spin.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `StackStatus` values a stack operation is still in flight in, which is what a poll waits
/// out.
const IN_FLIGHT: &[&str] = &[
    "CREATE_IN_PROGRESS",
    "DELETE_IN_PROGRESS",
    "ROLLBACK_IN_PROGRESS",
    "UPDATE_IN_PROGRESS",
    "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS",
    "UPDATE_ROLLBACK_IN_PROGRESS",
    "UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS",
];

/// The stack-level tag key every row carries, which CloudFormation propagates to the data store
/// it creates.
const STACK_TAG_KEY: &str = "xsvc-health-imaging";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_medicalimaging_ahigatewayservice::EmulatedService::new(engine),
    );
    router
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        CLOUDFORMATION,
        REGION,
        CLOUDFORMATION_VERSION,
        action,
        members,
    )
    .await
}

/// Call one AWS HealthImaging operation over its `restJson1` wire, on the URI its own `@http`
/// binding declares. Answered with the HTTP status, the parsed document and the wire error code
/// a refusal carried.
async fn imaging(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
) -> (u16, Value, String) {
    let host = format!("{MEDICAL_IMAGING}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header("authorization", authorization(MEDICAL_IMAGING, REGION))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    let raw = if header_code.is_empty() {
        body["__type"].as_str().unwrap_or_default().to_string()
    } else {
        header_code
    };
    let code = raw
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string();
    (status, body, code)
}

/// That service's own report of one data store, or `None` where it answers for no such id — with
/// the refusal it answered instead, so a row can assert on the code and the sentence.
async fn described_datastore(
    router: &MultiServiceRouter,
    datastore_id: &str,
) -> Result<Value, (u16, String, String)> {
    let (status, body, code) = imaging(
        router,
        "GET",
        &format!("/datastore/{}", form_encode(datastore_id)),
    )
    .await;
    if status == 200 {
        return Ok(body["datastoreProperties"].clone());
    }
    Err((
        status,
        code,
        body["message"].as_str().unwrap_or_default().to_string(),
    ))
}

/// The tags that service records for one resource, as the key-to-value map its own
/// `ListTagsForResource` answers.
async fn resource_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> BTreeMap<String, String> {
    // `ListTagsForResource` binds the ARN as a NON-greedy `@httpLabel`, so it is one path
    // segment: its own `:` and `/` are escaped ([`form_encode`]) rather than left to add URI
    // structure of their own.
    let (status, body, code) = imaging(router, "GET", &format!("/tags/{}", form_encode(arn))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource must answer 200 for the ARN the stack published, got \
         {status} {code} {body}"
    );
    body["tags"]
        .as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create a stack, poll it to a status no operation is still in flight in, and answer the
/// `DescribeStacks` body that reported it.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", template),
            ("Tags.member.1.Key", STACK_TAG_KEY),
            ("Tags.member.1.Value", stack_name),
        ],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the type to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — an AWS::HealthImaging::Datastore is \
         a type a template may declare — got {status} with body {body}"
    );
    settled_stack(router, case, stack_name).await
}

/// Poll `DescribeStacks` until the stack reports a status no operation is still in flight in,
/// and answer the body that reported it.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if !IN_FLIGHT.contains(&reported.as_str()) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never settled; it still reports {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Delete a stack and poll until CloudFormation no longer reports it as an operation in flight:
/// the deletion is finished when the stack reports `DELETE_COMPLETE` or the service no longer
/// resolves it at all.
async fn delete_and_settle(router: &MultiServiceRouter, case: &str, stack_name: &str) {
    let (status, body) = cloudformation(router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if status != 200 || !IN_FLIGHT.contains(&reported.as_str()) {
            assert!(
                status != 200 || reported == "DELETE_COMPLETE",
                "case {case:?}: expected the stack's deletion to complete, got {reported:?} \
                 ({body})"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack's deletion never finished; it still reports {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One output of a settled stack, by its key.
fn output(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
}

/// The keys of the declared outputs a `DescribeStacks` answer reports with NO `OutputValue`
/// member at all — a published return value nothing resolved, which is what a client reading
/// the outputs as a map breaks on.
fn outputs_with_no_value(body: &str) -> Vec<String> {
    let outputs = block_of(body, "Outputs").unwrap_or_default();
    members_of(outputs)
        .into_iter()
        .filter(|member| opt_element(member, "OutputValue").is_none())
        .map(|member| opt_element(member, "OutputKey").unwrap_or_default())
        .collect()
}

/// Whether `id` has the form every identifier AWS HealthImaging mints for a data store carries
/// (`DatastoreId`: `^[0-9a-z]{32}$`).
fn is_a_datastore_id(id: &str) -> bool {
    id.len() == 32
        && id
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

/// Whether `rendered` is an instant rendered as the date-time text a CloudFormation attribute
/// carries, rather than the number the wire carried it as.
fn is_a_rendered_instant(rendered: &str) -> bool {
    rendered.contains('T') && rendered.ends_with('Z') && rendered.len() >= "2026-01-01T00:00:00Z".len()
}

/// What one row expects of the data store its stack declares.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The output key whose value is the id that service minted.
    id_output: &'static str,
    /// The output key whose value is the ARN built around that id.
    arn_output: &'static str,
    /// The output keys whose values are the status it reports the store in and the two instants
    /// of its clock, where the row reads them.
    status_output: Option<&'static str>,
    instant_outputs: Option<(&'static str, &'static str)>,
    /// The name the declaration asked for, which the described store must carry.
    declared_name: &'static str,
    /// The tag the declaration's own `Tags` asks for, where it carries one.
    declared_tag: Option<(&'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own stack: a named store with the id and the ARN read back, in JSON with
        // the long-form intrinsics.
        Row {
            case: "a named data store with its id and ARN read back, JSON spelling",
            stack_name: "health-imaging-datastore-round-trip",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {"Store": {
                    "Type": "AWS::HealthImaging::Datastore",
                    "Properties": {"DatastoreName": "xsvc-imaging-round-trip"},
                }},
                "Outputs": {
                    "Id": {"Value": {"Ref": "Store"}},
                    "Arn": {"Value": {"Fn::GetAtt": ["Store", "DatastoreArn"]}},
                },
            })
            .to_string(),
            id_output: "Id",
            arn_output: "Arn",
            status_output: None,
            instant_outputs: None,
            declared_name: "xsvc-imaging-round-trip",
            declared_tag: None,
        },
        // The type's own `Tags` beside the stack's, with EVERY published return value read
        // back — the id through `Fn::GetAtt` rather than through `Ref`.
        Row {
            case: "a tagged data store with every published return value read back",
            stack_name: "health-imaging-datastore-tagged",
            template: json!({
                "Resources": {"Store": {
                    "Type": "AWS::HealthImaging::Datastore",
                    "Properties": {
                        "DatastoreName": "xsvc-imaging-tagged",
                        "Tags": [{"Key": "team", "Value": "imaging"}],
                    },
                }},
                "Outputs": {
                    "DatastoreId": {"Value": {"Fn::GetAtt": ["Store", "DatastoreId"]}},
                    "DatastoreArn": {"Value": {"Fn::GetAtt": ["Store", "DatastoreArn"]}},
                    "DatastoreStatus": {
                        "Value": {"Fn::GetAtt": ["Store", "DatastoreStatus"]},
                    },
                    "CreatedAt": {"Value": {"Fn::GetAtt": ["Store", "CreatedAt"]}},
                    "UpdatedAt": {"Value": {"Fn::GetAtt": ["Store", "UpdatedAt"]}},
                },
            })
            .to_string(),
            id_output: "DatastoreId",
            arn_output: "DatastoreArn",
            status_output: Some("DatastoreStatus"),
            instant_outputs: Some(("CreatedAt", "UpdatedAt")),
            declared_name: "xsvc-imaging-tagged",
            declared_tag: Some(("team", "imaging")),
        },
        // The YAML spelling with the short-form tags, and a name over the whole alphabet the
        // type's schema admits.
        Row {
            case: "the YAML spelling with a name over the whole admitted alphabet",
            stack_name: "health-imaging-datastore-yaml",
            template: "\
Resources:
  Store:
    Type: AWS::HealthImaging::Datastore
    Properties:
      DatastoreName: Imaging.Store_2026/Ward#7-a
Outputs:
  Id:
    Value: !Ref Store
  Arn:
    Value: !GetAtt Store.DatastoreArn
  Status:
    Value: !GetAtt Store.DatastoreStatus
"
            .to_string(),
            id_output: "Id",
            arn_output: "Arn",
            status_output: Some("Status"),
            instant_outputs: None,
            declared_name: "Imaging.Store_2026/Ward#7-a",
            declared_tag: None,
        },
    ]
}

/// Every row: the stack deploys, the data store is AWS HealthImaging's own, the stack's outputs
/// are exactly what that service reports for it, the tags the stack propagated are the ones its
/// tag read answers, and deleting the stack takes the store away — after which that service's
/// own read of the published id answers its modelled 404.
#[tokio::test]
async fn a_deployed_stack_publishes_the_health_imaging_datastore_that_service_minted() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {body}"
        );
        let unresolved = outputs_with_no_value(&body);
        assert!(
            unresolved.is_empty(),
            "case {case:?}: every declared output of a deployed stack must carry a value, these \
             carry none: {unresolved:?} ({body})"
        );

        let datastore_id = output(case, &body, row.id_output);
        assert!(
            is_a_datastore_id(&datastore_id),
            "case {case:?}: expected the published id to be one AWS HealthImaging mints, got \
             {datastore_id:?}"
        );

        // The identifier the stack published is one the OWNING service resolves, and the store
        // it resolves to is the one the template declared.
        let reported = described_datastore(&router, &datastore_id)
            .await
            .unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: expected AWS HealthImaging to report the published id \
                     {datastore_id:?}, it answered {refusal:?}"
                )
            });
        assert_eq!(
            reported["datastoreStatus"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the store to be serving once the stack completed, got \
             {reported}"
        );
        assert_eq!(
            reported["datastoreName"].as_str(),
            Some(row.declared_name),
            "case {case:?}: expected the declared name, got {reported}"
        );

        // Each published return value is the value that service reports, not one recomputed
        // here.
        let published_arn = output(case, &body, row.arn_output);
        assert_eq!(
            reported["datastoreArn"].as_str(),
            Some(published_arn.as_str()),
            "case {case:?}: expected the published ARN to be the one AWS HealthImaging reports, \
             got {published_arn:?} against {reported}"
        );
        assert!(
            published_arn.ends_with(&format!(":datastore/{datastore_id}")),
            "case {case:?}: expected the ARN to name the published id, got {published_arn:?}"
        );
        if let Some(key) = row.status_output {
            let published = output(case, &body, key);
            assert_eq!(
                published, ACTIVE,
                "case {case:?}: expected the published status to be the one the store reached, \
                 got {published:?}"
            );
        }
        if let Some((created, updated)) = row.instant_outputs {
            for key in [created, updated] {
                let published = output(case, &body, key);
                assert!(
                    is_a_rendered_instant(&published),
                    "case {case:?}: expected {key} to publish the instant that service recorded \
                     as date-time text, got {published:?}"
                );
            }
        }

        // The store is one of the account's, which that service's own listing reports under the
        // declared name.
        let (status, listed, code) = imaging(&router, "GET", "/datastore").await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDatastores must answer 200, got {status} {code} {listed}"
        );
        let listed_name = listed["datastoreSummaries"]
            .as_array()
            .and_then(|summaries| {
                summaries
                    .iter()
                    .find(|summary| summary["datastoreId"].as_str() == Some(&datastore_id))
            })
            .and_then(|summary| summary["datastoreName"].as_str())
            .map(str::to_string);
        assert_eq!(
            listed_name.as_deref(),
            Some(row.declared_name),
            "case {case:?}: expected the listing to carry the published id {datastore_id:?} under \
             its declared name, got {listed}"
        );

        // The tags the stack propagated are the ones that service's own tag read answers, and
        // none of them is in the namespace it reserves.
        let tags = resource_tags(&router, case, &published_arn).await;
        assert_eq!(
            tags.get(STACK_TAG_KEY).map(String::as_str),
            Some(row.stack_name),
            "case {case:?}: expected the stack-level tag to reach the store, got {tags:?}"
        );
        if let Some((key, value)) = row.declared_tag {
            assert_eq!(
                tags.get(key).map(String::as_str),
                Some(value),
                "case {case:?}: expected the declaration's own tag to reach the store, got \
                 {tags:?}"
            );
        }
        let reserved: Vec<&String> = tags
            .keys()
            .filter(|key| key.to_ascii_lowercase().starts_with("aws:"))
            .collect();
        assert!(
            reserved.is_empty(),
            "case {case:?}: AWS HealthImaging refuses a tag key in the reserved namespace, so \
             none may reach the store, got {reserved:?}"
        );

        // Deleting the stack takes the store away in AWS HealthImaging itself: its own read of
        // the published id then answers that service's modelled 404.
        delete_and_settle(&router, case, row.stack_name).await;
        match described_datastore(&router, &datastore_id).await {
            Ok(still_there) => panic!(
                "case {case:?}: expected the stack's deletion to remove the store, AWS \
                 HealthImaging still reports {still_there}"
            ),
            Err((status, code, message)) => {
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (404, RESOURCE_NOT_FOUND, DATASTORE_NOT_FOUND),
                    "case {case:?}: expected the modelled not-found refusal for the removed \
                     store, got {status} {code} {message:?}"
                );
            }
        }
    }
}
