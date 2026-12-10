// SPDX-License-Identifier: CC0-1.0

//! Every enum-valued member this service ANSWERS carries a value the model names.
//!
//! RULE: wherever a response member's modelled target is an enum shape, the string the
//! service answers there is one of the values that enum declares — at every depth of the
//! answered document, for every operation that answers one; the one exception is the
//! member whose served set this service documents as wider than the model's, which may
//! also carry a value of that documented set.
//!
//! The handlers write most of those strings themselves rather than echoing the request
//! (the status and identity management type of a new instance, the status and type of a
//! queue, the type, state and status of each flow an instance is born with, the days its
//! hours of operation cover, the storage type of a configuration read back, the channel
//! and initiation method of a started contact, the unit a real-time metric is reported
//! in), so an enum value that is renamed or retired leaves a handler answering a string
//! no client's enum can read.
//!
//! The rule is worth a suite of its own because nothing in a compile says so: the model's
//! value lists are rendered into plain `&[&str]` constants, and the strings the handlers
//! answer are written beside the records they project. A model whose enum drops a value a
//! handler still writes builds, and every other suite — which compares an answer against
//! what the same code stored — passes.
//!
//! The table is the MODEL: each row sends one implemented operation, and the document it
//! answers is walked against that operation's own output shape, so every enum-typed
//! member at any depth is checked and a refreshed snapshot extends the check with no edit
//! here. The rows span the service's resource planes (the instance and its attributes, its
//! flows, its queues, its hours of operation, its storage configurations, its phone
//! numbers, its contacts and its real-time metrics), reads and writes, single-resource
//! reads and paginated list projections, and resources the instance is born with as well
//! as resources a request created.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{connect_managed, Connect, FLOW_CONTENT};

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the enum values come from the model rather than from a copy of them.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-connect-amazonconnectservice.json"
));

/// The namespace every shape of this service is declared in.
const NAMESPACE: &str = "com.amazonaws.connect#";

/// The shape id of a Smithy string enum, and the trait carrying one member's wire value.
const ENUM_TYPE: &str = "enum";
/// See [`ENUM_TYPE`].
const ENUM_VALUE_TRAIT: &str = "smithy.api#enumValue";

/// The one enum whose SERVED set this service documents as wider than the model's: an
/// instance reports the feature toggles AWS answers for it beside the modelled ones
/// (`state::INSTANCE_ATTRIBUTE_TYPES_BEYOND_THE_MODEL`, which says why), so the values of
/// that list are served for this shape as well as the enum's own.
const INSTANCE_ATTRIBUTE_TYPE: &str = "com.amazonaws.connect#InstanceAttributeType";

/// Whether `carried` is one of the values this service serves for `shape_id` beyond the
/// ones the model names — the documented set above, and nothing else.
fn served_beyond_the_model(shape_id: &str, carried: &str) -> bool {
    shape_id == INSTANCE_ATTRIBUTE_TYPE
        && connect_state::INSTANCE_ATTRIBUTE_TYPES_BEYOND_THE_MODEL.contains(&carried)
}

/// The model snapshot, with the wire values of every string enum it declares.
struct Model {
    /// The snapshot's whole `shapes` object, indexed by shape id.
    shapes: Value,
    /// The values each `enum` shape declares, by shape id.
    enums: BTreeMap<String, BTreeSet<String>>,
}

impl Model {
    /// The snapshot, parsed once.
    fn parse() -> Self {
        let parsed: Value = serde_json::from_str(SNAPSHOT).expect("the model snapshot parses");
        let shapes = parsed["shapes"].clone();
        let declared = shapes
            .as_object()
            .expect("the snapshot carries a shapes object");
        let mut enums: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (id, shape) in declared {
            if shape["type"] != ENUM_TYPE {
                continue;
            }
            let values = shape["members"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(member, declared)| {
                    declared["traits"][ENUM_VALUE_TRAIT]
                        .as_str()
                        .unwrap_or(member.as_str())
                        .to_string()
                })
                .collect();
            enums.insert(id.clone(), values);
        }
        Self { shapes, enums }
    }

