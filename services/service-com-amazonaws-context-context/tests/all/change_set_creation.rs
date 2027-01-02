// SPDX-License-Identifier: CC0-1.0

//! What `CreateChangeSet` writes, and what it refuses.
//!
//! The rule, from the operation's own doc: it "Proposes a change to an agent
//! context, as ChangeSetOperation items (the same items that ListChangeSetOperations
//! returns), each setting one of `put`, `update`, or `delete`" — so the call
//! persists one change set under the agent context the request addresses, carrying
//! the items the request sent, and answers the change set's own id, the access
//! control its content is readable under and the status its evaluation against that
//! agent context's curation policies reached: "PENDING (held for curator review) or
//! PUBLISHED (applied)". Every member of that answer is read back through
//! `GetChangeSet`, which projects the SAME stored record, so the two can never
//! disagree.
//!
//! The rows differ along what the rule generalises over: which member of
//! `ChangeSetOperation` an item sets, whether it names a node or an edge, how many
//! items the write carries (both published bounds, and one past each), the access
//! control list the content is written under, the form the request addresses the
//! agent context in, and whether the agent context enforces a curation policy.

use std::collections::HashMap;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AccessControlConfig, AccessControlEntry, AnyValue, ChangeSetOperation, CreateAgentContextInput,
    CreateAgentContextOutput, CreateChangeSetInput, CreateChangeSetOutput,
    CreateCurationPolicyInput, CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, DeleteOperation, EdgeIdentifier, Entity, GetChangeSetInput,
    GetChangeSetOutput, PutOperation, UpdateOperation, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CHANGE_SET_INPUT_SCHEMA, CREATE_CURATION_POLICY_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA, GET_CHANGE_SET_INPUT_SCHEMA,
};

use crate::context_wire::{
    expected_agent_context_arn, mapping, seconds, Wire, AGENT_CONTEXT_DOES_NOT_EXIST,
};

/// `ChangeSetStatus`: "AWS Context applied the change set. This status is final."
const PUBLISHED: &str = "PUBLISHED";

/// `ChangeSetStatus`: "Held for review as a curation proposal."
const PENDING: &str = "PENDING";

/// `AccessControl`: "None of these restrictions applies."
const NO_ACL: &str = "NO_ACL";

/// `AccessControl`: "Some callers can't read the content."
const ACL_RESTRICTED: &str = "ACL_RESTRICTED";

/// The `Activity` `generatedBy`'s own doc gives a change set a `CreateChangeSet`
/// call made: "one that a CreateChangeSet call makes carries DIRECT_MODIFICATION".
const DIRECT_MODIFICATION: &str = "DIRECT_MODIFICATION";

/// The `changeSetVersion` a created change set reports, from
/// `ChangeSetVersionInteger`'s own `@range(min: 1)`.
const FIRST_VERSION: i32 = 1;

/// The largest `operations` list the member admits: "The operations to write … from
/// 1 to 1,000", whose shape is `@length(min: 0, max: 1000)`.
const MAX_OPERATIONS: usize = 1_000;

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent
/// context of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as
/// a Cedar policy document".
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// A property map, written as the pairs an item carries.
fn properties(pairs: &[(&str, &str)]) -> HashMap<String, AnyValue> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), AnyValue::stringValue(value.to_string())))
        .collect()
}

/// A `put` of a NODE: "A node needs no `entity`", and it "requires `nodeType`".
fn put_node(node_type: &str, name: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: None,
        properties: properties(&[("nodeType", node_type), ("nodeName", name)]),
    })
}

/// A `put` of an EDGE: "Names the edge to write in `entity.edgeId`", with its type
/// in `properties.edgeType`.
fn put_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        })),
        properties: properties(&[("edgeType", edge_type)]),
    })
}

/// An `update` of a node, which "merges into the stored node".
fn update_node(node_id: &str, pairs: &[(&str, &str)]) -> ChangeSetOperation {
    ChangeSetOperation::Update(UpdateOperation {
        entity: Entity::nodeId(node_id.to_string()),
        properties: properties(pairs),
    })
}

