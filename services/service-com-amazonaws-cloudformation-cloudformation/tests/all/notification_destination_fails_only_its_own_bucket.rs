// SPDX-License-Identifier: CC0-1.0

//! WHICH resource of a stack fails when the service that owns it refuses the provider's call,
//! read over an `AWS::S3::Bucket` whose declared `NotificationConfiguration` names an Amazon SQS
//! destination Amazon S3 will not accept.
//!
//! RULE: CloudFormation provisions each declared resource by calling the service that owns it in
//! the stack's OWN Region — addressed to, and signed for, that Region — and records the outcome
//! of each resource separately, so a resource whose owning service refused ITS call is the one
//! that fails: exactly one `CREATE_FAILED` event under that logical id, carrying the message the
//! owning service worded, while every sibling already provisioned keeps its own `CREATE_COMPLETE`
//! event, and the stack then rolls back. For this type the declared `NotificationConfiguration`
//! is applied by a `PutBucketNotificationConfiguration`, which Amazon S3 "first verifies that any
//! Amazon SNS or Amazon SQS destination exists, and that the bucket owner has permission to
//! publish to it" before recording anything (that operation's own documentation) and refuses
//! whole — "Unable to validate the following destination configurations" — when a named
//! destination does not exist or grants Amazon S3 no publish. A sibling bucket that declares no
//! configuration is created by a call nothing is wrong with, and a destination that exists AND
//! grants the publish leaves the whole stack `CREATE_COMPLETE`.
//!
//! The rows differ along what the rule generalises over: WHY the destination does not validate
//! (no such queue; a queue granting Amazon S3 nothing; a queue that exists and grants the
//! publish, which is the row where nothing fails) and the Region the whole estate is deployed and
//! driven in, since a provider that addressed one fixed Region's endpoint while signing for the
//! stack's own would have Amazon S3 refuse the FIRST bucket's `CreateBucket` for its
//! authorization header — and then the failure recorded is of a resource the client never asked
//! about, and the notification bucket is never reached at all.
//!
//! Nothing here waits on the wall clock: a stack's terminal status and a resource's event are
//! reached by LOOKING AGAIN until they hold, under the shared deadlines of
//! [`crate::harness`], which are safety nets rather than measurements.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, settled_stack_status, stack_event_reasons, xml_blocks, xml_text, xml_unescape,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::stack_resource_provisioning::s3_in;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The two buckets every row declares: the one that carries no configuration at all, and the one
/// whose `NotificationConfiguration` names the row's destination.
const PLAIN_LOGICAL_ID: &str = "BucketA";
const NOTIFYING_LOGICAL_ID: &str = "BucketB";

/// The `ResourceStatus` values a resource of these stacks records.
const RESOURCE_CREATED: &str = "CREATE_COMPLETE";
const RESOURCE_FAILED: &str = "CREATE_FAILED";

/// The event class the declared configuration subscribes to, and the action a queue's policy has
/// to allow the Amazon S3 service principal for a destination to validate.
const SUBSCRIBED_EVENT: &str = "s3:ObjectCreated:*";
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The sentence Amazon S3 refuses a configuration naming a destination it could not validate
/// with — fixed text, the destinations that failed travelling in the numbered arguments beside
/// it.
const UNABLE_TO_VALIDATE: &str = "Unable to validate the following destination configurations";

/// What a row does to the queue it points the notification bucket at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    /// A queue ARN of the account and Region that addresses no queue at all.
    NoSuchQueue,
    /// A queue that exists and whose policy grants Amazon S3 nothing.
    WithoutTheGrant,
    /// A queue that exists and whose policy grants Amazon S3 the publish — the row where the
    /// whole stack comes up.
    GrantingThePublish,
}

/// One row: the destination the notification bucket names, and the Region the estate is deployed
/// and driven in.
struct Row {
    case: &'static str,
    region: &'static str,
    destination: Destination,
}

const ROWS: &[Row] = &[
    Row {
        case: "a destination queue that does not exist",
        region: "us-west-2",
        destination: Destination::NoSuchQueue,
    },
    Row {
        case: "a destination queue that grants Amazon S3 no publish",
        region: "eu-central-1",
        destination: Destination::WithoutTheGrant,
    },
    Row {
        case: "a destination queue that exists and grants the publish",
        region: "ap-southeast-2",
        destination: Destination::GrantingThePublish,
    },
];

