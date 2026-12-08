// SPDX-License-Identifier: CC0-1.0

//! What a stack reports when Amazon AppFlow refuses the create of the FLOW one of its templates
//! declares — end to end over each service's own wire.
//!
//! **The rule under test.** The `AWS::AppFlow::Flow` provider is written against the
//! CloudFormation resource-provider plugin and raises that plugin's invalid-request exception
//! around the TYPE it manages, so the `ResourceStatusReason` of the failed resource reads
//! `Resource handler returned message: "Invalid request provided: AWS::AppFlow::Flow<the owning
//! service's own sentence> <its SDK's diagnostic of the call>" (RequestToken: <token>,
//! HandlerErrorCode: InvalidRequest)` — the type standing between the class's opener and that
//! service's message, with no separator of its own. A refusal of any OTHER class is reported as
//! that service worded it, with no invalid-request wording and no type named.
//!
//! The fixed text is `Invalid request provided: `, the type, and the SDK's own `(Service: …,
//! Status Code: …, Request ID: …) (SDK Attempt Count: …)`; the variable parts are the bucket, the
//! actions and the principal the owning service's sentence names, and the per-run request id,
//! token and attempt count — read for their FORM and never compared literally.
//!
//! The rows differ along what the rule generalises over: WHICH end of the transfer carries no
//! grant (so which sentence the owning service words), and the CLASS the refusal falls in — a
//! flow naming a connector profile the account does not hold is that service's not-found refusal
//! and is reported in its own words.
//!
//! The positive control is the same template with both grants in force: the flow reaches
//! `CREATE_COMPLETE` and Amazon AppFlow itself holds it, so these rows are refusals of what is
//! otherwise served rather than a deployment that fails for everything.
//!
//! Everything goes through the one router `harness.rs` builds: CloudFormation over its awsQuery
//! wire, Amazon AppFlow over its `restJson1` wire, Amazon S3 over its REST wire.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, failed_resource_reason, quoted_and_class,
    router, settled_stack_status, REGION,
};

/// The type under test and the two types the flow transfers between.
const FLOW: &str = "AWS::AppFlow::Flow";
const BUCKET: &str = "AWS::S3::Bucket";
const BUCKET_POLICY: &str = "AWS::S3::BucketPolicy";

/// The logical ids every template here declares.
const SOURCE_BUCKET_ID: &str = "RecordsIn";
const DESTINATION_BUCKET_ID: &str = "RecordsOut";
const SOURCE_POLICY_ID: &str = "RecordsInPolicy";
const DESTINATION_POLICY_ID: &str = "RecordsOutPolicy";
const FLOW_ID: &str = "Transfer";

/// The resource status a resource whose create failed is recorded in, and the stack statuses
/// these cases settle in.
const CREATE_FAILED: &str = "CREATE_FAILED";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The fixed text the resource-provider plugin's invalid-request exception opens with.
const INVALID_REQUEST_PROVIDED: &str = "Invalid request provided: ";

/// The `HandlerErrorCode` a refused REQUEST is classified under, and the one a resource the
/// declaration merely NAMES being absent falls in.
const HANDLER_ERROR_INVALID_REQUEST: &str = "InvalidRequest";
const HANDLER_ERROR_NOT_FOUND: &str = "NotFound";

/// The SDK's own name for Amazon AppFlow, which its diagnostic names the called service by.
const APPFLOW_SDK_NAME: &str = "Appflow";

/// The status Amazon AppFlow answers a refusal of the request with (`ValidationException`,
/// client, `httpError` 400 — `smithy_query(query="operation",operation="CreateFlow")`), and the
/// one it answers for a resource it does not hold (`ResourceNotFoundException`, 404).
const REFUSED_REQUEST_STATUS: u16 = 400;
const NOT_FOUND_STATUS: u16 = 404;

/// The service principal Amazon AppFlow reads a source bucket and writes a destination bucket
/// AS, and the actions its published policies grant on either end.
const APPFLOW_PRINCIPAL: &str = "appflow.amazonaws.com";
const SOURCE_ACTIONS: [&str; 2] = ["s3:ListBucket", "s3:GetObject"];
const DESTINATION_ACTIONS: [&str; 1] = ["s3:PutObject"];

/// The account this emulator serves, which every ARN it mints carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// Which end of the transfer a template grants Amazon AppFlow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Granted {
    /// Both grants in force — the positive control.
    BothEnds,
    /// The source bucket carries no policy at all.
    DestinationOnly,
    /// The destination bucket carries no policy at all.
    SourceOnly,
}

/// The bucket policy AppFlow asks a caller to place on a bucket it reads or writes.
fn appflow_bucket_policy(bucket_id: &str, actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowAppFlow",
            "Effect": "Allow",
            "Principal": { "Service": APPFLOW_PRINCIPAL },
            "Action": actions,
            "Resource": [
                { "Fn::GetAtt": [bucket_id, "Arn"] },
                { "Fn::Join": ["", [{ "Fn::GetAtt": [bucket_id, "Arn"] }, "/*"]] },
            ],
            "Condition": { "StringEquals": { "aws:SourceAccount": ACCOUNT } },
        }],
    })
}

