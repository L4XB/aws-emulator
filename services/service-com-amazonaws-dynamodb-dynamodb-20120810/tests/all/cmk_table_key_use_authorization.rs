// SPDX-License-Identifier: CC0-1.0

//! Whether the caller of a data-plane call may USE the KMS key the table it addresses is
//! encrypted under.
//!
//! The rule these tests pin:
//!
//! > a table encrypted with a CUSTOMER managed KMS key holds its items under a table key
//! > sealed by that key, so every data-plane call on such a table performs `kms:Decrypt` on
//! > the key as the CALLER and through this service's own path: a caller no authority in
//! > force on the key (its key policy, the caller's identity-based policies, or a grant on
//! > the key) reaches that operation for is answered `AccessDeniedException` carrying KMS's
//! > own sentence — naming the key and the action it was refused — and nothing is served or
//! > written, while the identical call is served once any ONE of those authorities covers
//! > it. A table on a key AWS owns or manages names no key of the account's and is held to
//! > no key permission of the caller's.
//!
//! The rows differ along what the rule generalises over: the SURFACE the call is made
//! through (the single-item read and write, the two walks, the batched and the transactional
//! read, a PartiQL statement), the AUTHORITY that grants — or withholds — the use of the key
//! (a grant to the role, a key-policy statement naming it, the role's own identity policy, a
//! grant that lists another operation, an identity policy naming another key), and the
//! MANAGER of the key the table names (customer, Amazon Web Services managed, Amazon Web
//! Services owned).
//!
//! Driven over the wire through one `MultiServiceRouter` serving DynamoDB beside KMS, IAM and
//! STS on ONE shared engine — the key, its policy and its grants are KMS's own records, the
//! role lives in IAM's store and its session credential is minted by STS, exactly as
//! `core/router` assembles them.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, error_code, message, ok, ok_kms};
use crate::least_privilege_roles::{
    assumed_session, ddb_as, no_grant, policy, refusal, session_principal, table_arn, ACCOUNT,
};

/// The table every row addresses: encrypted with a customer managed key.
const TABLE: &str = "CmkGuarded";

/// The table on this account's Amazon Web Services MANAGED key for DynamoDB, which a
/// specification that names no key asks for.
const AWS_MANAGED_TABLE: &str = "AwsManagedGuarded";

/// The table on the Amazon Web Services OWNED key, which a table that carries no
/// `SSESpecification` is encrypted with.
const OWNED_TABLE: &str = "OwnedKeyGuarded";

/// The partition the seeded item is stored under, and the one every read addresses.
const ITEM_KEY: &str = "order-7";

/// The partition a refused write would have stored, so a write the key refuses can be shown
/// to have stored nothing.
const DENIED_KEY: &str = "written-while-denied";

/// The KMS operation a data-plane call on an encrypted table performs on the table's key.
const DECRYPT: &str = "kms:Decrypt";

/// The emulator the rows drive: DynamoDB, KMS, IAM and STS over ONE engine.
fn emulator_with_kms_and_iam() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Unsigned requests: the `Authorization` header still names the Region and the access
    // key id, which is what each service reads the caller's identity from.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The ARN of one IAM role of this account, which is the spelling a key policy or a grant
/// names the role itself by.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{role}")
}

/// A fresh symmetric customer managed key, as its key id and its key ARN. Created with no
/// `Policy`, so it carries AWS's default key policy — the one that delegates the use of the
/// key to the account's own identity-based policies.
async fn customer_key(router: &MultiServiceRouter) -> (String, String) {
    let key = ok_kms(router, "CreateKey", json!({})).await;
    let key_id = key["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let key_arn = key["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !key_id.is_empty() && !key_arn.is_empty(),
        "case the key: KMS must mint a key to name, got {key}"
    );
    (key_id, key_arn)
}

