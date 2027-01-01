// SPDX-License-Identifier: CC0-1.0

//! The queue url a stack publishes for an `AWS::SQS::Queue` whose properties an `AWS::Include`
//! snippet contributed, against the url Amazon SQS itself reports for that queue.
//!
//! RULE: a handle one service publishes for a resource ANOTHER service owns is the handle that
//! owning service assigned, and template PROCESSING only decides WHICH properties the create
//! carries — so for an `AWS::SQS::Queue` whose declaration an `Fn::Transform` spliced members
//! into, every surface CloudFormation republishes the queue's url on (`Ref`,
//! `Fn::GetAtt <Queue>.QueueUrl`, a stack `Output`, the resource's `PhysicalResourceId`) is the
//! string Amazon SQS answered for that queue, and a data-plane call made with it reaches the
//! queue. A url composed from a service's published regional host would name an endpoint this
//! emulator does not answer on, so a client handed the stack's output could not use the queue.
//!
//! The rows differ along what the rule generalises over: the spelling of the template and of the
//! snippet (JSON and YAML), whether the template NAMES the queue or leaves the name to
//! CloudFormation, how the `Output` READS the url (`Ref` or `Fn::GetAtt <Queue>.QueueUrl`), and
//! which properties the snippet contributes. Every row's expected url is Amazon SQS's own
//! answer, read through that service's wire, never a string this suite formats — and every row
//! also reads the contributed properties back off the queue, so a passing url cannot come from a
//! stack that ignored the snippet.
//!
//! Amazon S3 holds the snippets (a client's own `PutObject` stored them) and Amazon SQS owns the
//! queue, so both are mounted beside CloudFormation on the one engine, the way the queue suites
//! of this target already do it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::harness::{
    call, create_stack, member, settled_stack, settled_stack_status, stack_event_reasons,
    xml_texts, REGION,
};
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::CAPABILITY_AUTO_EXPAND;

/// One address this emulator can be SERVED at, which this suite's router announces as its own
/// endpoint.
///
/// The rule is only OBSERVABLE with a base set: the url Amazon SQS reports names the endpoint the
/// call reached, and an emulator served nowhere falls back to that service's published regional
/// host — the very string a provider that formats the url would compose, so the two surfaces
/// would agree by accident.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The endpoint root Amazon SQS reports a queue url at for an emulator served at
/// [`SERVED_AT`]: that very address, because a reported queue url is a string the client sends
/// back and so has to name an endpoint this emulator answers on — never a host composed under it,
/// which no resolver answers.
const REPORTED_ROOT: &str = "https://127.0.0.1:9297/";

/// The logical id every row's queue is declared under.
const QUEUE_ID: &str = "Queue";

/// The output key every row publishes the queue's url under.
const URL_OUTPUT: &str = "QueueUrlOutput";

/// The bucket the snippets live in, as a client's own `PutObject` stored them.
const SNIPPET_BUCKET: &str = "include-queue-snippets";

/// A router carrying CloudFormation, Amazon S3 and Amazon SQS on ONE engine — the shape
/// `core/router/src/lib.rs` mounts every service in — served at [`SERVED_AT`].
///
/// Its own router rather than the shared harness's, for the reason the other queue suites of this
/// target record: mounting Amazon SQS for every suite would change what the accounts those suites
/// build hold.
fn router_with_a_queue_service() -> MultiServiceRouter {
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
    router.set_url_base(EndpointUrl::parse(SERVED_AT).expect("the suite's base URL must parse"));
    router
}