    /// The shape `operation` answers with, as the snapshot binds it.
    fn output_of(&self, operation: &str) -> &str {
        let shape = self
            .shapes
            .get(format!("{NAMESPACE}{operation}"))
            .unwrap_or_else(|| panic!("the snapshot declares {operation}"));
        shape["output"]["target"]
            .as_str()
            .unwrap_or_else(|| panic!("{operation} names an output shape"))
    }

    /// Walk `answered` against the shape `shape_id`, asserting every enum-typed member it
    /// carries — at any depth, through structures, unions, lists and maps — is a value
    /// that member's own enum names. A member the shape does not declare is left alone:
    /// which members an answer may carry is another rule's business.
    fn walk(&self, shape_id: &str, answered: &Value, path: &str, case: &str) {
        let Some(shape) = self.shapes.get(shape_id) else {
            return;
        };
        match shape["type"].as_str().unwrap_or_default() {
            "structure" | "union" => {
                for (member, carried) in answered.as_object().into_iter().flatten() {
                    let Some(target) = shape["members"][member]["target"].as_str() else {
                        continue;
                    };
                    self.walk(target, carried, &format!("{path}.{member}"), case);
                }
            }
            "list" | "set" => {
                let Some(target) = shape["member"]["target"].as_str() else {
                    return;
                };
                for (index, item) in answered.as_array().into_iter().flatten().enumerate() {
                    self.walk(target, item, &format!("{path}[{index}]"), case);
                }
            }
            "map" => {
                let Some(target) = shape["value"]["target"].as_str() else {
                    return;
                };
                for (key, carried) in answered.as_object().into_iter().flatten() {
                    self.walk(target, carried, &format!("{path}.{key}"), case);
                }
            }
            _ => {
                let Some(declared) = self.enums.get(shape_id) else {
                    return;
                };
                let Some(carried) = answered.as_str() else {
                    return;
                };
                assert!(
                    declared.contains(carried) || served_beyond_the_model(shape_id, carried),
                    "case {case:?}: {path} answers {carried:?}, which {} does not name; it \
                     names {declared:?}",
                    short(shape_id)
                );
            }
        }
    }
}

/// A shape id without its namespace, for a failure message that reads.
fn short(shape_id: &str) -> &str {
    shape_id.rsplit('#').next().unwrap_or(shape_id)
}

/// One answered row: the case it stands for, the operation that answered it, and the
/// document it answered.
struct Answered {
    case: String,
    operation: &'static str,
    body: Value,
}

impl Connect {
    /// Send one row and keep what it answered, asserting the operation served it: a row
    /// that was refused carries no projection to check.
    async fn answered(
        &self,
        case: &str,
        operation: &'static str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> Answered {
        let answer = self.send_answer(method, uri, body).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: {operation} answers 200, got {} {}",
            answer.status, answer.body
        );
        Answered {
            case: case.to_string(),
            operation,
            body: answer.body,
        }
    }
}