/// The three services this estate needs, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: this service deploys the stack, Amazon S3 creates the
/// buckets and validates the declared configuration, and Amazon SQS owns the destination it is
/// validated against.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) in `region`, which must answer 200.
///
/// Local to this suite, like every other suite's own caller of a service it alone drives: what it
/// parameterises — the Region the queue belongs to — is exactly what the rows differ along.
async fn sqs(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let host = format!("sqs.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/sqs/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon SQS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(&response.into_body()).into_owned();
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} must answer 200, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The policy that grants the Amazon S3 service principal the publish on `queue_arn`, as a client
/// writes it on the destination of a bucket's notifications.
fn granting_policy(queue_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowS3Publish",
            "Effect": "Allow",
            "Principal": {"Service": S3_PRINCIPAL},
            "Action": SEND_MESSAGE,
            "Resource": queue_arn,
        }],
    })
    .to_string()
}

/// The destination ARN the row's notification bucket names, left in the state the row is about.
///
/// Every row creates a real queue first, so the ARN a row names is of the form that service
/// itself resolves a queue of this account and Region to — the absent row then names a queue NAME
/// nothing was created under, rather than an address hand-written from nothing.
async fn destination_arn(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    queue_name: &str,
    destination: Destination,
) -> String {
    let created = sqs(
        router,
        case,
        region,
        "CreateQueue",
        &json!({"QueueName": queue_name}),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue reported no QueueUrl: {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        region,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn reported: {attributes}"))
        .to_string();
    match destination {
        // A queue name nothing was created under: the same account and Region, so what does not
        // resolve is the QUEUE and nothing else about the address.
        Destination::NoSuchQueue => format!("{arn}-absent"),
        Destination::WithoutTheGrant => arn,
        Destination::GrantingThePublish => {
            sqs(
                router,
                case,
                region,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": {"Policy": granting_policy(&arn)}}),
            )
            .await;
            arn
        }
    }
}

/// The template every row deploys: a plain bucket, and behind it the bucket whose
/// `NotificationConfiguration` names the row's destination — declared to depend on the plain one,
/// so the order the resources are provisioned in is the template's and not the deployment's
/// choice.
fn two_bucket_template(plain: &str, notifying: &str, queue_arn: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            PLAIN_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": plain},
            },
            NOTIFYING_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "DependsOn": PLAIN_LOGICAL_ID,
                "Properties": {
                    "BucketName": notifying,
                    "NotificationConfiguration": {
                        "QueueConfigurations": [{
                            "Event": SUBSCRIBED_EVENT,
                            "Queue": queue_arn,
                        }],
                    },
                },
            },
        },
    })
    .to_string()
}

/// Every event the stack recorded, as `(LogicalResourceId, ResourceStatus, ResourceStatusReason)`
/// — the whole stream, because what the rule is about is WHICH resource each event belongs to.
async fn recorded_events(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (code, body) = call_in(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason")
                    .map(|reason| xml_unescape(&reason))
                    .unwrap_or_default(),
            )
        })
        .collect()
}

/// The events of `logical_id` that report `resource_status`, with the reason each carries.
fn events_of<'a>(
    events: &'a [(String, String, String)],
    logical_id: &str,
    resource_status: &str,
) -> Vec<&'a (String, String, String)> {
    events
        .iter()
        .filter(|(logical, reported, _)| logical == logical_id && reported == resource_status)
        .collect()
}