/// The whole template a case deploys: the two buckets, whichever grants the case puts in force,
/// and the flow between them.
///
/// `source` is the flow's `SourceFlowConfig`, so a case can declare a source that is not an
/// Amazon S3 location at all.
fn template(
    flow_name: &str,
    source_bucket: &str,
    destination_bucket: &str,
    granted: Granted,
    source: Value,
) -> String {
    let mut resources = json!({
        SOURCE_BUCKET_ID: {
            "Type": BUCKET,
            "Properties": { "BucketName": source_bucket },
        },
        DESTINATION_BUCKET_ID: {
            "Type": BUCKET,
            "Properties": { "BucketName": destination_bucket },
        },
    });
    let declared = resources
        .as_object_mut()
        .expect("the resources are an object");
    // The flow is created after the grants it needs are in force, which is what `DependsOn`
    // states: a `Ref` to a bucket orders the flow after the BUCKET, not after its policy.
    let mut depends_on: Vec<Value> = Vec::new();
    if granted != Granted::DestinationOnly {
        declared.insert(
            SOURCE_POLICY_ID.to_string(),
            json!({
                "Type": BUCKET_POLICY,
                "Properties": {
                    "Bucket": { "Ref": SOURCE_BUCKET_ID },
                    "PolicyDocument": appflow_bucket_policy(SOURCE_BUCKET_ID, &SOURCE_ACTIONS),
                },
            }),
        );
        depends_on.push(Value::String(SOURCE_POLICY_ID.to_string()));
    }
    if granted != Granted::SourceOnly {
        declared.insert(
            DESTINATION_POLICY_ID.to_string(),
            json!({
                "Type": BUCKET_POLICY,
                "Properties": {
                    "Bucket": { "Ref": DESTINATION_BUCKET_ID },
                    "PolicyDocument": appflow_bucket_policy(
                        DESTINATION_BUCKET_ID,
                        &DESTINATION_ACTIONS,
                    ),
                },
            }),
        );
        depends_on.push(Value::String(DESTINATION_POLICY_ID.to_string()));
    }
    declared.insert(
        FLOW_ID.to_string(),
        json!({
            "Type": FLOW,
            "DependsOn": Value::Array(depends_on),
            "Properties": {
                "FlowName": flow_name,
                "TriggerConfig": { "TriggerType": "OnDemand" },
                "SourceFlowConfig": source,
                "DestinationFlowConfigList": [{
                    "ConnectorType": "S3",
                    "DestinationConnectorProperties": {
                        "S3": {
                            "BucketName": { "Ref": DESTINATION_BUCKET_ID },
                            "BucketPrefix": "output",
                            "S3OutputFormatConfig": { "FileType": "JSON" },
                        },
                    },
                }],
                "Tasks": [{
                    "TaskType": "Map_all",
                    "SourceFields": [],
                    "TaskProperties": [{ "Key": "EXCLUDE_SOURCE_FIELDS_LIST", "Value": "[]" }],
                }],
            },
        }),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
    })
    .to_string()
}

/// The flow's Amazon S3 source, under the prefix its files sit at.
fn s3_source() -> Value {
    json!({
        "ConnectorType": "S3",
        "SourceConnectorProperties": {
            "S3": {
                "BucketName": { "Ref": SOURCE_BUCKET_ID },
                "BucketPrefix": "input",
                "S3InputFormatConfig": { "S3InputFileType": "CSV" },
            },
        },
    })
}