/// A `delete` of a node, whose "properties" the service "ignores … on input".
fn delete_node(node_id: &str) -> ChangeSetOperation {
    ChangeSetOperation::Delete(DeleteOperation {
        entity: Entity::nodeId(node_id.to_string()),
        properties: None,
    })
}

/// A `delete` of an edge, which "requires `edgeType`, which with the two node IDs
/// names the edge".
fn delete_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Delete(DeleteOperation {
        entity: Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        }),
        properties: Some(properties(&[("edgeType", edge_type)])),
    })
}

/// An `accessControlConfig` carrying `entries`.
fn access_control(entries: Option<Vec<(&str, &str)>>) -> AccessControlConfig {
    AccessControlConfig {
        access_control_list: entries.map(|entries| {
            entries
                .into_iter()
                .map(|(access, principal_id)| AccessControlEntry {
                    access: access.to_string(),
                    principal_id: principal_id.to_string(),
                    principal_type: (principal_id != "*").then(|| "USER".to_string()),
                })
                .collect()
        }),
    }
}

/// A `CreateChangeSet` request over `agent_context_id` carrying `operations`.
fn write(agent_context_id: &str, operations: Vec<ChangeSetOperation>) -> CreateChangeSetInput {
    CreateChangeSetInput {
        agent_context_id: agent_context_id.to_string(),
        operations,
        ..Default::default()
    }
}

/// An agent context this account holds, created over the same wire, enforcing the
/// curation policies `curation_policy_ids` names.
async fn agent_context(
    wire: &Wire,
    case: &str,
    name: &str,
    curation_policy_ids: Option<Vec<String>>,
) -> String {
    let connection = wire.create_connection(case, &format!("{name}-source")).await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some(name.to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                curation_policy_ids,
                ..Default::default()
            },
            200,
        )
        .await;
    created.id
}

/// `CreateChangeSet` over `input`, which must be served.
async fn create(wire: &Wire, case: &str, input: &CreateChangeSetInput) -> CreateChangeSetOutput {
    wire.served(
        case,
        "CreateChangeSet",
        CREATE_CHANGE_SET_INPUT_SCHEMA,
        input,
        200,
    )
    .await
}