/// Create the three tables the rows address — one per key manager — seed each with the one
/// item the reads look for, and answer once every one of them serves requests.
async fn seeded_tables(router: &MultiServiceRouter, key_arn: &str) {
    let encrypted: [(&str, Value); 3] = [
        (
            TABLE,
            json!({"Enabled": true, "SSEType": "KMS", "KMSMasterKeyId": key_arn}),
        ),
        // "You should only provide this parameter if the key is different from the default
        // DynamoDB key `alias/aws/dynamodb`" (`SSESpecification$KMSMasterKeyId`): a
        // specification that enables encryption and names no key asks for that Amazon Web
        // Services managed key.
        (AWS_MANAGED_TABLE, json!({"Enabled": true, "SSEType": "KMS"})),
        (OWNED_TABLE, Value::Null),
    ];
    for (name, specification) in &encrypted {
        let mut request = json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        });
        if !specification.is_null() {
            request["SSESpecification"] = specification.clone();
        }
        ok(router, "CreateTable", request).await;
    }
    for (name, _) in &encrypted {
        describe_when_active(router, name, name).await;
        ok(
            router,
            "PutItem",
            json!({
                "TableName": name,
                "Item": {"pk": {"S": ITEM_KEY}, "total": {"N": "42"}},
            }),
        )
        .await;
    }
}

/// The identity-based document a row's role carries: every DynamoDB action the surfaces
/// below perform, on the three tables, and — for a row whose key permission comes from the
/// role's OWN policy — `kms:Decrypt` on the key `decrypt` names.
fn data_plane_policy(decrypt: Option<&str>) -> String {
    let mut statements = vec![json!({
        "Effect": "Allow",
        // The IAM action each surface below performs (`smithy_query(query="list_operations")`
        // names the operations; a transactional read performs `dynamodb:GetItem` and a
        // PartiQL read `dynamodb:PartiQLSelect`).
        "Action": [
            "dynamodb:GetItem",
            "dynamodb:PutItem",
            "dynamodb:Query",
            "dynamodb:Scan",
            "dynamodb:BatchGetItem",
            "dynamodb:PartiQLSelect",
        ],
        "Resource": [
            table_arn(TABLE),
            table_arn(AWS_MANAGED_TABLE),
            table_arn(OWNED_TABLE),
        ],
    })];
    if let Some(key) = decrypt {
        statements.push(json!({
            "Effect": "Allow",
            "Action": DECRYPT,
            "Resource": key,
        }));
    }
    policy(Value::Array(statements))
}

/// The surfaces one call on `table`'s items can be made through: the single-item read and
/// write, the two walks, the batched and the transactional read, and a PartiQL statement.
fn surfaces(table: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the single-item read",
            "GetItem",
            json!({"TableName": table, "Key": {"pk": {"S": ITEM_KEY}}, "ConsistentRead": true}),
        ),
        (
            "the key-conditioned read",
            "Query",
            json!({
                "TableName": table,
                "KeyConditionExpression": "pk = :p",
                "ExpressionAttributeValues": {":p": {"S": ITEM_KEY}},
            }),
        ),
        ("the table walk", "Scan", json!({"TableName": table})),
        (
            "the batched read",
            "BatchGetItem",
            json!({"RequestItems": {table: {"Keys": [{"pk": {"S": ITEM_KEY}}]}}}),
        ),
        (
            "the transactional read",
            "TransactGetItems",
            json!({
                "TransactItems": [
                    {"Get": {"TableName": table, "Key": {"pk": {"S": ITEM_KEY}}}},
                ],
            }),
        ),
        (
            "the PartiQL read",
            "ExecuteStatement",
            json!({"Statement": format!("SELECT * FROM \"{table}\" WHERE pk = '{ITEM_KEY}'")}),
        ),
        (
            "the single-item write",
            "PutItem",
            json!({
                "TableName": table,
                "Item": {"pk": {"S": DENIED_KEY}, "total": {"N": "1"}},
            }),
        ),
    ]
}

