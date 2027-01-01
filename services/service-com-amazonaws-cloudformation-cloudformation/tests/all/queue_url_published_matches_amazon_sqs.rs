// SPDX-License-Identifier: CC0-1.0

//! The queue url a stack PUBLISHES for an `AWS::SQS::Queue`, against the url Amazon SQS
//! itself reports for the same queue.
//!
//! RULE: a handle one service publishes for a resource ANOTHER service owns is the handle
//! that service assigned — so for every surface CloudFormation republishes an
//! `AWS::SQS::Queue`'s url on (`Ref`, `Fn::GetAtt <Queue>.QueueUrl`, a stack `Output`, the
//! `PhysicalResourceId` of the deployed resource) the string is the one Amazon SQS answered
//! for that queue, and a data-plane call made with it reaches the queue. A url composed from
//! a service's published regional host would name an endpoint this emulator does not answer
//! on, so a client handed the stack's output could not use the queue at all.
//!
//! The rows differ along what the rule generalises over: whether the template NAMES the queue
//! or leaves the name to CloudFormation, whether the queue is standard or FIFO, how the
//! output READS the url — `Ref`, `Fn::GetAtt <Queue>.QueueUrl`, or a `Fn::Sub` that composes
//! it into a longer string — and which DEPLOYMENT made the resource: a create carried out
//! directly, a create a change set was planned for and then executed, and the update a second
//! change set applies to the stack that create left. Every row's expected value is Amazon
//! SQS's own answer, read through that service's wire, never a string this suite formats.
//!
//! Amazon SQS is mounted beside CloudFormation on the one engine, the way the queue suites of
//! this target already do it, because the two services have to AGREE for the rule to hold.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::change_set_lifecycle::{create_change_set, describe_change_set, execute_change_set};
use crate::harness::{
    call, create_stack, member, settled_stack, settled_stack_status, stack_event_reasons,
    xml_text, xml_texts, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::replaced_resource_minted_identity::outputs_of;

/// One address this emulator can be SERVED at, which this suite's router announces as its own
/// endpoint.
///
/// The rule is only OBSERVABLE with a base set: the url Amazon SQS reports names the endpoint
/// the call reached, and an emulator served nowhere falls back to that service's published
/// regional host — the very string a provider that formats the url would compose, so the two
/// surfaces would agree by accident.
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

/// The text the composing row wraps the url in, so the published value is not the url alone.
const COMPOSED_PREFIX: &str = "queue=";

/// A router carrying CloudFormation and Amazon SQS on ONE engine — the shape
/// `core/router/src/lib.rs` mounts every service in — served at [`SERVED_AT`].
///
/// Its own router rather than the shared harness's, for the reason the other queue suites of
/// this target record: mounting Amazon SQS for every suite would change what the accounts
/// those suites build hold.
fn router_with_a_queue_service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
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

/// Every queue url Amazon SQS reports for this account, which is that service's own account
/// of where its queues are addressed.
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

/// How a row's `Output` reads the queue's url.
#[derive(Debug, Clone, Copy)]
enum Reads {
    /// `{"Ref": "<Queue>"}` — "Ref returns the queue URL".
    Ref,
    /// `{"Fn::GetAtt": ["<Queue>", "QueueUrl"]}` — the published attribute of the same name.
    Attribute,
    /// A `Fn::Sub` that composes the url into a longer string, so the value the stack
    /// publishes CARRIES the url rather than being it.
    Composed,
}

impl Reads {
    /// The `Value` of the row's output.
    fn value(self) -> Value {
        match self {
            Self::Ref => json!({ "Ref": QUEUE_ID }),
            Self::Attribute => json!({ "Fn::GetAtt": [QUEUE_ID, "QueueUrl"] }),
            Self::Composed => json!({ "Fn::Sub": format!("{COMPOSED_PREFIX}${{{QUEUE_ID}}}") }),
        }
    }

    /// What the stack must publish for the queue Amazon SQS reports at `url`.
    fn published(self, url: &str) -> String {
        match self {
            Self::Composed => format!("{COMPOSED_PREFIX}{url}"),
            _ => url.to_string(),
        }
    }
}

/// One row: a declared queue and the way the stack reads its url.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `QueueName` the template states, or `None` where CloudFormation names the queue.
    queue_name: Option<&'static str>,
    /// Whether the declaration asks for a FIFO queue.
    fifo: bool,
    reads: Reads,
}