#[tokio::test]
async fn only_the_bucket_whose_destination_does_not_validate_fails() {
    for row in ROWS {
        let Row {
            case,
            region,
            destination,
        } = row;
        let case = *case;
        let region = *region;
        // One router — and so one store — per row: a bucket's name is global to the object store
        // and every row deploys an estate of its own.
        let router = build_router();
        let stack = "notification-destination-estate";
        let plain = format!("plain-bucket-{region}");
        let notifying = format!("notifying-bucket-{region}");
        let queue_arn = destination_arn(
            &router,
            case,
            region,
            "notification-destination",
            *destination,
        )
        .await;

        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", stack),
                member(
                    "TemplateBody",
                    &two_bucket_template(&plain, &notifying, &queue_arn),
                ),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        let settled = settled_stack_status(case, &router, region, stack).await;
        let expected_status = match destination {
            Destination::GrantingThePublish => status::CREATE_COMPLETE,
            _ => status::ROLLBACK_COMPLETE,
        };
        if settled != expected_status {
            let recorded = stack_event_reasons(&router, region, stack).await;
            panic!(
                "case {case:?}: the stack must settle {expected_status}, got {settled:?}; the \
                 stack recorded {recorded:?}"
            );
        }

        let events = recorded_events(&router, case, region, stack).await;
        // The bucket that declares no configuration is created by a call nothing is wrong with,
        // in EVERY row: it is never the resource that fails.
        let plain_created = events_of(&events, PLAIN_LOGICAL_ID, RESOURCE_CREATED);
        assert_eq!(
            plain_created.len(),
            1,
            "case {case:?}: expected exactly one {RESOURCE_CREATED} event for \
             {PLAIN_LOGICAL_ID}, got {plain_created:?} among {events:?}"
        );
        let plain_failed = events_of(&events, PLAIN_LOGICAL_ID, RESOURCE_FAILED);
        assert!(
            plain_failed.is_empty(),
            "case {case:?}: {PLAIN_LOGICAL_ID} declares no destination and must not fail, got \
             {plain_failed:?}"
        );

        let notifying_failed = events_of(&events, NOTIFYING_LOGICAL_ID, RESOURCE_FAILED);
        let notifying_created = events_of(&events, NOTIFYING_LOGICAL_ID, RESOURCE_CREATED);
        if *destination == Destination::GrantingThePublish {
            // The destination validates, so nothing fails at all and the configuration the
            // template declared is on the bucket the stack created.
            assert!(
                notifying_failed.is_empty(),
                "case {case:?}: a destination that grants the publish must fail nothing, got \
                 {notifying_failed:?}"
            );
            assert_eq!(
                notifying_created.len(),
                1,
                "case {case:?}: expected exactly one {RESOURCE_CREATED} event for \
                 {NOTIFYING_LOGICAL_ID}, got {notifying_created:?} among {events:?}"
            );
            let stored = s3_in(
                &router,
                region,
                AMBIENT_ACCESS_KEY_ID,
                "GET",
                &format!("/{notifying}?notification"),
                b"",
            )
            .await;
            assert_eq!(
                stored.status, 200,
                "case {case:?}: GetBucketNotificationConfiguration({notifying:?}) must answer \
                 200, got {} {}",
                stored.status, stored.body
            );
            assert_eq!(
                xml_text(&stored.body, "Queue").as_deref(),
                Some(queue_arn.as_str()),
                "case {case:?}: the declared destination must read back, got {}",
                stored.body
            );
            continue;
        }

        // The destination does not validate, so the ONE resource that fails is the bucket that
        // named it, with the refusal Amazon S3 worded — and the client can tell from that event
        // alone WHICH declaration it has to correct.
        assert_eq!(
            notifying_failed.len(),
            1,
            "case {case:?}: expected exactly one {RESOURCE_FAILED} event for \
             {NOTIFYING_LOGICAL_ID}, got {notifying_failed:?} among {events:?}"
        );
        let reason = notifying_failed[0].2.as_str();
        assert!(
            reason.contains(UNABLE_TO_VALIDATE),
            "case {case:?}: the failure must report {UNABLE_TO_VALIDATE:?}, got {reason:?}"
        );
        assert!(
            notifying_created.is_empty(),
            "case {case:?}: a refused configuration leaves no created resource, got \
             {notifying_created:?}"
        );

        // And nothing was recorded on the bucket that failed: the put is atomic, so the
        // configuration Amazon S3 refused is not on any bucket this account holds.
        let stored = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "GET",
            &format!("/{notifying}?notification"),
            b"",
        )
        .await;
        assert_ne!(
            stored.status, 200,
            "case {case:?}: the rolled-back bucket must not be readable, got {} {}",
            stored.status, stored.body
        );
    }
}
