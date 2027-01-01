// SPDX-License-Identifier: CC0-1.0

//! The queue url a NESTED stack publishes for an `AWS::SQS::Queue` and hands up to the
//! parent's own `Output`, against the url Amazon SQS itself reports for the same queue.
//!
//! RULE: a handle one service publishes for a resource ANOTHER service owns is the handle that
//! service assigned, and republishing it carries it verbatim — so the value a parent stack
//! publishes for a queue its child created (`Fn::GetAtt <Nested>.Outputs.<Key>` over the
//! child's own `Ref` or `Fn::GetAtt <Queue>.QueueUrl`) is the identical string Amazon SQS
//! answers `GetQueueUrl` for that queue with, and every queue-addressed call made with it is
//! answered. A url composed from a service's published regional host would name an endpoint
//! this emulator does not answer on, so a client reading the parent's output — which is
//! exactly how a `NestedStack` construct hands a queue to the consumer declared beside it —
//! could not reach the queue the deployment reported created.
//!
//! What this suite reaches that the url-agreement suites of this target do not
//! (`queue_url_published_matches_amazon_sqs.rs` pins the surfaces of the stack that DECLARES
//! the queue, `published_queue_url_serves_every_data_plane_call.rs` drives that stack's handle
//! through the data plane): the url crosses one or more `AWS::CloudFormation::Stack` levels
//! before a client reads it, each level republishing it through its own output.
//!
//! The rows differ along what the rule generalises over: how the CHILD's output reads the url
//! (`Ref`, and `Fn::GetAtt <Queue>.QueueUrl`), whether the template NAMES the queue or leaves
//! the name to CloudFormation, the queue's own TYPE (standard and FIFO), and HOW MANY nesting
//! levels the value is republished through (one and two). Every row's expected value is Amazon
//! SQS's own answer for the queue, read through that service's wire, never a string this suite
//! formats.
//!
//! Amazon S3 (the child templates are staged objects, as `cdk deploy` stages them) and Amazon
//! SQS are mounted beside CloudFormation on the one engine, the way the queue suites of this
//! target already do it, because the services have to AGREE for the rule to hold.
//!
//! Nothing here waits out a span: every transition the store owes is pulled into the past and
//! the parent is read again until it reports a settled status or a generous deadline passes.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::change_set_lifecycle::settle_the_store;
use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{
    call, create_stack, member, xml_text, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::replaced_resource_minted_identity::outputs_of;
use crate::template_by_reference::{create_staging_bucket, stage};

/// One address this emulator can be SERVED at, which this suite's router announces as its own
/// endpoint.
///
/// The rule is only OBSERVABLE with a base set: the url Amazon SQS reports names the endpoint
/// the call reached, while an emulator served nowhere falls back to that service's published
/// regional host — the very string a provider that composed the url from the queue's name would
/// produce, so the two surfaces would agree by accident.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The endpoint root Amazon SQS reports a queue url at for an emulator served at
/// [`SERVED_AT`]: that very address, because a reported queue url is a string the client sends
/// back and so has to name an endpoint this emulator answers on — never a host composed under it,
/// which no resolver answers.
const REPORTED_ROOT: &str = "https://127.0.0.1:9297/";

/// The type a queue is declared as, and the type a nesting level is declared as (the latter
/// shared with the nested-stack suites of this target).
const QUEUE_TYPE: &str = "AWS::SQS::Queue";

/// The logical id the queue is declared under in the leaf template, and the one every nesting
/// level declares its own child under.
const QUEUE_ID: &str = "Queue";
const CHILD_ID: &str = "Child";

/// The output keys the url and the queue's name are published under, at EVERY level: a level
/// republishes its child's outputs under the same keys, so one parent template serves every
/// depth.
const URL_OUTPUT: &str = "QueueUrl";
const NAME_OUTPUT: &str = "QueueName";

/// How a child template's own output reads the queue's url. Both are documented as the queue's
/// url — "Ref returns the queue URL", and `QueueUrl` is one of the attributes `Fn::GetAtt`
/// reads off the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// `{"Ref": "<Queue>"}`.
    ByRef,
    /// `{"Fn::GetAtt": ["<Queue>", "QueueUrl"]}`.
    ByAttribute,
}