/// One member of a listed summary, as a string.
fn first(list: &Value, member: &str, case: &str) -> String {
    list[0][member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the list reports a {member}, got {list}"))
        .to_string()
}

/// Every row of the table: one instance, the inventory it is born with, the resources a
/// request adds to it, and the reads and reports that project them all.
async fn answers(connect: &Connect) -> Vec<Answered> {
    let mut rows: Vec<Answered> = Vec::new();
    let mut keep = |row: Answered| -> Value {
        let body = row.body.clone();
        rows.push(row);
        body
    };

    // The instance plane: a create, the two reads that project the record it stored, and
    // the attribute inventory it is born with.
    let created = keep(
        connect
            .answered(
                "a created instance",
                "CreateInstance",
                "PUT",
                "/instance",
                Some(connect_managed("answered-enum-values")),
            )
            .await,
    );
    let instance_id = created["Id"]
        .as_str()
        .expect("CreateInstance answers an Id")
        .to_string();
    keep(
        connect
            .answered(
                "the instance read back",
                "DescribeInstance",
                "GET",
                &format!("/instance/{instance_id}"),
                None,
            )
            .await,
    );
    keep(
        connect
            .answered(
                "the instance in the account's list",
                "ListInstances",
                "GET",
                "/instance",
                None,
            )
            .await,
    );
    let attributes = keep(
        connect
            .answered(
                "the attributes the instance is born with",
                "ListInstanceAttributes",
                "GET",
                &format!("/instance/{instance_id}/attributes"),
                None,
            )
            .await,
    );
    let attribute_type = first(
        &attributes["Attributes"],
        "AttributeType",
        "the attributes the instance is born with",
    );
    keep(
        connect
            .answered(
                "one attribute read on its own",
                "DescribeInstanceAttribute",
                "GET",
                &format!("/instance/{instance_id}/attribute/{attribute_type}"),
                None,
            )
            .await,
    );

    // The flows the instance is born with, and one a request adds: the summary projection
    // and the single-flow read of each.
    let born_flows = keep(
        connect
            .answered(
                "the flows the instance is born with",
                "ListContactFlows",
                "GET",
                &format!("/contact-flows-summary/{instance_id}"),
                None,
            )
            .await,
    );
    let born_flow_id = first(
        &born_flows["ContactFlowSummaryList"],
        "Id",
        "the flows the instance is born with",
    );
    keep(
        connect
            .answered(
                "a flow the instance was born with, read back",
                "DescribeContactFlow",
                "GET",
                &format!("/contact-flows/{instance_id}/{born_flow_id}"),
                None,
            )
            .await,
    );
    let created_flow = keep(
        connect
            .answered(
                "a created flow of another type",
                "CreateContactFlow",
                "PUT",
                &format!("/contact-flows/{instance_id}"),
                Some(json!({
                    "Name": "answered enum values",
                    "Type": "AGENT_WHISPER",
                    "Content": FLOW_CONTENT,
                })),
            )
            .await,
    );
    let created_flow_id = created_flow["ContactFlowId"]
        .as_str()
        .expect("CreateContactFlow answers a ContactFlowId")
        .to_string();
    keep(
        connect
            .answered(
                "the created flow read back",
                "DescribeContactFlow",
                "GET",
                &format!("/contact-flows/{instance_id}/{created_flow_id}"),
                None,
            )
            .await,
    );

    // The hours of operation the instance is born with, which the created queue below
    // hangs off.
    let born_hours = keep(
        connect
            .answered(
                "the hours of operation the instance is born with",
                "ListHoursOfOperations",
                "GET",
                &format!("/hours-of-operations-summary/{instance_id}"),
                None,
            )
            .await,
    );
    let hours_id = first(
        &born_hours["HoursOfOperationSummaryList"],
        "Id",
        "the hours of operation the instance is born with",
    );
    keep(
        connect
            .answered(
                "those hours of operation read back",
                "DescribeHoursOfOperation",
                "GET",
                &format!("/hours-of-operations/{instance_id}/{hours_id}"),
                None,
            )
            .await,
    );

    // The queue plane: the queue the instance is born with and one a request created.
    let born_queues = keep(
        connect
            .answered(
                "the queues the instance is born with",
                "ListQueues",
                "GET",
                &format!("/queues-summary/{instance_id}"),
                None,
            )
            .await,
    );
    let born_queue_id = first(
        &born_queues["QueueSummaryList"],
        "Id",
        "the queues the instance is born with",
    );
    keep(
        connect
            .answered(
                "the queue the instance was born with, read back",
                "DescribeQueue",
                "GET",
                &format!("/queues/{instance_id}/{born_queue_id}"),
                None,
            )
            .await,
    );
    let created_queue = keep(
        connect
            .answered(
                "a created queue",
                "CreateQueue",
                "PUT",
                &format!("/queues/{instance_id}"),
                Some(json!({
                    "Name": "answered enum values",
                    "HoursOfOperationId": hours_id,
                })),
            )
            .await,
    );
    let created_queue_id = created_queue["QueueId"]
        .as_str()
        .expect("CreateQueue answers a QueueId")
        .to_string();
    keep(
        connect
            .answered(
                "the created queue read back",
                "DescribeQueue",
                "GET",
                &format!("/queues/{instance_id}/{created_queue_id}"),
                None,
            )
            .await,
    );

    // A storage configuration: a nested structure whose own members are enum-typed, read
    // back on its own and in the list projection.
    let associated = keep(
        connect
            .answered(
                "an associated storage configuration",
                "AssociateInstanceStorageConfig",
                "PUT",
                &format!("/instance/{instance_id}/storage-config"),
                Some(json!({
                    "ResourceType": "CHAT_TRANSCRIPTS",
                    "StorageConfig": {
                        "StorageType": "S3",
                        "S3Config": {
                            "BucketName": "connect-answered-enum-values",
                            "BucketPrefix": "chat-transcripts",
                            "EncryptionConfig": {
                                "EncryptionType": "KMS",
                                "KeyId": "arn:aws:kms:us-east-1:000000000000:key/answered",
                            },
                        },
                    },
                })),
            )
            .await,
    );
    let association_id = associated["AssociationId"]
        .as_str()
        .expect("AssociateInstanceStorageConfig answers an AssociationId")
        .to_string();
    keep(
        connect
            .answered(
                "that storage configuration read back",
                "DescribeInstanceStorageConfig",
                "GET",
                &format!(
                    "/instance/{instance_id}/storage-config/{association_id}\
                     ?resourceType=CHAT_TRANSCRIPTS"
                ),
                None,
            )
            .await,
    );
    keep(
        connect
            .answered(
                "the instance's storage configurations",
                "ListInstanceStorageConfigs",
                "GET",
                &format!("/instance/{instance_id}/storage-configs?resourceType=CHAT_TRANSCRIPTS"),
                None,
            )
            .await,
    );

    // The phone number plane: the inventory a search advertises, the claim that takes one
    // out of it, and the two reads of the claim.
    let available = keep(
        connect
            .answered(
                "the numbers the inventory advertises",
                "SearchAvailablePhoneNumbers",
                "POST",
                "/phone-number/search-available",
                Some(json!({
                    "InstanceId": instance_id,
                    "PhoneNumberCountryCode": "US",
                    "PhoneNumberType": "TOLL_FREE",
                })),
            )
            .await,
    );
    let number = first(
        &available["AvailableNumbersList"],
        "PhoneNumber",
        "the numbers the inventory advertises",
    );
    let claimed = keep(
        connect
            .answered(
                "a claimed number",
                "ClaimPhoneNumber",
                "POST",
                "/phone-number/claim",
                Some(json!({ "InstanceId": instance_id, "PhoneNumber": number })),
            )
            .await,
    );
    let phone_number_id = claimed["PhoneNumberId"]
        .as_str()
        .expect("ClaimPhoneNumber answers a PhoneNumberId")
        .to_string();
    keep(
        connect
            .answered(
                "the claim read back",
                "DescribePhoneNumber",
                "GET",
                &format!("/phone-number/{phone_number_id}"),
                None,
            )
            .await,
    );
    // The contact plane: both channels this service starts a contact on, each read back,
    // and the real-time report counted off the one still waiting.
    let inbound_flows = keep(
        connect
            .answered(
                "the instance's inbound flows",
                "ListContactFlows",
                "GET",
                &format!("/contact-flows-summary/{instance_id}?contactFlowTypes=CONTACT_FLOW"),
                None,
            )
            .await,
    );
    let inbound_flow_id = first(
        &inbound_flows["ContactFlowSummaryList"],
        "Id",
        "the instance's inbound flows",
    );
    let chat = keep(
        connect
            .answered(
                "a chat contact",
                "StartChatContact",
                "PUT",
                "/contact/chat",
                Some(json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": inbound_flow_id,
                    "ParticipantDetails": { "DisplayName": "answered enum values" },
                })),
            )
            .await,
    );
    let chat_contact_id = chat["ContactId"]
        .as_str()
        .expect("StartChatContact answers a ContactId")
        .to_string();
    keep(
        connect
            .answered(
                "the chat contact read back",
                "DescribeContact",
                "GET",
                &format!("/contacts/{instance_id}/{chat_contact_id}"),
                None,
            )
            .await,
    );
    let task = keep(
        connect
            .answered(
                "a task contact",
                "StartTaskContact",
                "PUT",
                "/contact/task",
                Some(json!({
                    "InstanceId": instance_id,
                    "Name": "answered enum values",
                    "ContactFlowId": inbound_flow_id,
                })),
            )
            .await,
    );
    let task_contact_id = task["ContactId"]
        .as_str()
        .expect("StartTaskContact answers a ContactId")
        .to_string();
    keep(
        connect
            .answered(
                "the task contact read back",
                "DescribeContact",
                "GET",
                &format!("/contacts/{instance_id}/{task_contact_id}"),
                None,
            )
            .await,
    );
    keep(
        connect
            .answered(
                "the real-time report of the waiting contacts",
                "GetCurrentMetricData",
                "POST",
                &format!("/metrics/current/{instance_id}"),
                Some(json!({
                    "Filters": { "Queues": [born_queue_id] },
                    "Groupings": ["QUEUE"],
                    "CurrentMetrics": [
                        { "Name": "CONTACTS_IN_QUEUE", "Unit": "COUNT" },
                        { "Name": "OLDEST_CONTACT_AGE", "Unit": "SECONDS" },
                    ],
                })),
            )
            .await,
    );

    rows
}

