// SPDX-License-Identifier: CC0-1.0

//! What AWS Context says when it refuses a CHANGE-SET request.
//!
//! Two rules, both about the text of a refusal whose status and error shape are already
//! settled elsewhere:
//!
//! 1. A change-set request addresses a change set, or the collection of them, INSIDE an
//!    agent context — the agent context it names is the container it reaches through, not
//!    the resource the call is about. When this account holds no such container the
//!    modelled 404 states that rule in one fixed sentence and interpolates NOTHING: no
//!    identifier the caller sent, no ARN it resolves to, no account and no Region. The
//!    addressed value travels in `resourceId`/`resourceType`, the members
//!    `ResourceNotFoundException` carries for it. An operation whose own resource IS the
//!    agent context answers differently — it reports the agent context it was asked about
//!    — which the last case here pins, because the two sentences share a code path.
//! 2. The refusal of an empty `operations` list names the member the request left empty
//!    and what the list holds ("The operations to write, each a `ChangeSetOperation`"),
//!    and nothing else: no count and no API operation name.
//!
//! The rows differ along what the rules generalise over: the OPERATION refused (a write
//! and a read), the FORM the request addresses the agent context in (the bare id and the
//! ARN form `AgentContextIdentifier`'s pattern also accepts), the status filter a listing
//! carries, and — for the empty list — whether the request carries a `clientToken` and an
//! `accessControlConfig` beside it.

use std::collections::BTreeMap;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AccessControlConfig, AccessControlEntry, AnyValue, ChangeSetOperation, CreateAgentContextInput,
    CreateAgentContextOutput, CreateChangeSetInput, GetAgentContextInput, ListChangeSetsInput,
    PutOperation, CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CHANGE_SET_INPUT_SCHEMA,
    GET_AGENT_CONTEXT_INPUT_SCHEMA, LIST_CHANGE_SETS_INPUT_SCHEMA,
};

use crate::context_wire::{
    expected_agent_context_arn, mapping, Wire, ACCOUNT, AGENT_CONTEXT_DOES_NOT_EXIST, REGION,
};

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent context
/// of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// The `resourceType` a refusal about an agent context carries.
///
/// Source: `smithy_query(query="shape", shape="ResourceType")` lists `agent-context` among
/// its values.
const AGENT_CONTEXT_RESOURCE_TYPE: &str = "agent-context";

/// The whole sentence an empty `operations` list is refused with.
const EMPTY_OPERATIONS: &str = "operations must hold at least one operation.";

/// `ValidationException.reason` for a field-level failure.
///
/// Source: `smithy_query(query="shape", shape="ValidationExceptionReason")` —
/// `fieldValidationFailed`, "One or more fields failed validation".
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// Every value the required `status` filter of a listing takes.
///
/// Source: `smithy_query(query="shape", shape="ChangeSetStatus")` — `values: [DRAFT,
/// PENDING, AUTHORIZED, SUPPRESSED, PUBLISHED, FAILED]`.
const STATUSES: &[&str] = &[
    "DRAFT",
    "PENDING",
    "AUTHORIZED",
    "SUPPRESSED",
    "PUBLISHED",
    "FAILED",
];

/// A `put` of a node, which "requires `nodeType`": the smallest non-empty `operations`
/// list, so a case about the agent context is never about the items.
fn put_node(node_type: &str, name: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: None,
        properties: [
            ("nodeType", node_type),
            ("nodeName", name),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), AnyValue::stringValue(value.to_string())))
        .collect(),
    })
}

/// An agent context this account holds, created over the same wire.
async fn agent_context(wire: &Wire, case: &str, name: &str) -> String {
    let connection = wire.create_connection(case, &format!("{name}-source")).await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some(name.to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    created.id
}

/// Assert one refusal of a request that reached through an agent context this account does
/// not hold: the fixed sentence, and the identifier reported through the members modelled
/// for it rather than spliced into the text.
fn assert_container_refusal(
    case: &str,
    identifier: &str,
    status: u16,
    members: &BTreeMap<String, String>,
) {
    let code = members
        .get("__type")
        .map(|value| value.rsplit('#').next().unwrap_or_default().to_string())
        .unwrap_or_default();
    let message = members.get("message").cloned().unwrap_or_default();
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            404,
            "ResourceNotFoundException",
            AGENT_CONTEXT_DOES_NOT_EXIST
        ),
        "case {case:?}: expected the modelled 404 stating {AGENT_CONTEXT_DOES_NOT_EXIST:?}, \
         got ({status}, {code:?}, {message:?})"
    );
    for leaked in [
        identifier,
        REGION,
        ACCOUNT,
        "arn:",
        &expected_agent_context_arn(identifier),
    ] {
        assert!(
            !message.contains(leaked),
            "case {case:?}: the sentence states the rule and takes no variable part, so it \
             must not carry {leaked:?}, got {message:?}"
        );
    }
    assert_eq!(
        members.get("resourceId").map(String::as_str),
        Some(identifier),
        "case {case:?}: expected resourceId to report the identifier the request sent, got {:?}",
        members.get("resourceId")
    );
    assert_eq!(
        members.get("resourceType").map(String::as_str),
        Some(AGENT_CONTEXT_RESOURCE_TYPE),
        "case {case:?}: expected resourceType to name the kind addressed, got {:?}",
        members.get("resourceType")
    );
}

