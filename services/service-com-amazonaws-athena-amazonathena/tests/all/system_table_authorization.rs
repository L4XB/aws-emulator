// SPDX-License-Identifier: CC0-1.0

//! WHO may act on Athena's SYSTEM TABLES, driven end to end over this service's own
//! `restJson1` routes through the same router the emulator boots, so what is asserted is what
//! a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: a system table is an IAM resource of this service
//! (`arn:aws:athena:<region>:<account>:system-table/<name>`), so an operation that acts on one
//! is authorized against THAT resource's ARN for the action `athena:<OperationName>`, out of
//! the identity-based policies in force on the principal the request's access key id speaks
//! for, BEFORE the operation reads or writes anything. The name in the ARN is the one the call
//! acts on: the account's CONFIGURATION (`SystemTableName`, whose one value is `ALL`) for the
//! operations that address a configuration, and each TABLE of the published catalog
//! (`SystemTableType`, whose values `ListSystemTableStatuses` reports a status for) for the
//! listing — different resources, so a grant scoped to one of them does not cover a call on
//! the other. A request no statement allows (IAM's default deny), or one an explicit `Deny`
//! covers, is answered `AccessDeniedException` (HTTP 400) naming the action it asked for and
//! performs nothing.
//!
//! The user, its access key and its policy live in the IAM store of the SAME shared engine —
//! the store IAM's own handlers write — so the documents under test are the ones
//! `iam:PutUserPolicy` stores. The principal is recorded through the helpers the sibling
//! suite for this gate already holds (`crate::work_group_authorization`).
//!
//! The tables span what the rule generalises over: the OPERATION (every one of this service's
//! that acts on a system table), the RESOURCE an allow is scoped to (the addressed name's ARN,
//! every system table's, the OTHER system-table name's, another resource type's, another
//! service's, every resource), and the DOCUMENT in force (none, another action of this
//! service, an explicit deny beside an allow, an allow of exactly the action, of the whole
//! service, of everything).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{SYSTEM_TABLES, SYSTEM_TABLE_NAME_ALL};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_as, engine_and_router, error_code, ACCOUNT_ACCESS_KEY_ID};
use crate::work_group_authorization::{
    allow, assert_refused, given_user_key, given_user_policy, USER_KEY_ID,
};

/// This service's IAM action prefix, which is its `arnNamespace` and its signing name
/// (`smithy_query(query="service_info")`).
const ACTION_PREFIX: &str = "athena";

/// The Region the harness signs its requests for, which is the Region the ARN a request is
/// judged against carries.
const REGION: &str = "us-east-1";

/// The ARN of the system table `name`, as this service publishes one: the resource type from
/// the "Resource types defined by Amazon Athena" table,
/// `arn:${Partition}:athena:${Region}:${Account}:system-table/${SystemTableName}`.
fn system_table_arn(name: &str) -> String {
    format!(
        "arn:aws:{ACTION_PREFIX}:{REGION}:{}:system-table/{name}",
        ::engine::emulator_account_id()
    )
}

/// The ARN of a workgroup, which is a resource of this service of ANOTHER type — what a grant
/// that covers no system table at all looks like.
fn work_group_arn(name: &str) -> String {
    format!(
        "arn:aws:{ACTION_PREFIX}:{REGION}:{}:workgroup/{name}",
        ::engine::emulator_account_id()
    )
}

/// One operation that acts on a system table: its name (which is also its action's API name),
/// the system-table names it acts on, and the request body that asks for it.
struct Gated {
    /// The operation's shape name.
    name: &'static str,
    /// The names of the system-table resources the call acts on, as the ARN spells them.
    acts_on: fn() -> Vec<String>,
    /// The request that asks for it.
    body: fn() -> Value,
}

impl Gated {
    /// The ARNs this operation is judged against.
    fn resources(&self) -> Vec<String> {
        (self.acts_on)().iter().map(|name| system_table_arn(name)).collect()
    }

    /// A system-table name this operation does NOT act on: the account's configuration for a
    /// call on the tables, and a table of the catalog for a call on the configuration. A grant
    /// scoped to it covers nothing the operation asked for.
    fn addresses_nothing(&self) -> String {
        let acts_on = (self.acts_on)();
        if acts_on.iter().any(|name| name == SYSTEM_TABLE_NAME_ALL) {
            SYSTEM_TABLES
                .first()
                .copied()
                .expect("the catalog publishes a system table")
                .to_string()
        } else {
            SYSTEM_TABLE_NAME_ALL.to_string()
        }
    }
}

