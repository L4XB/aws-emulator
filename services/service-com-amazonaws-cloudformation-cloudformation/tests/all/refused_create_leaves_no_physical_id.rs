// SPDX-License-Identifier: CC0-1.0

//! What a stack reports as the `PhysicalResourceId` of a resource whose create NEVER PRODUCED
//! a physical instance, end to end over the awsQuery wire.
//!
//! RULE under test: **`PhysicalResourceId` is "the name or unique identifier that corresponds
//! to a physical instance ID of the resource", so a resource whose create did not happen — one
//! the owning service refused — has none, and every read of that record reports the member
//! ABSENT; a resource the create really MADE keeps the identifier it was created under, even
//! after the rollback has deleted it.** The member is optional on all three readers
//! (`StackResourceSummary$PhysicalResourceId`, `StackResource$PhysicalResourceId` and
//! `StackResourceDetail$PhysicalResourceId` are not `@required`, while `LogicalResourceId`,
//! `ResourceType` and `ResourceStatus` are —
//! `smithy_query(query="shape", shape="StackResourceSummary,StackResource,StackResourceDetail")`),
//! and the identifier the naming rules compute before a create is only the stand-in a
//! reference is resolved against until that create answers.
//!
//! Why it matters: a client that reconciles CloudFormation's records against reality — drift
//! detection, importers, garbage collection — reads a present `PhysicalResourceId` as proof
//! that the resource exists, and would describe, tag, import or DELETE an identifier nothing
//! ever minted. It is also the only thing that tells a refused create apart from a
//! created-then-rolled-back resource: both rest at `DELETE_COMPLETE`.
//!
//! The rows differ along what the rule generalises over: WHY the create produced nothing (a
//! character set the owning service refuses, a name shorter than that service's modelled
//! minimum, an owning service that answers nothing at all), WHAT FORM the computed stand-in
//! has for the type (an ARN built around the declared name, the declared name itself), and
//! whether the stack had already created something else before the failure.
//!
//! Every row drives the real request path (form-encoded body in, XML envelope out) and reads
//! the record back through all three readers plus the stack's own event stream.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, xml_blocks, xml_text, xml_texts, REGION,
};
use crate::stack_resources::{element, wire_resources};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The type whose identity is an ARN CloudFormation builds around the declared name — the
/// computed stand-in this suite's refused creates would otherwise be reported under.
const TABLE_BUCKET: &str = "AWS::S3Tables::TableBucket";

/// A type whose identity IS the name its declaration states, and whose owning service this
/// crate's harness does not mount — the shape of "the call did not happen" for it
/// (`unprovisioned_resources.rs` pins that).
const DELIVERY_STREAM: &str = "AWS::KinesisFirehose::DeliveryStream";

/// A type Amazon S3 really creates through the harness's own S3 service, whose identity is the
/// bucket name its declaration states.
const BUCKET: &str = "AWS::S3::Bucket";

/// What one logical resource of a row must report for its `PhysicalResourceId`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reported {
    /// No instance was ever made for it, so no reader reports the member at all.
    Nothing,
    /// The identifier the resource was really created under, which it keeps through the
    /// rollback that deleted it.
    Identifier(&'static str),
}

/// One row: a stack whose create cannot complete, and what each of its resources must report.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// `(logical id, what that resource reports)`.
    expected: &'static [(&'static str, Reported)],
}

/// A table bucket declaration under the logical id `Tables`, asking for `name`.
fn table_bucket_template(name: &str) -> String {
    json!({
        "Resources": {
            "Tables": {
                "Type": TABLE_BUCKET,
                "Properties": {"TableBucketName": name},
            }
        }
    })
    .to_string()
}