const ROWS: &[Row] = &[
    Row {
        case: "a named standard queue read by Ref",
        stack: "published-queue-url-named-ref",
        queue_name: Some("published-queue-url-named-ref-queue"),
        fifo: false,
        reads: Reads::Ref,
    },
    Row {
        case: "a queue CloudFormation names, read by Fn::GetAtt QueueUrl",
        stack: "published-queue-url-generated-attribute",
        queue_name: None,
        fifo: false,
        reads: Reads::Attribute,
    },
    Row {
        case: "a FIFO queue read by Fn::GetAtt QueueUrl",
        stack: "published-queue-url-fifo-attribute",
        queue_name: Some("published-queue-url-fifo.fifo"),
        fifo: true,
        reads: Reads::Attribute,
    },
    Row {
        case: "a named standard queue composed into a longer value by Fn::Sub",
        stack: "published-queue-url-named-composed",
        queue_name: Some("published-queue-url-named-composed-queue"),
        fifo: false,
        reads: Reads::Composed,
    },
];

/// The template a row deploys: its queue, and the output that reads the queue's url.
fn template(row: &Row) -> String {
    let mut properties = serde_json::Map::new();
    if let Some(name) = row.queue_name {
        properties.insert("QueueName".to_string(), json!(name));
    }
    if row.fifo {
        properties.insert("FifoQueue".to_string(), json!(true));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            QUEUE_ID: { "Type": "AWS::SQS::Queue", "Properties": Value::Object(properties) },
        },
        "Outputs": { URL_OUTPUT: { "Value": row.reads.value() } },
    })
    .to_string()
}

#[tokio::test]
async fn a_stack_publishes_the_queue_url_amazon_sqs_reports() {
    for row in ROWS {
        let case = row.case;
        let router = router_with_a_queue_service();
        let (status, created) = create_stack(&router, row.stack, &template(row), &[]).await;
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

        // Amazon SQS's OWN account of where the queue is addressed, which is the expected
        // value of every surface below.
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
        // A queue the template NAMED is also resolved by that name, which is the reading a
        // client holding only the name makes.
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

        // What the stack PUBLISHED, on both surfaces that republish the queue's url.
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let published = outputs_of(case, &described)
            .get(URL_OUTPUT)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the stack to publish {URL_OUTPUT}, got {described}")
            });
        let expected = row.reads.published(&served);
        assert_eq!(
            published, expected,
            "case {case:?}: expected the stack output to be {expected:?}, got {published:?}"
        );
        let reported = physical_id(case, &router, row.stack, QUEUE_ID).await;
        assert_eq!(
            reported.as_deref(),
            Some(served.as_str()),
            "case {case:?}: expected the resource's physical id to be {served:?}, got {reported:?}"
        );

        // ...and the url the stack published really reaches the queue: a client handed it can
        // send a message to the queue the stack created.
        let mut send = serde_json::Map::new();
        send.insert("QueueUrl".to_string(), json!(served));
        send.insert("MessageBody".to_string(), json!("a message for the queue"));
        if row.fifo {
            // A FIFO queue takes the two members a message of one must carry.
            send.insert("MessageGroupId".to_string(), json!("the-only-group"));
            send.insert(
                "MessageDeduplicationId".to_string(),
                json!("the-only-message"),
            );
        }
        let (status, sent) = sqs(&router, "SendMessage", &Value::Object(send)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected SendMessage to the published url to answer 200, got {status} \
             with {sent}"
        );
    }
}

/// One queue a change-set deployment declares: the logical id it is declared under, the
/// `QueueName` the template states for it (`None` where CloudFormation names it) and whether
/// the declaration asks for a FIFO queue.
struct Planned {
    case: &'static str,
    logical_id: &'static str,
    queue_name: Option<&'static str>,
    fifo: bool,
}

/// The first [`PLANNED_BY_THE_CREATE`] of these are what the change set that CREATES the stack
/// declares; the rest are what a second change set ADDS to the stack that create left.
const PLANNED: &[Planned] = &[
    Planned {
        case: "a queue the planned create names",
        logical_id: "Planned",
        queue_name: Some("published-queue-url-planned-queue"),
        fifo: false,
    },
    Planned {
        case: "a queue the planned create leaves CloudFormation to name",
        logical_id: "PlannedGenerated",
        queue_name: None,
        fifo: false,
    },
    Planned {
        case: "a FIFO queue a second change set adds to the stack",
        logical_id: "Added",
        queue_name: Some("published-queue-url-added.fifo"),
        fifo: true,
    },
];