/// A write to, and a listing of, the change sets of an agent context this account does not
/// hold, over both identifier forms the member accepts.
#[tokio::test]
async fn a_change_set_request_through_a_missing_agent_context_states_only_the_rule() {
    let wire = Wire::new();

    let rows: &[(&str, String)] = &[
        ("a bare id", ABSENT_AGENT_CONTEXT.to_string()),
        (
            "the ARN form",
            expected_agent_context_arn(ABSENT_AGENT_CONTEXT),
        ),
    ];

    for (form, identifier) in rows {
        let case = format!("CreateChangeSet addressing {form}");
        let (status, members) = wire
            .refused_members(
                &case,
                "CreateChangeSet",
                CREATE_CHANGE_SET_INPUT_SCHEMA,
                &CreateChangeSetInput {
                    agent_context_id: identifier.clone(),
                    operations: vec![put_node("Table", "orders")],
                    ..Default::default()
                },
            )
            .await;
        assert_container_refusal(&case, identifier, status, &members);

        // The listing carries the required `status` filter, whose value says nothing about
        // a container that does not exist: every value it takes is refused the same way.
        for status_filter in STATUSES {
            let case = format!("ListChangeSets in {status_filter} addressing {form}");
            let (status, members) = wire
                .refused_members(
                    &case,
                    "ListChangeSets",
                    LIST_CHANGE_SETS_INPUT_SCHEMA,
                    &ListChangeSetsInput {
                        agent_context_id: identifier.clone(),
                        status: (*status_filter).to_string(),
                        ..Default::default()
                    },
                )
                .await;
            assert_container_refusal(&case, identifier, status, &members);
        }
    }
}

/// An operation whose OWN addressed resource is the agent context keeps reporting the agent
/// context it was asked about: the container sentence above is not that one, and correcting
/// one must not reword the other.
#[tokio::test]
async fn a_read_of_a_missing_agent_context_still_reports_the_one_it_was_asked_about() {
    let wire = Wire::new();

    for (case, identifier) in [
        ("a bare id", ABSENT_AGENT_CONTEXT.to_string()),
        (
            "the ARN form",
            expected_agent_context_arn(ABSENT_AGENT_CONTEXT),
        ),
    ] {
        let (status, code, message) = wire
            .refused(
                case,
                "GetAgentContext",
                GET_AGENT_CONTEXT_INPUT_SCHEMA,
                &GetAgentContextInput {
                    agent_context_id: identifier.clone(),
                },
            )
            .await;
        let expected = format!(
            "Agent context not found: {}",
            expected_agent_context_arn(ABSENT_AGENT_CONTEXT)
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
        );
    }
}

/// An empty `operations` list is refused by naming the member and what it holds — over
/// requests that differ in everything else the create takes.
#[tokio::test]
async fn an_empty_operations_list_is_refused_by_naming_what_the_list_holds() {
    let wire = Wire::new();
    let case = "an agent context this account holds";
    let id = agent_context(&wire, case, "empty-operations").await;

    let rows: Vec<(&str, CreateChangeSetInput)> = vec![
        (
            "the bare id, nothing else",
            CreateChangeSetInput {
                agent_context_id: id.clone(),
                operations: Vec::new(),
                ..Default::default()
            },
        ),
        (
            "the ARN form",
            CreateChangeSetInput {
                agent_context_id: expected_agent_context_arn(&id),
                operations: Vec::new(),
                ..Default::default()
            },
        ),
        (
            "an idempotency token beside it",
            CreateChangeSetInput {
                agent_context_id: id.clone(),
                operations: Vec::new(),
                client_token: Some("empty-operations-token".to_string()),
                ..Default::default()
            },
        ),
        (
            "an accessControlConfig beside it",
            CreateChangeSetInput {
                agent_context_id: id.clone(),
                operations: Vec::new(),
                access_control_config: Some(AccessControlConfig {
                    access_control_list: Some(vec![AccessControlEntry {
                        access: "ALLOW".to_string(),
                        principal_id: "*".to_string(),
                        principal_type: None,
                    }]),
                }),
                ..Default::default()
            },
        ),
    ];

    for (case, input) in rows {
        let (status, members) = wire
            .refused_members(
                case,
                "CreateChangeSet",
                CREATE_CHANGE_SET_INPUT_SCHEMA,
                &input,
            )
            .await;
        let code = members
            .get("__type")
            .map(|value| value.rsplit('#').next().unwrap_or_default().to_string())
            .unwrap_or_default();
        let message = members.get("message").cloned().unwrap_or_default();
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", EMPTY_OPERATIONS),
            "case {case:?}: expected the modelled 400 stating {EMPTY_OPERATIONS:?}, got \
             ({status}, {code:?}, {message:?})"
        );
        // The rule is about the member and what it holds: the API operation, the count and
        // the agent context the request addressed are no part of the sentence.
        for leaked in ["CreateChangeSet", "1 entry", input.agent_context_id.as_str()] {
            assert!(
                !message.contains(leaked),
                "case {case:?}: the sentence names the member and its items only, so it must \
                 not carry {leaked:?}, got {message:?}"
            );
        }
        assert_eq!(
            members.get("reason").map(String::as_str),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the field-validation reason, got {:?}",
            members.get("reason")
        );
    }
}
