// SPDX-License-Identifier: CC0-1.0

//! The identifier an IMPORT change set is GIVEN for an `AWS::SQS::Queue`, on every surface the
//! plan and the stack it adopts into republish it on.
//!
//! RULE: the handle one service publishes for a resource ANOTHER service owns is the handle that
//! service assigned — so an adoption carries the identifier the request supplied through
//! unchanged: the `PhysicalResourceId` the plan's `ResourceChange` reports, the one the executed
//! stack reports for the adopted resource, and the `<identifier>` a failed plan's `StatusReason`
//! names are that string character for character, never one re-rendered from the owning service's
//! published regional host. A re-rendered handle names an endpoint nothing answers on, and reads
//! as a resource other than the one the caller asked to adopt.
//!
//! The rows differ along what the rule generalises over: whether the queue the mapping names is
//! one Amazon SQS HOLDS (so the plan adopts it) or one nothing holds (so the plan fails),
//! whether the template states the queue's name or leaves it to the mapping alone, and whether
//! the queue is standard or FIFO. Every row's expected identifier is Amazon SQS's own answer for
//! the queue, read through that service's wire, never a string this suite composes.
//!
//! Amazon SQS is mounted beside CloudFormation on the one engine, and the router announces an
//! endpoint of its own, because the rule is only OBSERVABLE while the url that service serves
//! differs from the regional host a composed one would carry: an emulator served nowhere reports
//! that published host, so the two spellings would agree by accident.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
};
use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{
    member, physical_resource_id, settled_stack_status, stack_event_reasons, xml_blocks, xml_text,
    REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status, status,
};

/// One address this emulator can be SERVED at, which this suite's router announces as its own
/// endpoint.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The endpoint root Amazon SQS reports a queue url at for an emulator served at
/// [`SERVED_AT`]: that very address, because a reported queue url is a string the client sends
/// back and so has to name an endpoint this emulator answers on — never a host composed under it,
/// which no resolver answers.
const REPORTED_ROOT: &str = "https://127.0.0.1:9297/";

/// The CloudFormation type every row adopts a resource of.
const QUEUE_TYPE: &str = "AWS::SQS::Queue";

/// The logical id the imported queue is declared under, and the change-set name every row plans
/// under (one router per row, so one name is enough).
const QUEUE_ID: &str = "Queue";
const CHANGE_SET: &str = "cs";

/// A router carrying CloudFormation and Amazon SQS on ONE engine — the shape
/// `core/router/src/lib.rs` mounts every service in — served at [`SERVED_AT`], beside the engine
/// behind it so a case can make the transitions the store owes due.
///
/// Its own router rather than the shared harness's, for the reason the other queue suites of this
/// target record: mounting Amazon SQS for every suite would change what the accounts those suites
/// build hold.
fn router_with_a_queue_service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.set_url_base(EndpointUrl::parse(SERVED_AT).expect("the suite's base URL must parse"));
    (router, engine)
}

/// Create the queue a row names through Amazon SQS's own wire and answer the url that service
/// reports it at — the identifier a client holding the queue hands an import.
async fn created_queue(router: &MultiServiceRouter, case: &str, name: &str, fifo: bool) -> String {
    let mut request = json!({ "QueueName": name });
    if fifo {
        request["Attributes"] = json!({ "FifoQueue": "true" });
    }
    let (code, answered) = sqs(router, "CreateQueue", &request).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateQueue({name:?}) must answer 200, got {code} with {answered}"
    );
    answered
        .get("QueueUrl")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must report a url, got {answered}"))
        .to_string()
}

/// Remove the queue `url` addresses, so the identifier is one Amazon SQS's own answer named and
/// nothing holds any longer.
async fn deleted_queue(router: &MultiServiceRouter, case: &str, url: &str) {
    let (code, answered) = sqs(router, "DeleteQueue", &json!({ "QueueUrl": url })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteQueue({url:?}) must answer 200, got {code} with {answered}"
    );
}