#[tokio::test]
async fn every_surface_on_a_cmk_table_needs_kms_decrypt_on_that_key() {
    let router = emulator_with_kms_and_iam();
    let (key_id, key_arn) = customer_key(&router).await;
    seeded_tables(&router, &key_arn).await;

    // A role allowed every DynamoDB action these surfaces perform, and nothing at all on the
    // key: the one difference between the two halves of this test.
    const ROLE: &str = "cmk-no-key-permission";
    let session = assumed_session(
        &router,
        "no permission on the key",
        ROLE,
        Some(&data_plane_policy(None)),
    )
    .await;
    let withheld = refusal(
        &session_principal(ROLE),
        DECRYPT,
        &key_arn,
        &no_grant(DECRYPT),
    );

    for (case, operation, body) in surfaces(TABLE) {
        let (status, answered) = ddb_as(&router, &session, operation, body).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "AccessDeniedException"),
            "case {case}: {operation} on a key the caller may not use is refused, got {status} \
             with {answered}"
        );
        assert_eq!(
            message(&answered),
            withheld,
            "case {case}: {operation} must carry KMS's own sentence for the refused use, got \
             {answered}"
        );
    }

    // The refused write stored nothing: the account's own credential, which the key's policy
    // does admit, finds no item under the key that write named.
    let stored = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": DENIED_KEY}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        stored.get("Item"),
        None,
        "case the refused write: nothing it asked to store persisted, got {stored}"
    );

    // The SAME principal, holding the same nothing on any key, is served by the tables whose
    // key AWS manages and owns: the gate follows the CUSTOMER managed key a table names.
    for table in [AWS_MANAGED_TABLE, OWNED_TABLE] {
        for (case, operation, body) in surfaces(table) {
            let (status, answered) = ddb_as(&router, &session, operation, body).await;
            assert_eq!(
                status, 200,
                "case {case} on {table}: a key the account's caller needs no permission on \
                 serves the call, got {status} with {answered}"
            );
        }
    }

    // One grant on the key, to the role, listing the one operation a data-plane call
    // performs: the identical calls are served.
    ok_kms(
        &router,
        "CreateGrant",
        json!({
            "KeyId": key_id,
            "GranteePrincipal": role_arn(ROLE),
            "Operations": ["Decrypt"],
        }),
    )
    .await;
    for (case, operation, body) in surfaces(TABLE) {
        let (status, answered) = ddb_as(&router, &session, operation, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case}: with the key grant in force the identical call is served, got {status} \
             with {answered}"
        );
    }

    // ...and what the read serves is the item the table holds, not an empty answer.
    let read = ddb_as(
        &router,
        &session,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": ITEM_KEY}}, "ConsistentRead": true}),
    )
    .await
    .1;
    assert_eq!(
        read["Item"]["total"],
        json!({"N": "42"}),
        "case the granted read: the item the table holds is served, got {read}"
    );
}

/// Which authority the key use may come from, and whether that row's call is served.
struct Authority {
    /// The row this case names in every assertion.
    case: &'static str,
    /// The role this row's session is of, one per row so no row inherits another's
    /// authority.
    role: &'static str,
    /// The operations a grant on the key gives this row's role, when the row takes one.
    granted: Option<&'static [&'static str]>,
    /// Whether the KEY's own policy is rewritten to name this row's role.
    in_key_policy: bool,
    /// Whether this row's role carries `kms:Decrypt` in its own identity policy, and on
    /// WHICH key: the table's own, or another key of the account.
    identity_decrypt: Option<Decrypts>,
    /// Whether the call this row makes is served.
    served: bool,
}

/// Which key a row's identity policy allows `kms:Decrypt` on.
#[derive(Clone, Copy)]
enum Decrypts {
    /// The key the table is encrypted with.
    TheTableKey,
    /// Another key of the account, which authorizes nothing about this table.
    AnotherKey,
}