/// `GetChangeSet` on one change set of one agent context, which must be served.
async fn read(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> GetChangeSetOutput {
    wire.served(
        case,
        "GetChangeSet",
        GET_CHANGE_SET_INPUT_SCHEMA,
        &GetChangeSetInput {
            agent_context_id: agent_context_id.to_string(),
            change_set_id: change_set_id.to_string(),
        },
        200,
    )
    .await
}

/// A curation policy this account holds, published (ACTIVE) when `publish` is set
/// and left an unpublished draft otherwise.
async fn curation_policy(wire: &Wire, case: &str, name: &str, publish: bool) -> String {
    let created: CreateCurationPolicyOutput = wire
        .served(
            case,
            "CreateCurationPolicy",
            CREATE_CURATION_POLICY_INPUT_SCHEMA,
            &CreateCurationPolicyInput {
                name: name.to_string(),
                policy_document: POLICY_DOCUMENT.to_string(),
                ..Default::default()
            },
            200,
        )
        .await;
    if publish {
        let _: CreateCurationPolicyVersionOutput = wire
            .served(
                case,
                "CreateCurationPolicyVersion",
                CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
                &CreateCurationPolicyVersionInput {
                    curation_policy_id: created.id.clone(),
                    revision_id: created.revision_id.clone(),
                    client_token: None,
                },
                200,
            )
            .await;
    }
    created.id
}

#[tokio::test]
async fn a_created_change_set_reads_back_as_the_change_set_the_write_proposed() {
    let wire = Wire::new();
    let agent_context_id = agent_context(&wire, "round trip", "round-trip", None).await;

    // Every shape an item can take, and both published bounds of how many a write
    // carries: one item, and the thousand the member admits.
    let mut many = Vec::with_capacity(MAX_OPERATIONS);
    for index in 0..MAX_OPERATIONS {
        many.push(put_node("Table", &format!("table-{index}")));
    }
    let rows: Vec<(&str, Vec<ChangeSetOperation>)> = vec![
        ("one node put", vec![put_node("Table", "orders")]),
        (
            "one edge put",
            vec![put_edge("table/orders", "column/id", "HAS_COLUMN")],
        ),
        (
            "one node update",
            vec![update_node("table/orders", &[("description", "orders")])],
        ),
        (
            "one edge update",
            vec![ChangeSetOperation::Update(UpdateOperation {
                entity: Entity::edgeId(EdgeIdentifier {
                    from: "table/orders".to_string(),
                    to: "column/id".to_string(),
                }),
                properties: properties(&[("edgeType", "HAS_COLUMN")]),
            })],
        ),
        ("one node delete", vec![delete_node("table/orders")]),
        (
            "one edge delete",
            vec![delete_edge("table/orders", "column/id", "HAS_COLUMN")],
        ),
        (
            "every member of the union at once",
            vec![
                put_node("Table", "orders"),
                put_edge("table/orders", "column/id", "HAS_COLUMN"),
                update_node("table/customers", &[("description", "customers")]),
                delete_node("table/legacy"),
                delete_edge("table/legacy", "column/id", "HAS_COLUMN"),
            ],
        ),
        ("the largest write the member admits", many),
    ];

    for (case, operations) in rows {
        let created = create(&wire, case, &write(&agent_context_id, operations)).await;

        assert!(
            !created.id.is_empty(),
            "case {case:?}: the create must answer the change set's id, got {:?}",
            created.id
        );
        assert_eq!(
            created.status, PUBLISHED,
            "case {case:?}: an agent context enforcing no curation policy applies the \
             change, so the status must be {PUBLISHED}, got {:?}",
            created.status
        );
        assert_eq!(
            created.access_control.as_deref(),
            Some(NO_ACL),
            "case {case:?}: a write with no accessControlConfig restricts nobody, so the \
             access control must be {NO_ACL}, got {:?}",
            created.access_control
        );

        // The same record, read back through the operation that reports a change
        // set's metadata.
        let read_back = read(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            read_back.id, created.id,
            "case {case:?}: the read must report the change set the create minted, got {:?}",
            read_back.id
        );
        assert_eq!(
            read_back.agent_context_id, agent_context_id,
            "case {case:?}: the change set belongs to the agent context the write \
             addressed, got {:?}",
            read_back.agent_context_id
        );
        assert_eq!(
            read_back.status, created.status,
            "case {case:?}: the read and the create project one record, got {:?} and {:?}",
            read_back.status, created.status
        );
        assert_eq!(
            read_back.access_control, created.access_control,
            "case {case:?}: the read and the create project one record, got {:?} and {:?}",
            read_back.access_control, created.access_control
        );
        assert_eq!(
            read_back.generated_by.as_deref(),
            Some(DIRECT_MODIFICATION),
            "case {case:?}: a change set a CreateChangeSet call makes carries \
             {DIRECT_MODIFICATION}, got {:?}",
            read_back.generated_by
        );
        assert_eq!(
            read_back.change_set_version, FIRST_VERSION,
            "case {case:?}: a change set the create just minted stands at version \
             {FIRST_VERSION}, got {}",
            read_back.change_set_version
        );
        assert_eq!(
            seconds(read_back.created_at),
            seconds(read_back.updated_at),
            "case {case:?}: updatedAt is createdAt until the change set changes, got {:?} \
             and {:?}",
            read_back.created_at,
            read_back.updated_at
        );
        assert!(
            read_back.connection_arn.is_none(),
            "case {case:?}: connectionArn is \"Absent for a change that no connection \
             produced, such as a direct CreateChangeSet call\", got {:?}",
            read_back.connection_arn
        );
    }
}

#[tokio::test]
async fn the_access_control_a_change_set_carries_is_read_off_the_requested_list() {
    let wire = Wire::new();
    let agent_context_id = agent_context(&wire, "access control", "acl", None).await;

    // "Deny wins … Otherwise a reader matched by an ALLOW entry is allowed. Every
    // other reader is denied", so every caller can read the content only when the
    // list allows every reader (`*`) and denies none.
    let rows: Vec<(&str, Option<AccessControlConfig>, &str)> = vec![
        ("no accessControlConfig", None, NO_ACL),
        (
            "every reader allowed",
            Some(access_control(Some(vec![("ALLOW", "*")]))),
            NO_ACL,
        ),
        (
            "one user allowed",
            Some(access_control(Some(vec![("ALLOW", "user-1")]))),
            ACL_RESTRICTED,
        ),
        (
            "every reader allowed but one denied",
            Some(access_control(Some(vec![
                ("ALLOW", "*"),
                ("DENY", "user-1"),
            ]))),
            ACL_RESTRICTED,
        ),
        (
            "every reader denied",
            Some(access_control(Some(vec![("DENY", "*")]))),
            ACL_RESTRICTED,
        ),
        (
            "an empty list",
            Some(access_control(Some(Vec::new()))),
            ACL_RESTRICTED,
        ),
        ("an absent list", Some(access_control(None)), ACL_RESTRICTED),
    ];

    for (case, config, expected) in rows {
        let created = create(
            &wire,
            case,
            &CreateChangeSetInput {
                access_control_config: config,
                ..write(&agent_context_id, vec![put_node("Table", "orders")])
            },
        )
        .await;
        assert_eq!(
            created.access_control.as_deref(),
            Some(expected),
            "case {case:?}: expected access control {expected}, got {:?}",
            created.access_control
        );
        let read_back = read(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            read_back.access_control.as_deref(),
            Some(expected),
            "case {case:?}: the read must report the stored access control {expected}, got {:?}",
            read_back.access_control
        );
    }
}

#[tokio::test]
async fn a_write_the_documented_rules_admit_is_served() {
    let wire = Wire::new();
    let agent_context_id = agent_context(&wire, "admitted", "admitted", None).await;

    let rows: Vec<(&str, CreateChangeSetInput)> = vec![
        (
            "two node puts name no entity, so neither can collide",
            write(
                &agent_context_id,
                vec![put_node("Table", "orders"), put_node("Table", "customers")],
            ),
        ),
        (
            "two edges between one pair of nodes, of different types",
            write(
                &agent_context_id,
                vec![
                    put_edge("table/orders", "table/customers", "HAS_COLUMN"),
                    put_edge("table/orders", "table/customers", "REFERENCES"),
                ],
            ),
        ),
        (
            "an update carries neither type, because it merges into what is stored",
            write(
                &agent_context_id,
                vec![update_node("table/orders", &[("description", "orders")])],
            ),
        ),
        (
            "a node delete, whose properties the service ignores on input",
            write(
                &agent_context_id,
                vec![ChangeSetOperation::Delete(DeleteOperation {
                    entity: Entity::nodeId("table/orders".to_string()),
                    properties: Some(properties(&[("nodeType", "Table")])),
                })],
            ),
        ),
        (
            "an accessControlConfig on a change set that also writes",
            CreateChangeSetInput {
                access_control_config: Some(access_control(Some(vec![("ALLOW", "*")]))),
                ..write(
                    &agent_context_id,
                    vec![put_node("Table", "orders"), delete_node("table/legacy")],
                )
            },
        ),
        (
            "the agent context addressed by its ARN",
            write(
                &expected_agent_context_arn(&agent_context_id),
                vec![put_node("Table", "orders")],
            ),
        ),
    ];

    for (case, input) in rows {
        let created = create(&wire, case, &input).await;
        let read_back = read(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            read_back.id, created.id,
            "case {case:?}: the write must be readable back under the agent context it \
             addressed, got {:?}",
            read_back.id
        );
    }
}

#[tokio::test]
async fn a_write_outside_the_documented_rules_is_refused() {
    let wire = Wire::new();
    let agent_context_id = agent_context(&wire, "refusals", "refusals", None).await;

    // One item past the thousand the member admits, which the modelled constraint
    // itself refuses before the handler runs.
    let mut past_the_bound = Vec::with_capacity(MAX_OPERATIONS + 1);
    for index in 0..=MAX_OPERATIONS {
        past_the_bound.push(put_node("Table", &format!("table-{index}")));
    }

    let rows: Vec<(&str, CreateChangeSetInput, &str)> = vec![
        (
            "an empty list of operations",
            write(&agent_context_id, Vec::new()),
            "operations",
        ),
        (
            "one item past the largest write the member admits",
            write(&agent_context_id, past_the_bound),
            "operations",
        ),
        (
            "the same node named twice",
            write(
                &agent_context_id,
                vec![
                    update_node("table/orders", &[("description", "orders")]),
                    update_node("table/orders", &[("description", "again")]),
                ],
            ),
            "names an entity",
        ),
        (
            "the same edge named twice",
            write(
                &agent_context_id,
                vec![
                    delete_edge("table/orders", "column/id", "HAS_COLUMN"),
                    delete_edge("table/orders", "column/id", "HAS_COLUMN"),
                ],
            ),
            "names an entity",
        ),
        (
            "an accessControlConfig on a change set that only deletes",
            CreateChangeSetInput {
                access_control_config: Some(access_control(Some(vec![("ALLOW", "*")]))),
                ..write(
                    &agent_context_id,
                    vec![
                        delete_node("table/orders"),
                        delete_edge("table/orders", "column/id", "HAS_COLUMN"),
                    ],
                )
            },
            "accessControlConfig",
        ),
        (
            "a node put with no nodeType",
            write(
                &agent_context_id,
                vec![ChangeSetOperation::Put(PutOperation {
                    entity: None,
                    properties: properties(&[("nodeName", "orders")]),
                })],
            ),
            "nodeType",
        ),
        (
            "an edgeType on a node",
            write(
                &agent_context_id,
                vec![ChangeSetOperation::Put(PutOperation {
                    entity: None,
                    properties: properties(&[("nodeType", "Table"), ("edgeType", "HAS_COLUMN")]),
                })],
            ),
            "edgeType",
        ),
        (
            "a nodeType on an edge",
            write(
                &agent_context_id,
                vec![ChangeSetOperation::Put(PutOperation {
                    entity: Some(Entity::edgeId(EdgeIdentifier {
                        from: "table/orders".to_string(),
                        to: "column/id".to_string(),
                    })),
                    properties: properties(&[("edgeType", "HAS_COLUMN"), ("nodeType", "Table")]),
                })],
            ),
            "nodeType",
        ),
        (
            "an edge put with no edgeType",
            write(
                &agent_context_id,
                vec![ChangeSetOperation::Put(PutOperation {
                    entity: Some(Entity::edgeId(EdgeIdentifier {
                        from: "table/orders".to_string(),
                        to: "column/id".to_string(),
                    })),
                    properties: HashMap::new(),
                })],
            ),
            "edgeType",
        ),
        (
            "an edge delete with no properties at all",
            write(
                &agent_context_id,
                vec![ChangeSetOperation::Delete(DeleteOperation {
                    entity: Entity::edgeId(EdgeIdentifier {
                        from: "table/orders".to_string(),
                        to: "column/id".to_string(),
                    }),
                    properties: None,
                })],
            ),
            "edgeType",
        ),
        (
            "the edgeType reserved for the ontology links AWS Context writes",
            write(
                &agent_context_id,
                vec![put_edge("table/orders", "column/id", "MAPPED_TO")],
            ),
            "MAPPED_TO",
        ),
    ];

    for (case, input, fragment) in rows {
        let (status, code, message) = wire
            .refused(case, "CreateChangeSet", CREATE_CHANGE_SET_INPUT_SCHEMA, &input)
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} {code}: {message}"
        );
        assert!(
            message.contains(fragment),
            "case {case:?}: expected the refusal to state {fragment:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_write_to_an_agent_context_this_account_does_not_hold_is_refused() {
    let wire = Wire::new();

    let (status, code, message) = wire
        .refused(
            "absent agent context",
            "CreateChangeSet",
            CREATE_CHANGE_SET_INPUT_SCHEMA,
            &write(ABSENT_AGENT_CONTEXT, vec![put_node("Table", "orders")]),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"absent agent context\": expected a 404 ResourceNotFoundException, got \
         {status} {code}: {message}"
    );
    assert_eq!(
        message, AGENT_CONTEXT_DOES_NOT_EXIST,
        "case \"absent agent context\": expected {AGENT_CONTEXT_DOES_NOT_EXIST:?}, got \
         {message:?}"
    );
}

#[tokio::test]
async fn a_retry_with_the_same_client_token_returns_the_same_change_set() {
    let wire = Wire::new();
    let agent_context_id = agent_context(&wire, "idempotency", "idempotency", None).await;

    // The item carries several properties, so the property MAP the request arrives
    // in iterates in its own order on each call: a retry is the same request
    // whatever order its properties are read back in.
    let request = CreateChangeSetInput {
        client_token: Some("token-1".to_string()),
        ..write(
            &agent_context_id,
            vec![ChangeSetOperation::Put(PutOperation {
                entity: None,
                properties: properties(&[
                    ("nodeType", "Table"),
                    ("nodeName", "orders"),
                    ("description", "the orders table"),
                    ("owner", "analytics"),
                    ("database", "sales"),
                    ("catalog", "awsdatacatalog"),
                ]),
            })],
        )
    };
    let first = create(&wire, "first call", &request).await;
    let retry = create(&wire, "same token, same request", &request).await;
    assert_eq!(
        retry.id, first.id,
        "case \"same token, same request\": a retry with the same token returns the same \
         change set, got {:?} and {:?}",
        retry.id, first.id
    );
    assert_eq!(
        retry.status, first.status,
        "case \"same token, same request\": a replay reports the change set's current \
         status, got {:?} and {:?}",
        retry.status, first.status
    );
    assert_eq!(
        wire.store().lock().change_set_count_of(&agent_context_id),
        1,
        "case \"same token, same request\": the retry must write no second change set, got {}",
        wire.store().lock().change_set_count_of(&agent_context_id)
    );

    // The same token carrying a DIFFERENT request is one request changed under a
    // single token.
    let (status, code, message) = wire
        .refused(
            "same token, another request",
            "CreateChangeSet",
            CREATE_CHANGE_SET_INPUT_SCHEMA,
            &CreateChangeSetInput {
                client_token: Some("token-1".to_string()),
                ..write(&agent_context_id, vec![put_node("Table", "customers")])
            },
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case \"same token, another request\": expected a 400 ValidationException, got \
         {status} {code}: {message}"
    );
    assert!(
        message.contains("clientToken"),
        "case \"same token, another request\": the refusal must name clientToken, got \
         {message:?}"
    );
}

#[tokio::test]
async fn a_change_set_an_enforced_curation_policy_holds_is_pending() {
    let wire = Wire::new();

    // A curation policy carries "rules that decide whether a change to an agent
    // context is held for review as curation proposals instead of applied
    // automatically", and only a policy with a published version is one "the agent
    // contexts associated with it enforce".
    let published = curation_policy(&wire, "an enforced policy", "enforced", true).await;
    let unpublished = curation_policy(&wire, "an unpublished policy", "draft", false).await;

    let rows: Vec<(&str, Option<Vec<String>>, &str)> = vec![
        ("no curation policy", None, PUBLISHED),
        (
            "an unpublished curation policy",
            Some(vec![unpublished.clone()]),
            PUBLISHED,
        ),
        (
            "an enforced curation policy",
            Some(vec![published.clone()]),
            PENDING,
        ),
        (
            "an enforced policy beside an unpublished one",
            Some(vec![unpublished, published]),
            PENDING,
        ),
    ];

    for (case, policies, expected) in rows {
        let agent_context_id = agent_context(
            &wire,
            case,
            &format!("held-{}", case.replace(' ', "-")),
            policies,
        )
        .await;
        let created = create(
            &wire,
            case,
            &write(&agent_context_id, vec![put_node("Table", "orders")]),
        )
        .await;
        assert_eq!(
            created.status, expected,
            "case {case:?}: expected the create to answer {expected}, got {:?}",
            created.status
        );
        let read_back = read(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            read_back.status, expected,
            "case {case:?}: the read must report the stored status {expected}, got {:?}",
            read_back.status
        );
    }
}