/// One row: the queue the leaf template declares, how its output reads the url, and how many
/// `AWS::CloudFormation::Stack` levels sit between the parent stack and that queue.
struct Row {
    case: &'static str,
    /// The parent stack's name, which also prefixes the keys its templates are staged under.
    stack: &'static str,
    /// The `QueueName` the leaf template states, or `None` where CloudFormation names the
    /// queue.
    queue_name: Option<&'static str>,
    /// Whether the declaration asks for a FIFO queue.
    fifo: bool,
    read: Read,
    /// 1 is a child of the parent; 2 is a grandchild, the url republished twice.
    levels: usize,
}

const ROWS: &[Row] = &[
    // The shape a `NestedStack` construct emits: no `QueueName` at all, so the name — and
    // therefore the url — is CloudFormation's to obtain from Amazon SQS.
    Row {
        case: "one nesting level, the child's output reads Ref, CloudFormation names the queue",
        stack: "nested-url-ref-generated",
        queue_name: None,
        fifo: false,
        read: Read::ByRef,
        levels: 1,
    },
    Row {
        case: "one nesting level, the child's output reads Fn::GetAtt QueueUrl, the template \
               names the queue",
        stack: "nested-url-attribute-named",
        queue_name: Some("nested-url-attribute-named-queue"),
        fifo: false,
        read: Read::ByAttribute,
        levels: 1,
    },
    // A FIFO queue's name has to end in `.fifo`, so this row states one.
    Row {
        case: "one nesting level, a FIFO queue the template names",
        stack: "nested-url-fifo-named",
        queue_name: Some("nested-url-fifo-named-queue.fifo"),
        fifo: true,
        read: Read::ByRef,
        levels: 1,
    },
    Row {
        case: "two nesting levels, the url republished at each, CloudFormation names the queue",
        stack: "nested-url-grandchild-generated",
        queue_name: None,
        fifo: false,
        read: Read::ByRef,
        levels: 2,
    },
];

/// A router carrying CloudFormation, Amazon S3 and Amazon SQS on ONE engine — the shape
/// `core/router/src/lib.rs` mounts every service in — served at [`SERVED_AT`].
///
/// Its own router rather than the shared harness's, for the reason the other queue suites of
/// this target record: mounting Amazon SQS for every suite would change what the accounts those
/// suites build hold.
fn router_with_a_queue_service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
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
        Arc::clone(&engine),
    ));
    router.set_url_base(EndpointUrl::parse(SERVED_AT).expect("the suite's base URL must parse"));
    (router, engine)
}

/// The LEAF template: the queue the row declares, its url published the way the row reads it,
/// and the queue's own name published beside it — the name is what lets this suite ask Amazon
/// SQS for the url INDEPENDENTLY, which is the whole cross-check.
fn leaf_template(row: &Row) -> String {
    let mut properties = serde_json::Map::new();
    if let Some(name) = row.queue_name {
        properties.insert("QueueName".to_string(), json!(name));
    }
    if row.fifo {
        properties.insert("FifoQueue".to_string(), json!(true));
    }
    let url = match row.read {
        Read::ByRef => json!({ "Ref": QUEUE_ID }),
        Read::ByAttribute => json!({ "Fn::GetAtt": [QUEUE_ID, "QueueUrl"] }),
    };
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            QUEUE_ID: { "Type": QUEUE_TYPE, "Properties": Value::Object(properties) },
        },
        "Outputs": {
            URL_OUTPUT: { "Value": url },
            NAME_OUTPUT: { "Value": { "Fn::GetAtt": [QUEUE_ID, "QueueName"] } },
        },
    })
    .to_string()
}

/// One NESTING LEVEL: a stack resource over the template staged at `inner_key`, republishing
/// that child's two outputs under the same keys.
fn nesting_level(inner_key: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            CHILD_ID: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": { "TemplateURL": staged_url(inner_key) },
            },
        },
        "Outputs": {
            URL_OUTPUT: {
                "Value": { "Fn::GetAtt": [CHILD_ID, format!("Outputs.{URL_OUTPUT}")] },
            },
            NAME_OUTPUT: {
                "Value": { "Fn::GetAtt": [CHILD_ID, format!("Outputs.{NAME_OUTPUT}")] },
            },
        },
    })
    .to_string()
}