/// Deploy `stack` and answer the status its creation settled in.
async fn deploy(case: &str, router: &MultiServiceRouter, stack: &str, template: &str) -> String {
    let (code, body) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack answered {code} with {body}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// One refused deployment: which end carries no grant, and what the owning service's sentence
/// must name.
struct RefusedRow {
    case: &'static str,
    stack: &'static str,
    flow: &'static str,
    source_bucket: &'static str,
    destination_bucket: &'static str,
    granted: Granted,
    /// The bucket the refusal is about, and the action its policy does not grant — both read out
    /// of the sentence AppFlow worded for the request.
    ungranted_bucket: &'static str,
    missing_action: &'static str,
}

/// Every refusal of the REQUEST Amazon AppFlow answers the flow provider is reported as the
/// plugin's invalid-request exception, with the TYPE the provider manages inside the message.
#[tokio::test]
async fn a_refused_appflow_flow_reports_the_providers_invalid_request_exception() {
    let rows = [
        RefusedRow {
            case: "the source bucket carries no policy",
            stack: "appflow-reason-source",
            flow: "appflow-reason-source",
            source_bucket: "appflow-reason-source-in",
            destination_bucket: "appflow-reason-source-out",
            granted: Granted::DestinationOnly,
            ungranted_bucket: "appflow-reason-source-in",
            missing_action: "s3:getobject",
        },
        RefusedRow {
            case: "the destination bucket carries no policy",
            stack: "appflow-reason-destination",
            flow: "appflow-reason-destination",
            source_bucket: "appflow-reason-destination-in",
            destination_bucket: "appflow-reason-destination-out",
            granted: Granted::SourceOnly,
            ungranted_bucket: "appflow-reason-destination-out",
            missing_action: "s3:putobject",
        },
    ];
    let router = router();
    for row in rows {
        let case = row.case;
        let settled = Box::pin(deploy(
            case,
            &router,
            row.stack,
            &template(
                row.flow,
                row.source_bucket,
                row.destination_bucket,
                row.granted,
                s3_source(),
            ),
        ))
        .await;
        assert_eq!(
            settled, ROLLBACK_COMPLETE,
            "case {case:?}: the refused create must roll the stack back, got {settled:?}"
        );

        let reason =
            failed_resource_reason(case, &router, REGION, row.stack, FLOW_ID, CREATE_FAILED).await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, HANDLER_ERROR_INVALID_REQUEST,
            "case {case:?}: a refused request must be classified as one, got {reason:?}"
        );
        let opens = format!("{INVALID_REQUEST_PROVIDED}{FLOW}");
        let sentence = quoted.strip_prefix(&opens).unwrap_or_else(|| {
            panic!("case {case:?}: expected the reason to open with {opens:?}, got {quoted:?}")
        });
        // The owning service's own sentence follows the type immediately: no separator stands
        // between the two.
        assert!(
            sentence.starts_with("Create Flow request failed: ["),
            "case {case:?}: expected the service's own sentence right after the type, got \
             {sentence:?}"
        );
        for expected in [
            row.ungranted_bucket,
            row.missing_action,
            APPFLOW_PRINCIPAL,
            "is missing the following permitted actions",
        ] {
            assert!(
                sentence.contains(expected),
                "case {case:?}: expected the owning service's refusal to name {expected:?}, got \
                 {sentence:?}"
            );
        }
        // Then the diagnostic the SDK appends: the service as its SDK names it, the status it
        // answered, the id of the call and how many attempts were made — each read for its FORM.
        assert_sdk_diagnostic_with_attempts(case, sentence, APPFLOW_SDK_NAME, REFUSED_REQUEST_STATUS);
    }
}

/// A refusal of ANOTHER class is reported as Amazon AppFlow worded it: a flow whose source names
/// a connector profile the account does not hold carries that service's not-found sentence with
/// no invalid-request wording and no type named.
#[tokio::test]
async fn an_appflow_refusal_outside_the_request_class_is_reported_in_that_services_own_words() {
    let case = "the source names a connector profile nothing created";
    let router = router();
    let missing = "appflow-reason-no-such-profile";
    let settled = Box::pin(deploy(
        case,
        &router,
        "appflow-reason-absent-profile",
        &template(
            "appflow-reason-absent-profile",
            "appflow-reason-absent-profile-in",
            "appflow-reason-absent-profile-out",
            Granted::BothEnds,
            json!({
                "ConnectorType": "Salesforce",
                "ConnectorProfileName": missing,
                "SourceConnectorProperties": { "Salesforce": { "Object": "Account" } },
            }),
        ),
    ))
    .await;
    assert_eq!(
        settled, ROLLBACK_COMPLETE,
        "case {case:?}: the refused create must roll the stack back, got {settled:?}"
    );
    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        "appflow-reason-absent-profile",
        FLOW_ID,
        CREATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert_eq!(
        class, HANDLER_ERROR_NOT_FOUND,
        "case {case:?}: a resource the declaration names being absent must be classified as \
         not found, got {reason:?}"
    );
    assert!(
        !quoted.contains(INVALID_REQUEST_PROVIDED),
        "case {case:?}: a refusal outside the request class carries no invalid-request wording, \
         got {quoted:?}"
    );
    assert!(
        !quoted.contains(FLOW),
        "case {case:?}: a refusal outside the request class names no declared type, got \
         {quoted:?}"
    );
    assert!(
        quoted.contains(missing),
        "case {case:?}: expected the owning service's sentence to name the profile, got \
         {quoted:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, APPFLOW_SDK_NAME, NOT_FOUND_STATUS);
}

/// The positive control: the same template with BOTH grants in force creates the flow, so the
/// rows above are refusals of what is otherwise served.
#[tokio::test]
async fn a_granted_appflow_flow_is_created() {
    let case = "both ends granted";
    let router = router();
    let flow = "appflow-reason-granted";
    let settled = Box::pin(deploy(
        case,
        &router,
        "appflow-reason-granted",
        &template(
            flow,
            "appflow-reason-granted-in",
            "appflow-reason-granted-out",
            Granted::BothEnds,
            s3_source(),
        ),
    ))
    .await;
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: a granted flow must be created, got {settled:?}"
    );
    // And Amazon AppFlow itself holds it, which is what says the deployment created something.
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://appflow.{REGION}.amazonaws.com/describe-flow"))
        .header("host", format!("appflow.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/appflow/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(json!({ "flowName": flow }).to_string()))
        .expect("a well-formed request");
    let described = router.dispatch(request).await;
    assert_eq!(
        described.status().as_u16(),
        200,
        "case {case:?}: expected AppFlow to hold the flow {flow}, got {}",
        String::from_utf8_lossy(described.body())
    );
}