/// The url Amazon SQS resolves `name` to, or the refusal it answered instead.
async fn resolved_queue_url(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    sqs(router, "GetQueueUrl", &json!({ "QueueName": name })).await
}

/// The `ResourcesToImport` members one mapping is sent as: the type, the logical id and the
/// single `ResourceIdentifier` entry a queue is identified by.
fn mapping(logical_id: &str, key: &str, value: &str) -> Vec<(String, String)> {
    vec![
        member("ResourcesToImport.member.1.ResourceType", QUEUE_TYPE),
        member("ResourcesToImport.member.1.LogicalResourceId", logical_id),
        member(
            "ResourcesToImport.member.1.ResourceIdentifier.entry.1.key",
            key,
        ),
        member(
            "ResourcesToImport.member.1.ResourceIdentifier.entry.1.value",
            value,
        ),
    ]
}

/// The `PhysicalResourceId` the plan reports for the change on `logical_id`.
fn planned_identifier(described: &str, logical_id: &str) -> Option<String> {
    xml_blocks(described, "ResourceChange")
        .into_iter()
        .find(|change| xml_text(change, "LogicalResourceId").as_deref() == Some(logical_id))
        .and_then(|change| xml_text(&change, "PhysicalResourceId"))
}

/// Whether Amazon SQS holds the queue a row's mapping names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The queue is there, so the plan adopts it and the stack reports it.
    ByTheService,
    /// Nothing holds the identifier, so the plan fails with the owning provider's diagnostic.
    ByNobody,
}

/// One row: the queue the mapping names and what the plan must make of it.
struct Row {
    case: &'static str,
    stack: &'static str,
    queue: &'static str,
    /// Whether the declaration states the queue's `QueueName`, or leaves the mapping as the one
    /// thing that identifies the resource — the shape a CDK import takes.
    declares_the_name: bool,
    fifo: bool,
    held: Held,
}

const ROWS: &[Row] = &[
    Row {
        case: "a live queue the template also names",
        stack: "imported-queue-named",
        queue: "imported-queue-named-queue",
        declares_the_name: true,
        fifo: false,
        held: Held::ByTheService,
    },
    Row {
        case: "a live queue identified by the mapping alone",
        stack: "imported-queue-mapped",
        queue: "imported-queue-mapped-queue",
        declares_the_name: false,
        fifo: false,
        held: Held::ByTheService,
    },
    Row {
        case: "a live FIFO queue",
        stack: "imported-queue-fifo",
        queue: "imported-queue-fifo-queue.fifo",
        declares_the_name: true,
        fifo: true,
        held: Held::ByTheService,
    },
    Row {
        case: "an identifier nothing holds, named in the template too",
        stack: "imported-queue-absent-named",
        queue: "imported-queue-absent-named-queue",
        declares_the_name: true,
        fifo: false,
        held: Held::ByNobody,
    },
    Row {
        case: "an identifier nothing holds, supplied by the mapping alone",
        stack: "imported-queue-absent-mapped",
        queue: "imported-queue-absent-mapped-queue",
        declares_the_name: false,
        fifo: false,
        held: Held::ByNobody,
    },
];

/// The template a row imports with: the queue, the `DeletionPolicy` CloudFormation requires of
/// every imported resource, and the name where the row states one.
fn template(row: &Row) -> String {
    let mut properties = serde_json::Map::new();
    if row.declares_the_name {
        properties.insert("QueueName".to_string(), json!(row.queue));
    }
    if row.fifo {
        properties.insert("FifoQueue".to_string(), json!(true));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            QUEUE_ID: {
                "Type": QUEUE_TYPE,
                "DeletionPolicy": "Retain",
                "Properties": Value::Object(properties),
            },
        },
    })
    .to_string()
}