/// Every operation of this service that acts on a system table, from its own `OPERATIONS.md`:
/// the listing, which reports the status of every table of the catalog, and the four that
/// address the account's configuration by the `TableName` the request names it under.
fn gated_operations() -> Vec<Gated> {
    vec![
        Gated {
            name: "ListSystemTableStatuses",
            acts_on: || SYSTEM_TABLES.iter().map(|table| (*table).to_string()).collect(),
            body: || json!({}),
        },
        Gated {
            name: "CreateSystemTableConfiguration",
            acts_on: || vec![SYSTEM_TABLE_NAME_ALL.to_string()],
            body: || json!({ "TableName": SYSTEM_TABLE_NAME_ALL }),
        },
        Gated {
            name: "GetSystemTableConfiguration",
            acts_on: || vec![SYSTEM_TABLE_NAME_ALL.to_string()],
            body: || json!({ "TableName": SYSTEM_TABLE_NAME_ALL }),
        },
        Gated {
            name: "UpdateSystemTableConfiguration",
            acts_on: || vec![SYSTEM_TABLE_NAME_ALL.to_string()],
            body: || json!({ "TableName": SYSTEM_TABLE_NAME_ALL }),
        },
        Gated {
            name: "DeleteSystemTableConfiguration",
            acts_on: || vec![SYSTEM_TABLE_NAME_ALL.to_string()],
            body: || json!({ "TableName": SYSTEM_TABLE_NAME_ALL }),
        },
    ]
}

/// A router over one shared engine, with the IAM user recorded carrying `document` and nothing
/// else done to the account: its system tables are off, which is the state every account is in
/// before any create call.
async fn given(document: Option<&Value>) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (engine, router) = engine_and_router();
    given_user_key(&engine);
    given_user_policy(&engine, document);
    (router, engine)
}

/// THE RULE: an allow scoped to the ARNs an operation acts on covers that operation, and the
/// identical grant scoped to the OTHER system-table name — the account's configuration for the
/// listing, a table of the catalog for the configuration calls — covers nothing it asked for.
#[tokio::test]
async fn each_operation_is_authorized_against_the_system_table_it_acts_on() {
    for operation in gated_operations() {
        let action = format!("{ACTION_PREFIX}:{}", operation.name);

        let covered = allow(
            json!(format!("{ACTION_PREFIX}:*")),
            Value::Array(operation.resources().into_iter().map(Value::String).collect()),
        );
        let (router, _engine) = given(Some(&covered)).await;
        let (status, body) =
            call_as(&router, USER_KEY_ID, operation.name, &(operation.body)()).await;
        // Authorization answers BEFORE anything is read or written, so an allowed call falls
        // through to the operation's own verdict — which for a read of a configuration this
        // account does not hold is that miss, not another authorization decision.
        assert_ne!(
            error_code(&body),
            "AccessDeniedException",
            "case {:?} on the system tables it acts on: an allowed request must not be refused, \
             got {status} with {body:?}",
            operation.name
        );

        let elsewhere = allow(
            json!(format!("{ACTION_PREFIX}:*")),
            json!(system_table_arn(&operation.addresses_nothing())),
        );
        let (router, _engine) = given(Some(&elsewhere)).await;
        let (status, body) =
            call_as(&router, USER_KEY_ID, operation.name, &(operation.body)()).await;
        assert_refused(
            &format!(
                "{} granted only on system-table/{}",
                operation.name,
                operation.addresses_nothing()
            ),
            status,
            &body,
            &action,
        );
    }
}

/// RULE: the resource a statement is scoped to decides which system tables it covers — IAM
/// matches resource ARNs with its own `*` and `?` wildcards — so a grant covering the tables
/// the listing reports serves it and one covering anything else does not.
#[tokio::test]
async fn an_allow_covers_exactly_the_system_tables_its_resource_matches() {
    let action = format!("{ACTION_PREFIX}:ListSystemTableStatuses");
    let reported = SYSTEM_TABLES
        .first()
        .copied()
        .expect("the catalog publishes a system table");
    // (case, the Resource the allow is scoped to, whether it covers the listing)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("every resource", json!("*"), true),
        (
            "every system table of this account and Region",
            json!(system_table_arn("*")),
            true,
        ),
        (
            "exactly the reported table's ARN",
            json!(system_table_arn(reported)),
            true,
        ),
        (
            "that table's ARN with one character wildcarded",
            json!(system_table_arn(&reported.replacen('Q', "?", 1))),
            true,
        ),
        (
            "every system table of every Region",
            json!(format!("arn:aws:{ACTION_PREFIX}:*:*:system-table/*")),
            true,
        ),
        (
            "the account's configuration alone",
            json!(system_table_arn(SYSTEM_TABLE_NAME_ALL)),
            false,
        ),
        (
            "a prefix of the table's name with no wildcard",
            json!(system_table_arn(&reported[..reported.len() - 1])),
            false,
        ),
        (
            "another resource type of this service",
            json!(work_group_arn("*")),
            false,
        ),
        (
            "another service's resource",
            json!(format!("arn:aws:glue:{REGION}:*:catalog")),
            false,
        ),
    ];

    for (case, resource, covers) in rows {
        let (router, _engine) = given(Some(&allow(json!(action.clone()), resource.clone()))).await;
        let (status, body) =
            call_as(&router, USER_KEY_ID, "ListSystemTableStatuses", &json!({})).await;
        if covers {
            assert_eq!(
                status, 200,
                "case {case:?}: an allowed listing must be served, got {status} with {body:?}"
            );
            assert_eq!(
                body["Items"].as_array().map(Vec::len),
                Some(SYSTEM_TABLES.len()),
                "case {case:?}: an allowed listing reports every system table, got {body:?}"
            );
        } else {
            assert_refused(case, status, &body, &action);
        }
    }
}