/// The class the rule covers: a create that produced no instance, however it got there and
/// whatever form the stand-in for its type has.
fn refused_rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape: a name outside the character set S3 Tables accepts
            // (`TableBucketName` is `@pattern(^[0-9a-z-]*$)`), so that service refuses the
            // create and the ARN built around the name names nothing.
            case: "a table bucket name whose characters the owning service refuses",
            stack: "no-physical-id-charset",
            template: table_bucket_template("Upper_Case_Tab"),
            expected: &[("Tables", Reported::Nothing)],
        },
        Row {
            // The same type, refused for another reason: a name shorter than the minimum its
            // owning service's model states (`@length(min: 3, max: 63)`).
            case: "a table bucket name shorter than the owning service's minimum",
            stack: "no-physical-id-too-short",
            template: table_bucket_template("ab"),
            expected: &[("Tables", Reported::Nothing)],
        },
        Row {
            // A type whose stand-in is the declared NAME rather than an ARN, whose owning
            // service answers nothing: the create did not happen either way.
            case: "a type whose owning service answers nothing",
            stack: "no-physical-id-unanswered",
            template: json!({
                "Resources": {
                    "Stream": {
                        "Type": DELIVERY_STREAM,
                        "Properties": {
                            "DeliveryStreamName": "no-physical-id-stream",
                            "ExtendedS3DestinationConfiguration": {
                                "BucketARN": "arn:aws:s3:::a-bucket",
                                "RoleARN": "arn:aws:iam::000000000000:role/a-role"
                            }
                        },
                    }
                }
            })
            .to_string(),
            expected: &[("Stream", Reported::Nothing)],
        },
    ]
}

/// The complement: a resource the create REALLY made, beside one whose create was refused. The
/// made one keeps the identifier it was created under; the refused one still reports none.
fn made_and_refused_row() -> Row {
    Row {
        case: "a resource the create made before the one that was refused",
        stack: "no-physical-id-after-made",
        template: json!({
            "Resources": {
                "ABucket": {
                    "Type": BUCKET,
                    "Properties": {"BucketName": "no-physical-id-made-bucket"},
                },
                "ZTables": {
                    "Type": TABLE_BUCKET,
                    // Declared BEHIND the bucket, so the refusal comes after a resource the
                    // create really made.
                    "DependsOn": "ABucket",
                    "Properties": {"TableBucketName": "Upper_Case_Tab"},
                }
            }
        })
        .to_string(),
        expected: &[
            ("ABucket", Reported::Identifier("no-physical-id-made-bucket")),
            ("ZTables", Reported::Nothing),
        ],
    }
}

/// Deploy one row and hold its create to rolling back, so every assertion below is made
/// against a stack that has SETTLED.
async fn rolled_back(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let (code, created) = create_stack(router, row.stack, &row.template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = crate::harness::settled_stack(case, router, REGION, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::ROLLBACK_COMPLETE),
        "case {case:?}: expected the refused create to roll back, got {described}"
    );
}

/// Every `(logical id, PhysicalResourceId)` pair `ListStackResources` reports for one stack,
/// drained through its `NextToken` — `None` where the summary carries no such member at all,
/// which is what the rule is about.
async fn listed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, Option<String>)> {
    let mut rows = Vec::new();
    let mut next_token: Option<String> = None;
    // Bounded, so a token the service failed to retire cannot loop forever.
    for _ in 0..16 {
        let mut members = vec![member("StackName", stack)];
        if let Some(token) = &next_token {
            members.push(member("NextToken", token));
        }
        let (code, body) = call(router, "ListStackResources", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: ListStackResources({stack}) must answer 200, got {code} {body}"
        );
        for summary in xml_blocks(&body, "member") {
            rows.push((
                element(&summary, "LogicalResourceId").unwrap_or_default(),
                element(&summary, "PhysicalResourceId"),
            ));
        }
        next_token = xml_text(&body, "NextToken");
        if next_token.is_none() {
            break;
        }
    }
    rows
}

/// The same pairs as `DescribeStackResources` reports them.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, Option<String>)> {
    let (code, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources({stack}) must answer 200, got {code} {body}"
    );
    wire_resources(&body)
        .iter()
        .map(|resource| {
            (
                resource.logical_id.clone().unwrap_or_default(),
                resource.physical_id.clone(),
            )
        })
        .collect()
}

/// The `PhysicalResourceId` the SINGULAR read reports for one resource, and the body it
/// answered with.
async fn detail(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> (Option<String>, String) {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({stack}, {logical_id}) must answer 200, got \
         {code} {body}"
    );
    (xml_text(&body, "PhysicalResourceId"), body)
}

/// What one reader reported for `logical_id`, as the pair list above carries it.
fn reported_for<'a>(
    case: &str,
    reader: &'a str,
    rows: &'a [(String, Option<String>)],
    logical_id: &str,
) -> &'a Option<String> {
    rows.iter()
        .find(|(reported, _)| reported == logical_id)
        .map(|(_, physical_id)| physical_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} must report a row for {logical_id}, got {rows:?}")
        })
}