/// The sentence CloudFormation fails an unresolvable import with, whose fixed text names the type
/// and the identifier the request supplied and nothing else.
fn not_found_reason(identifier: &str) -> String {
    format!("Resource of type '{QUEUE_TYPE}' with identifier '{identifier}' was not found.")
}

#[tokio::test]
async fn an_import_reports_the_queue_identifier_it_was_given() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_a_queue_service();
        // The identifier the request supplies is Amazon SQS's OWN answer for the queue; a row
        // whose queue nothing holds supplies the one that service answered before the queue was
        // removed again.
        let identifier = created_queue(&router, case, row.queue, row.fifo).await;
        assert!(
            identifier.starts_with(REPORTED_ROOT),
            "case {case:?}: expected Amazon SQS to report the queue under {REPORTED_ROOT}, got \
             {identifier:?}"
        );
        if row.held == Held::ByNobody {
            deleted_queue(&router, case, &identifier).await;
        }

        let (code, body) = create_change_set(
            &router,
            row.stack,
            CHANGE_SET,
            &[
                vec![
                    member("ChangeSetType", "IMPORT"),
                    member("TemplateBody", &template(row)),
                ],
                mapping(QUEUE_ID, "QueueUrl", &identifier),
            ]
            .concat(),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the import must be planned, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;
        let (code, described) = describe_change_set(&router, CHANGE_SET, Some(row.stack)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the plan must be describable, got {code} {described}"
        );

        // Whatever the identifier resolves to, the plan reports the string it was given.
        let planned = planned_identifier(&described, QUEUE_ID);
        assert_eq!(
            planned.as_deref(),
            Some(identifier.as_str()),
            "case {case:?}: expected the plan to report the identifier {identifier:?} it was \
             given, got {planned:?} in {described}"
        );

        if row.held == Held::ByNobody {
            // A resource nothing holds is none to adopt: the plan fails with the owning
            // provider's diagnostic, which names the identifier the request supplied verbatim.
            let reported = (
                xml_text(&described, "Status").unwrap_or_default(),
                xml_text(&described, "ExecutionStatus").unwrap_or_default(),
                xml_text(&described, "StatusReason").unwrap_or_default(),
            );
            let expected = (
                change_set_status::FAILED.to_string(),
                execution_status::UNAVAILABLE.to_string(),
                not_found_reason(&identifier),
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?} in {described}"
            );
            continue;
        }

        let reported = (
            xml_text(&described, "Status").unwrap_or_default(),
            xml_text(&described, "ExecutionStatus").unwrap_or_default(),
        );
        assert_eq!(
            reported,
            (
                change_set_status::CREATE_COMPLETE.to_string(),
                execution_status::AVAILABLE.to_string()
            ),
            "case {case:?}: expected the plan to be executable, got {reported:?} in {described}"
        );
        let (code, body) = execute_change_set(&router, CHANGE_SET, Some(row.stack)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the import must be executable, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        let reasons = stack_event_reasons(&router, REGION, row.stack).await;
        assert_eq!(
            reached,
            status::IMPORT_COMPLETE,
            "case {case:?}: expected the import to complete, got {reached} with {reasons:?}"
        );

        // The stack reports the resource under the identifier it adopted...
        let reported = physical_resource_id(&router, case, row.stack, QUEUE_ID).await;
        assert_eq!(
            reported, identifier,
            "case {case:?}: expected the adopted resource's physical id to be {identifier:?}, got \
             {reported:?}"
        );
        // ...and Amazon SQS still holds that same queue at that same url: the import adopted the
        // queue rather than replacing it.
        let (code, resolved) = resolved_queue_url(&router, row.queue).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetQueueUrl({:?}) to answer 200, got {code} with {resolved}",
            row.queue
        );
        let served = resolved.get("QueueUrl").and_then(Value::as_str);
        assert_eq!(
            served,
            Some(identifier.as_str()),
            "case {case:?}: expected Amazon SQS to still report the queue at {identifier:?}, got \
             {served:?}"
        );
    }
}