/// RULE: the decision rests on the documents in force on the principal — an explicit `Deny`
/// wins, an `Allow` about the request grants it, and with neither the request falls to IAM's
/// default deny.
#[tokio::test]
async fn the_decision_rests_on_the_documents_in_force() {
    let action = format!("{ACTION_PREFIX}:ListSystemTableStatuses");
    let every_table = system_table_arn("*");
    // (case, the document in force, whether the listing is then refused)
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("no policy at all", None, true),
        (
            "an allow of another action of this service",
            Some(allow(
                json!(format!("{ACTION_PREFIX}:GetSystemTableConfiguration")),
                json!("*"),
            )),
            true,
        ),
        (
            "an allow of every action of another service",
            Some(allow(json!("glue:*"), json!("*"))),
            true,
        ),
        (
            "an explicit deny of this action beside an allow of it",
            Some(json!({
                "Statement": [
                    { "Effect": "Allow", "Action": action, "Resource": every_table },
                    { "Effect": "Deny", "Action": action, "Resource": "*" },
                ],
            })),
            true,
        ),
        (
            "an allow of exactly this action on every system table",
            Some(allow(json!(action), json!(every_table))),
            false,
        ),
        (
            // IAM compares action names case-insensitively, so the spelling of the allow is
            // not what decides the request.
            "an allow of this action spelled in lower case",
            Some(allow(json!(action.to_lowercase()), json!(every_table))),
            false,
        ),
        (
            "an allow of every action of this service on every resource",
            Some(allow(json!(format!("{ACTION_PREFIX}:*")), json!("*"))),
            false,
        ),
        (
            "an allow of every action on every resource",
            Some(allow(json!("*"), json!("*"))),
            false,
        ),
    ];

    for (case, document, refused) in rows {
        let (router, _engine) = given(document.as_ref()).await;
        let (status, body) =
            call_as(&router, USER_KEY_ID, "ListSystemTableStatuses", &json!({})).await;
        if refused {
            assert_refused(case, status, &body, &action);
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: an allowed listing must be served, got {status} with {body:?}"
            );
        }
    }
}

/// RULE: the decision is taken before the operation performs anything, so a refused listing
/// reports nothing of the account's state and a refused create leaves the account's system
/// tables exactly as they were.
#[tokio::test]
async fn a_refused_call_reports_nothing_and_performs_nothing() {
    // Granted on the account's CONFIGURATION alone, which is the narrowing that covers
    // neither the listing nor, for the create below, every action it asks for.
    let (router, _engine) = given(Some(&allow(
        json!(format!("{ACTION_PREFIX}:ListSystemTableStatuses")),
        json!(system_table_arn(SYSTEM_TABLE_NAME_ALL)),
    )))
    .await;

    let (status, body) = call_as(&router, USER_KEY_ID, "ListSystemTableStatuses", &json!({})).await;
    assert_refused("a refused listing", status, &body, &format!("{ACTION_PREFIX}:ListSystemTableStatuses"));
    let reported: Vec<String> = body
        .as_object()
        .map(|object| {
            object
                .keys()
                .filter(|member| *member != "Message" && *member != "message" && *member != "__type")
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    assert!(
        reported.is_empty(),
        "case a refused listing: a refused call reports only the error, got {reported:?}"
    );

    // The create is not covered by that grant's action either, so it is refused — and the
    // account's system tables are still off, read back with the account's own credential,
    // which this gate does not bound.
    let (status, created) = call_as(
        &router,
        USER_KEY_ID,
        "CreateSystemTableConfiguration",
        &json!({ "TableName": SYSTEM_TABLE_NAME_ALL }),
    )
    .await;
    assert_refused(
        "a refused create",
        status,
        &created,
        &format!("{ACTION_PREFIX}:CreateSystemTableConfiguration"),
    );
    let (status, read) = call_as(
        &router,
        ACCOUNT_ACCESS_KEY_ID,
        "GetSystemTableConfiguration",
        &json!({ "TableName": SYSTEM_TABLE_NAME_ALL }),
    )
    .await;
    assert_eq!(
        error_code(&read),
        "ResourceNotFoundException",
        "case the account after a refused create: expected no configuration, got {status} with \
         {read:?}"
    );
}

/// RULE: the account's own published credential — a key neither STS nor IAM holds a record
/// for — is not a principal the IAM store holds policies for, so it is served whatever any
/// user's policies say. This is what every other suite of this crate signs with.
#[tokio::test]
async fn the_accounts_own_credential_is_served() {
    // The user carries nothing at all, which is what refuses it above.
    let (router, _engine) = given(None).await;

    for operation in gated_operations() {
        let (status, body) = call_as(
            &router,
            ACCOUNT_ACCESS_KEY_ID,
            operation.name,
            &(operation.body)(),
        )
        .await;
        assert_ne!(
            error_code(&body),
            "AccessDeniedException",
            "case {:?}: the account's own credential must not be refused, got {status} with \
             {body:?}",
            operation.name
        );
    }
}