/// One Amazon SQS call (`awsJson1_0`), answered with its status and its document.
async fn sqs(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://sqs.{REGION}.amazonaws.com/"))
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sqs/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string().into_bytes()))
        .expect("a well-formed Amazon SQS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// Store the snippet a row includes, in the bucket a client created for it.
async fn seed_snippet(case: &str, router: &MultiServiceRouter, key: &str, body: &str) {
    let created = s3(router, "PUT", &format!("/{SNIPPET_BUCKET}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: the snippet bucket must be created first, got {} with {}",
        created.status,
        created.body
    );
    let stored = s3(
        router,
        "PUT",
        &format!("/{SNIPPET_BUCKET}/{key}"),
        body.as_bytes(),
    )
    .await;
    assert!(
        (200..300).contains(&stored.status),
        "case {case:?}: the snippet {key} must be stored first, got {} with {}",
        stored.status,
        stored.body
    );
}

/// Every queue url Amazon SQS reports for this account, which is that service's own account of
/// where its queues are addressed.
async fn listed_queue_urls(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let (status, listed) = sqs(router, "ListQueues", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListQueues, got {status} with {listed}"
    );
    listed
        .get("QueueUrls")
        .and_then(Value::as_array)
        .map(|urls| {
            urls.iter()
                .filter_map(|url| url.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One queue attribute, as Amazon SQS reports it for the queue at `url`.
async fn queue_attribute(
    case: &str,
    router: &MultiServiceRouter,
    url: &str,
    attribute: &str,
) -> Option<String> {
    let (status, answered) = sqs(
        router,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": [attribute] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetQueueAttributes, got {status} with {answered}"
    );
    answered
        .get("Attributes")
        .and_then(|attributes| attributes.get(attribute))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// One tag's value, as Amazon SQS reports the tag set of the queue at `url`.
async fn queue_tag(
    case: &str,
    router: &MultiServiceRouter,
    url: &str,
    key: &str,
) -> Option<String> {
    let (status, answered) = sqs(router, "ListQueueTags", &json!({ "QueueUrl": url })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListQueueTags, got {status} with {answered}"
    );
    answered
        .get("Tags")
        .and_then(|tags| tags.get(key))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The `PhysicalResourceId` `DescribeStackResources` reports for `logical_id`.
async fn physical_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with {body}"
    );
    xml_texts(&body, "LogicalResourceId")
        .into_iter()
        .zip(xml_texts(&body, "PhysicalResourceId"))
        .find(|(logical, _)| logical == logical_id)
        .map(|(_, physical)| physical)
}

/// One row: the snippet stored in Amazon S3, the template that includes it, and what the queue
/// the spliced declaration asks for must carry.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// `(key, body)` of the snippet the template's `Fn::Transform` names.
    snippet: (&'static str, &'static str),
    /// The template body, JSON or YAML, whose queue declaration carries the intrinsic.
    template: &'static str,
    /// The `QueueName` the template states, or `None` where CloudFormation names the queue.
    queue_name: Option<&'static str>,
    /// The `VisibilityTimeout` the SNIPPET contributes, as Amazon SQS reports that attribute.
    visibility_timeout: &'static str,
    /// The `(key, value)` tag the SNIPPET contributes, as Amazon SQS reports the tag set.
    tag: (&'static str, &'static str),
}

const ROWS: &[Row] = &[
    Row {
        case: "a JSON snippet contributing properties to a queue the template names, read by Ref",
        stack: "include-queue-named-ref",
        snippet: (
            "snippets/queue.json",
            r#"{"VisibilityTimeout":45,"Tags":[{"Key":"owner","Value":"included-json"}]}"#,
        ),
        template: r#"{
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "Queue": {
                    "Type": "AWS::SQS::Queue",
                    "Properties": {
                        "QueueName": "include-queue-named-ref-queue",
                        "Fn::Transform": {
                            "Name": "AWS::Include",
                            "Parameters": {
                                "Location": "s3://include-queue-snippets/snippets/queue.json"
                            }
                        }
                    }
                }
            },
            "Outputs": {"QueueUrlOutput": {"Value": {"Ref": "Queue"}}}
        }"#,
        queue_name: Some("include-queue-named-ref-queue"),
        visibility_timeout: "45",
        tag: ("owner", "included-json"),
    },
    Row {
        case: "a YAML snippet contributing properties to a queue CloudFormation names, read by \
               Fn::GetAtt QueueUrl",
        stack: "include-queue-generated-attribute",
        snippet: (
            "snippets/queue.yaml",
            "VisibilityTimeout: 75\nTags:\n  - Key: owner\n    Value: included-yaml\n",
        ),
        template: concat!(
            "AWSTemplateFormatVersion: '2010-09-09'\n",
            "Resources:\n",
            "  Queue:\n",
            "    Type: AWS::SQS::Queue\n",
            "    Properties:\n",
            "      Fn::Transform:\n",
            "        Name: AWS::Include\n",
            "        Parameters:\n",
            "          Location: s3://include-queue-snippets/snippets/queue.yaml\n",
            "Outputs:\n",
            "  QueueUrlOutput:\n",
            "    Value:\n",
            "      Fn::GetAtt: [Queue, QueueUrl]\n",
        ),
        queue_name: None,
        visibility_timeout: "75",
        tag: ("owner", "included-yaml"),
    },
    Row {
        case: "a JSON snippet contributing properties beside the ones the template declares, \
               read by Fn::GetAtt QueueUrl",
        stack: "include-queue-beside-declared",
        snippet: (
            "snippets/timeout.json",
            r#"{"VisibilityTimeout":120,"Tags":[{"Key":"tier","Value":"included-beside"}]}"#,
        ),
        template: r#"{
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "Queue": {
                    "Type": "AWS::SQS::Queue",
                    "Properties": {
                        "QueueName": "include-queue-beside-declared-queue",
                        "DelaySeconds": 10,
                        "Fn::Transform": {
                            "Name": "AWS::Include",
                            "Parameters": {
                                "Location": "s3://include-queue-snippets/snippets/timeout.json"
                            }
                        }
                    }
                }
            },
            "Outputs": {
                "QueueUrlOutput": {"Value": {"Fn::GetAtt": ["Queue", "QueueUrl"]}}
            }
        }"#,
        queue_name: Some("include-queue-beside-declared-queue"),
        visibility_timeout: "120",
        tag: ("tier", "included-beside"),
    },
];

#[tokio::test]
async fn an_include_transformed_stack_publishes_the_queue_url_amazon_sqs_reports() {
    for row in ROWS {
        let case = row.case;
        let router = router_with_a_queue_service();
        let (key, body) = row.snippet;
        seed_snippet(case, &router, key, body).await;

        // "If your stack template contains one or more macros […] you must acknowledge this
        // capability", which an `Fn::Transform` of `AWS::Include` is.
        let (status, created) = create_stack(
            &router,
            row.stack,
            row.template,
            &[member("Capabilities.member.1", CAPABILITY_AUTO_EXPAND)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        let reasons = stack_event_reasons(&router, REGION, row.stack).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with {reasons:?}"
        );

        // Amazon SQS's OWN account of where the queue is addressed, which is the expected value
        // of every surface below.
        let listed = listed_queue_urls(case, &router).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the stack to have created exactly one queue, got {listed:?}"
        );
        let served = listed[0].clone();
        assert!(
            served.starts_with(REPORTED_ROOT),
            "case {case:?}: expected Amazon SQS to report the queue under {REPORTED_ROOT}, got \
             {served:?}"
        );
        // A queue the template NAMED is also resolved by that name, which is the reading a client
        // holding only the name makes — and the one the stack's consumer compares the output with.
        if let Some(name) = row.queue_name {
            let (status, located) = sqs(&router, "GetQueueUrl", &json!({ "QueueName": name })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from GetQueueUrl {name:?}, got {status} with \
                 {located}"
            );
            let resolved = located.get("QueueUrl").and_then(Value::as_str);
            assert_eq!(
                resolved,
                Some(served.as_str()),
                "case {case:?}: expected GetQueueUrl {name:?} to report {served:?}, got \
                 {resolved:?}"
            );
        }

        // The snippet's members really reached the queue, so the url above is the url of a queue
        // the spliced declaration created rather than of one the snippet was dropped from.
        let timeout = queue_attribute(case, &router, &served, "VisibilityTimeout").await;
        assert_eq!(
            timeout.as_deref(),
            Some(row.visibility_timeout),
            "case {case:?}: expected the included VisibilityTimeout {:?} on the queue, got \
             {timeout:?}",
            row.visibility_timeout
        );
        let (tag_key, tag_value) = row.tag;
        let tagged = queue_tag(case, &router, &served, tag_key).await;
        assert_eq!(
            tagged.as_deref(),
            Some(tag_value),
            "case {case:?}: expected the included tag {tag_key}={tag_value:?} on the queue, got \
             {tagged:?}"
        );

        // What the stack PUBLISHED, on both surfaces that republish the queue's url.
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let published = outputs_of(case, &described)
            .get(URL_OUTPUT)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the stack to publish {URL_OUTPUT}, got {described}")
            });
        assert_eq!(
            published, served,
            "case {case:?}: expected the stack output to be {served:?}, got {published:?}"
        );
        let reported = physical_id(case, &router, row.stack, QUEUE_ID).await;
        assert_eq!(
            reported.as_deref(),
            Some(served.as_str()),
            "case {case:?}: expected the resource's physical id to be {served:?}, got {reported:?}"
        );

        // ...and the url the stack published really reaches the queue: a client handed it can
        // send a message to the queue the stack created.
        let (status, sent) = sqs(
            &router,
            "SendMessage",
            &json!({ "QueueUrl": published, "MessageBody": "a message for the queue" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected SendMessage to the published url to answer 200, got {status} \
             with {sent}"
        );
    }
}