/// Stage the row's child templates and create its parent stack: the leaf, then one staged
/// nesting level per level BELOW the parent's own, whose template the parent carries inline.
async fn deploy(router: &MultiServiceRouter, row: &Row) -> (u16, String) {
    let leaf_key = format!("{}-leaf.json", row.stack);
    stage(router, &leaf_key, &leaf_template(row)).await;
    let mut inner = leaf_key;
    for level in 1..row.levels {
        let key = format!("{}-level-{level}.json", row.stack);
        stage(router, &key, &nesting_level(&inner)).await;
        inner = key;
    }
    create_stack(router, row.stack, &nesting_level(&inner), &[]).await
}

/// The `DescribeStacks` body of `stack` once it reports a status that is not an operation in
/// flight, every transition the store owes being pulled into the past between reads.
///
/// Each nesting level is one span of the emulator's clock, and the parent's output over its
/// child is only resolved by the pass that runs once that child has settled — so what this
/// waits for is the CONDITION (a settled status), never a span of the clock.
async fn settled(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
) -> (String, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        settle_the_store(router, engine).await;
        let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return (reported, body);
        }
        if seen.last().map(String::as_str) != Some(reported.as_str()) {
            seen.push(reported);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, saw {seen:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The url Amazon SQS itself reports for the queue named `name` — that service's own account of
/// where the queue is addressed, asked exactly as a client asks it.
async fn reported_by_amazon_sqs(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, answered) = sqs(router, "GetQueueUrl", &json!({ "QueueName": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon SQS to report a url for {name:?}, got {status} with \
         {answered}"
    );
    answered["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected GetQueueUrl to carry a QueueUrl, got {answered}")
        })
        .to_string()
}

/// One send made with the handle the parent published, asserted to be ANSWERED: a url Amazon
/// SQS does not resolve is refused, so the status alone decides it. A FIFO queue requires the
/// two members that order and deduplicate a message, so a row asking for one sends them.
async fn the_send_is_answered(router: &MultiServiceRouter, row: &Row, url: &str) {
    let mut request = serde_json::Map::new();
    request.insert("QueueUrl".to_string(), json!(url));
    request.insert(
        "MessageBody".to_string(),
        json!("sent with the url the parent stack published"),
    );
    if row.fifo {
        request.insert("MessageGroupId".to_string(), json!("the-only-group"));
        request.insert(
            "MessageDeduplicationId".to_string(),
            json!("the-only-message"),
        );
    }
    let (status, answered) = sqs(router, "SendMessage", &Value::Object(request)).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected Amazon SQS to accept a send made with the url the parent published \
         ({url:?}), got {status} with {answered}",
        row.case
    );
}

/// RULE: the queue url a parent stack publishes over its nested stack's output is the string
/// Amazon SQS reports for that queue, whichever way the child's output reads it, whether the
/// template or CloudFormation named the queue, standard or FIFO, and however many nesting
/// levels it was republished through — and a client sending with it reaches the queue.
#[tokio::test]
async fn a_nested_stacks_queue_url_reaches_the_parent_output_unchanged() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_a_queue_service();
        create_staging_bucket(&router).await;
        let (status, created) = deploy(&router, row).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );

        let (reached, described) = settled(case, &router, &engine, row.stack).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the parent to complete, got {reached} with {described}"
        );
        let outputs = outputs_of(case, &described);
        let published = |key: &str| {
            outputs.get(key).cloned().unwrap_or_else(|| {
                panic!("case {case:?}: expected the parent to publish {key}, got {described}")
            })
        };
        let url = published(URL_OUTPUT);
        let name = published(NAME_OUTPUT);
        if let Some(declared) = row.queue_name {
            assert_eq!(
                name, declared,
                "case {case:?}: expected the republished name to be the declared one, got {name:?}"
            );
        }

        // The cross-check: the owning service's own answer for that very queue.
        let reported = reported_by_amazon_sqs(&router, case, &name).await;
        assert_eq!(
            url, reported,
            "case {case:?}: expected the parent's {URL_OUTPUT} output to be the url Amazon SQS \
             reports for {name:?} ({reported:?}), got {url:?}"
        );
        assert!(
            url.starts_with(REPORTED_ROOT),
            "case {case:?}: expected the published url to name {REPORTED_ROOT}, got {url:?}"
        );

        // ...and the handle put to work, which is what a client reading the output does with it.
        the_send_is_answered(&router, row, &url).await;
    }
}