/// Hold one reader's answer for one resource to what the row expects of it.
fn assert_reports(
    case: &str,
    reader: &str,
    logical_id: &str,
    expected: &Reported,
    actual: &Option<String>,
) {
    match expected {
        Reported::Nothing => assert_eq!(
            actual, &None,
            "case {case:?}: nothing was created for {logical_id}, so {reader} must report no \
             PhysicalResourceId at all, got {actual:?}"
        ),
        Reported::Identifier(identifier) => assert_eq!(
            actual.as_deref(),
            Some(*identifier),
            "case {case:?}: {logical_id} was created as {identifier:?}, so {reader} must keep \
             reporting it, got {actual:?}"
        ),
    }
}

/// Every `PhysicalResourceId` the stack's event stream carries for one logical resource.
///
/// The event that OPENS a create names no instance — there is none yet — so the empty value is
/// one an event may report; what no event of a resource nothing created may carry is a
/// NON-EMPTY identifier.
async fn event_identifiers(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| element(event, "LogicalResourceId").as_deref() == Some(logical_id))
        .filter_map(|event| element(event, "PhysicalResourceId"))
        .collect()
}

/// Assert one settled row through every reader of the record.
async fn assert_row(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let listed = listed(router, case, row.stack).await;
    let described = described(router, case, row.stack).await;
    for (logical_id, expected) in row.expected {
        assert_reports(
            case,
            "ListStackResources",
            logical_id,
            expected,
            reported_for(case, "ListStackResources", &listed, logical_id),
        );
        assert_reports(
            case,
            "DescribeStackResources",
            logical_id,
            expected,
            reported_for(case, "DescribeStackResources", &described, logical_id),
        );
        let (reported, body) = detail(router, case, row.stack, logical_id).await;
        assert_reports(case, "DescribeStackResource", logical_id, expected, &reported);
        // Whatever it reports as the identifier, every reader agrees the record rests at the
        // terminal status the rollback disposed of it at — which is why the identifier is the
        // only thing that tells a refused create from a created-then-deleted resource.
        assert_eq!(
            xml_text(&body, "ResourceStatus").as_deref(),
            Some(resource_status::DELETE_COMPLETE),
            "case {case:?}: expected {logical_id} to rest at DELETE_COMPLETE, got {body}"
        );
        if expected == &Reported::Nothing {
            let identifiers = event_identifiers(router, case, row.stack, logical_id).await;
            assert!(
                identifiers.iter().all(String::is_empty),
                "case {case:?}: no event of {logical_id} may name an instance nothing \
                 created, got {identifiers:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_refused_create_reports_no_physical_resource_id() {
    for row in refused_rows() {
        let router = router();
        rolled_back(&router, &row).await;
        assert_row(&router, &row).await;
    }
}

#[tokio::test]
async fn a_resource_the_create_made_keeps_its_identifier_through_the_rollback() {
    let row = made_and_refused_row();
    let router = router();
    rolled_back(&router, &row).await;
    assert_row(&router, &row).await;

    // ...and the identifier the made resource keeps is the one its own CREATE really
    // published, which is what says the surviving value is a record of something that
    // existed rather than one computed for a record.
    let (code, body) = call(
        &router,
        "DescribeStackEvents",
        &[member("StackName", row.stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {:?}: DescribeStackEvents must answer 200, got {code} {body}",
        row.case
    );
    let created = xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            element(event, "LogicalResourceId").as_deref() == Some("ABucket")
                && element(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_COMPLETE)
        })
        .filter_map(|event| element(event, "PhysicalResourceId"))
        .collect::<Vec<String>>();
    assert_eq!(
        created,
        vec!["no-physical-id-made-bucket".to_string()],
        "case {:?}: expected the bucket's own CREATE_COMPLETE to name the instance it \
         created, got {created:?} in {body}",
        row.case
    );
    // Nothing in the answer carries the name the refused table bucket asked for: the stand-in
    // is gone from the record, not merely hidden by one reader.
    let listed = listed(&router, row.case, row.stack).await;
    assert!(
        xml_texts(&body, "PhysicalResourceId")
            .iter()
            .chain(listed.iter().filter_map(|(_, id)| id.as_ref()))
            .all(|reported| !reported.contains("Upper_Case_Tab")),
        "case {:?}: no record may carry an identifier built from the refused name, got \
         {listed:?} and {body}",
        row.case
    );
}