/// How many of [`PLANNED`] the change set that creates the stack declares.
const PLANNED_BY_THE_CREATE: usize = 2;

/// The template a change-set deployment carries: one `AWS::SQS::Queue` per entry, with the two
/// outputs that republish its url — the `Ref` and the `Fn::GetAtt <Queue>.QueueUrl`.
fn planned_template(queues: &[Planned]) -> String {
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for queue in queues {
        let mut properties = serde_json::Map::new();
        if let Some(name) = queue.queue_name {
            properties.insert("QueueName".to_string(), json!(name));
        }
        if queue.fifo {
            properties.insert("FifoQueue".to_string(), json!(true));
        }
        resources.insert(
            queue.logical_id.to_string(),
            json!({ "Type": "AWS::SQS::Queue", "Properties": Value::Object(properties) }),
        );
        outputs.insert(
            format!("{}Ref", queue.logical_id),
            json!({ "Value": { "Ref": queue.logical_id } }),
        );
        outputs.insert(
            format!("{}Attribute", queue.logical_id),
            json!({ "Value": { "Fn::GetAtt": [queue.logical_id, "QueueUrl"] } }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The status a change set whose planning finished rests in, and the one a change set that
/// could not be planned rests in — which no deployment here expects.
const CHANGE_SET_PLANNED: &str = "CREATE_COMPLETE";
const CHANGE_SET_FAILED: &str = "FAILED";

/// Plan a change set of `change_set_type` over `stack` from `template`, and answer the `Id` it
/// was created under once its planning has settled — the handle a client executes it by.
///
/// The wait is on the CONDITION the deployment needs (a change set that is no longer being
/// planned), looked at again until it holds or [`SETTLE_DEADLINE`] passes.
async fn planned_change_set(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    change_set: &str,
    change_set_type: &str,
    template: &str,
) -> String {
    let (status, created) = create_change_set(
        router,
        stack,
        change_set,
        &[
            member("ChangeSetType", change_set_type),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with {created}"
    );
    let id = xml_text(&created, "Id").unwrap_or_default();
    assert!(
        !id.is_empty(),
        "case {case:?}: expected CreateChangeSet to answer the change set's id, got {created}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) = describe_change_set(router, &id, Some(stack)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeChangeSet, got {status} with \
             {described}"
        );
        let reported = xml_text(&described, "Status").unwrap_or_default();
        if reported == CHANGE_SET_PLANNED {
            return id;
        }
        assert_ne!(
            reported, CHANGE_SET_FAILED,
            "case {case:?}: expected the change set to be planned, it failed: {described}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the change set to be planned within {SETTLE_DEADLINE:?}, it \
             is still {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Execute the change set `change_set` over `stack` and answer the `DescribeStacks` body the
/// stack settled with, having asserted it settled in `expected`.
async fn executed_change_set(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    change_set: &str,
    expected: &str,
) -> String {
    let (status, answered) = execute_change_set(router, change_set, Some(stack)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ExecuteChangeSet, got {status} with {answered}"
    );
    let reached = settled_stack_status(case, router, REGION, stack).await;
    let reasons = stack_event_reasons(router, REGION, stack).await;
    assert_eq!(
        reached, expected,
        "case {case:?}: expected the executed change set to leave the stack {expected}, got \
         {reached} with {reasons:?}"
    );
    settled_stack(case, router, REGION, stack).await
}

/// Assert the rule for ONE queue of a deployed stack, and answer the handle the stack publishes
/// for it.
///
/// `described` is the `DescribeStacks` body the stack settled with. The queue's name — the
/// template's where it states one, and otherwise the one CloudFormation chose, read off the
/// handle's last path segment — is resolved through Amazon SQS's own `GetQueueUrl`, and that
/// answer is the expected value of the resource's `PhysicalResourceId` and of both outputs that
/// republish it; the handle is then shown to reach the queue.
async fn assert_the_published_handle_is_the_url_sqs_serves(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    queue: &Planned,
    described: &str,
) -> String {
    let reported = physical_id(case, router, stack, queue.logical_id)
        .await
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a physical id for {}, got {described}",
                queue.logical_id
            )
        });
    let name = queue.queue_name.map(ToString::to_string).unwrap_or_else(|| {
        reported
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    });
    assert!(
        !name.is_empty(),
        "case {case:?}: expected the published handle to carry the queue's name, got {reported:?}"
    );

    // Amazon SQS's own answer for that name, which is the expected value of every surface.
    let (status, located) = sqs(router, "GetQueueUrl", &json!({ "QueueName": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetQueueUrl {name:?}, got {status} with {located}"
    );
    let served = located
        .get("QueueUrl")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        served.starts_with(REPORTED_ROOT),
        "case {case:?}: expected Amazon SQS to report the queue under {REPORTED_ROOT}, got \
         {served:?}"
    );
    assert_eq!(
        reported, served,
        "case {case:?}: expected the resource's physical id to be {served:?}, got {reported:?}"
    );

    // Both outputs that republish the url carry that same string.
    let published = outputs_of(case, described);
    for output in [
        format!("{}Ref", queue.logical_id),
        format!("{}Attribute", queue.logical_id),
    ] {
        let value = published.get(&output).cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish {output}, got {described}")
        });
        assert_eq!(
            value, served,
            "case {case:?}: expected the {output} output to be {served:?}, got {value:?}"
        );
    }

    // ...and the handle really reaches the queue.
    let mut send = serde_json::Map::new();
    send.insert("QueueUrl".to_string(), json!(served));
    send.insert("MessageBody".to_string(), json!("a message for the queue"));
    if queue.fifo {
        send.insert("MessageGroupId".to_string(), json!("the-only-group"));
        send.insert(
            "MessageDeduplicationId".to_string(),
            json!("the-only-message"),
        );
    }
    let (status, sent) = sqs(router, "SendMessage", &Value::Object(send)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected SendMessage to the published url to answer 200, got {status} \
         with {sent}"
    );
    served
}

/// RULE, over the DEPLOYMENT that made the resource: the handle a stack publishes for a
/// declared queue is the url Amazon SQS reports for it however the deployment was carried out —
/// a create a change set was planned for and then executed, and the update a second change set
/// applies to the stack that create left — because the handle is the url the create reported
/// rather than one composed from the queue's name, and an update leaves the queues it does not
/// re-declare on the handle they already carry.
#[tokio::test]
async fn a_change_set_deployment_publishes_the_queue_url_amazon_sqs_reports() {
    const STACK: &str = "published-queue-url-change-set";
    let router = router_with_a_queue_service();

    // The create: planned over a stack that does not exist yet, then executed.
    let case = "the create a change set was planned for";
    let created = &PLANNED[..PLANNED_BY_THE_CREATE];
    let plan = planned_change_set(
        case,
        &router,
        STACK,
        "plan-the-create",
        "CREATE",
        &planned_template(created),
    )
    .await;
    let described = executed_change_set(case, &router, STACK, &plan, "CREATE_COMPLETE").await;
    let mut handles: BTreeMap<&str, String> = BTreeMap::new();
    for queue in created {
        let handle = assert_the_published_handle_is_the_url_sqs_serves(
            queue.case, &router, STACK, queue, &described,
        )
        .await;
        handles.insert(queue.logical_id, handle);
    }

    // The update: a second change set over the stack the first one deployed, which adds a queue
    // and leaves the ones already there as they are.
    let case = "the update a second change set applies";
    let plan = planned_change_set(
        case,
        &router,
        STACK,
        "plan-the-update",
        "UPDATE",
        &planned_template(PLANNED),
    )
    .await;
    let described = executed_change_set(case, &router, STACK, &plan, "UPDATE_COMPLETE").await;
    for queue in PLANNED {
        let handle = assert_the_published_handle_is_the_url_sqs_serves(
            queue.case, &router, STACK, queue, &described,
        )
        .await;
        if let Some(before) = handles.get(queue.logical_id) {
            assert_eq!(
                &handle, before,
                "case {:?}: expected the update to leave the queue it did not re-declare on the \
                 handle it already carried ({before:?}), got {handle:?}",
                queue.case
            );
        }
    }
}