#[tokio::test]
async fn any_one_authority_on_the_key_admits_the_call_and_nothing_else_does() {
    let router = emulator_with_kms_and_iam();
    let (key_id, key_arn) = customer_key(&router).await;
    let (_, other_key_arn) = customer_key(&router).await;
    seeded_tables(&router, &key_arn).await;

    // The rows differ in WHICH authority reaches `kms:Decrypt` on the table's key for the
    // row's own role: each of the three AWS recognises, and two that name something else.
    let rows = [
        Authority {
            case: "nothing reaches the key",
            role: "cmk-authority-none",
            granted: None,
            in_key_policy: false,
            identity_decrypt: None,
            served: false,
        },
        Authority {
            case: "a grant on the key to the role",
            role: "cmk-authority-grant",
            granted: Some(&["Decrypt"]),
            in_key_policy: false,
            identity_decrypt: None,
            served: true,
        },
        Authority {
            case: "the key's own policy naming the role",
            role: "cmk-authority-key-policy",
            granted: None,
            in_key_policy: true,
            identity_decrypt: None,
            served: true,
        },
        Authority {
            case: "the role's identity policy, under the key policy's delegation to the account",
            role: "cmk-authority-identity",
            granted: None,
            in_key_policy: false,
            identity_decrypt: Some(Decrypts::TheTableKey),
            served: true,
        },
        Authority {
            case: "a grant listing another operation",
            role: "cmk-authority-other-operation",
            granted: Some(&["GenerateDataKey"]),
            in_key_policy: false,
            identity_decrypt: None,
            served: false,
        },
        Authority {
            case: "an identity policy naming another key",
            role: "cmk-authority-other-key",
            granted: None,
            in_key_policy: false,
            identity_decrypt: Some(Decrypts::AnotherKey),
            served: false,
        },
    ];

    for row in &rows {
        let decrypts = row.identity_decrypt.map(|which| match which {
            Decrypts::TheTableKey => key_arn.clone(),
            Decrypts::AnotherKey => other_key_arn.clone(),
        });
        let session = assumed_session(
            &router,
            row.case,
            row.role,
            Some(&data_plane_policy(decrypts.as_deref())),
        )
        .await;
        if let Some(operations) = row.granted {
            ok_kms(
                &router,
                "CreateGrant",
                json!({
                    "KeyId": key_id.clone(),
                    "GranteePrincipal": role_arn(row.role),
                    "Operations": operations,
                }),
            )
            .await;
        }
        if row.in_key_policy {
            // The default statement is kept beside the row's own, so the account still
            // administers the key — "the key policy must allow the calling principal to make
            // a subsequent PutKeyPolicy request on the KMS key"
            // (`PutKeyPolicyRequest$Policy`) — and so the rows that rest on the account's
            // delegation are unaffected by this rewrite.
            ok_kms(
                &router,
                "PutKeyPolicy",
                json!({
                    "KeyId": key_id.clone(),
                    "PolicyName": "default",
                    "Policy": policy(json!([
                        {
                            "Effect": "Allow",
                            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
                            "Action": "kms:*",
                            "Resource": "*",
                        },
                        {
                            "Effect": "Allow",
                            "Principal": {"AWS": role_arn(row.role)},
                            "Action": DECRYPT,
                            "Resource": "*",
                        },
                    ])),
                }),
            )
            .await;
        }

        let (status, answered) = ddb_as(
            &router,
            &session,
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": ITEM_KEY}}, "ConsistentRead": true}),
        )
        .await;
        if row.served {
            assert_eq!(
                (status, answered["Item"]["total"].clone()),
                (200, json!({"N": "42"})),
                "case {}: this authority reaches kms:Decrypt on the key, so the read is \
                 served, got {status} with {answered}",
                row.case
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "AccessDeniedException"),
                "case {}: this authority reaches no kms:Decrypt on the key, so the read is \
                 refused, got {status} with {answered}",
                row.case
            );
            assert_eq!(
                message(&answered),
                refusal(
                    &session_principal(row.role),
                    DECRYPT,
                    &key_arn,
                    &no_grant(DECRYPT)
                ),
                "case {}: the refusal names the key and the action withheld, got {answered}",
                row.case
            );
        }
    }
}