/// RULE: every enum-typed member of every answered document carries a value the model's
/// own enum names.
#[tokio::test]
async fn every_answered_enum_member_is_a_modelled_value() {
    let model = Model::parse();
    assert!(
        model.enums.len() > 1,
        "the snapshot declares enums to check against, got {}",
        model.enums.len()
    );

    let connect = Connect::new();
    let rows = answers(&connect).await;
    assert!(
        rows.len() > 15,
        "the table spans the service's planes, got {} rows",
        rows.len()
    );

    for row in &rows {
        model.walk(
            model.output_of(row.operation),
            &row.body,
            row.operation,
            &row.case,
        );
    }
}

/// The discriminator for the rule above: the walk REFUSES a value the model does not
/// name, so a row that passes cannot be passing because the walk looks at nothing.
///
/// The rows differ along where the offending value sits in the document — a member of the
/// answered structure, a member of a nested one, and an entry of a list — and each is
/// paired with the value the model does name in the same place.
#[test]
fn the_walk_refuses_a_value_the_model_does_not_name() {
    let model = Model::parse();
    let absent = "NOT-A-MODELLED-VALUE";

    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "a member of the answered structure",
            "DescribeInstanceAttribute",
            json!({ "Attribute": { "AttributeType": "INBOUND_CALLS", "Value": "true" } }),
            json!({ "Attribute": { "AttributeType": absent, "Value": "true" } }),
        ),
        (
            "a member of a nested structure",
            "DescribeQueue",
            json!({ "Queue": { "Status": "ENABLED" } }),
            json!({ "Queue": { "Status": absent } }),
        ),
        (
            "an entry of a list",
            "ListContactFlows",
            json!({ "ContactFlowSummaryList": [{ "ContactFlowType": "AGENT_HOLD" }] }),
            json!({ "ContactFlowSummaryList": [{ "ContactFlowType": absent }] }),
        ),
    ];

    for (case, operation, modelled, unmodelled) in rows {
        let output = model.output_of(operation);
        model.walk(output, &modelled, operation, case);

        let previous = panic::take_hook();
        panic::set_hook(Box::new(|_| {}));
        let refused = panic::catch_unwind(AssertUnwindSafe(|| {
            model.walk(output, &unmodelled, operation, case);
        }));
        panic::set_hook(previous);
        assert!(
            refused.is_err(),
            "case {case:?}: the walk refuses {unmodelled} on {operation}, got no failure"
        );
    }
}
