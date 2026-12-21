// SPDX-License-Identifier: CC0-1.0

//! What `CreateDomain` does with the KMS key it is given, over the wire.
//!
//! Every case drives real `restJson1` requests at CodeArtifact and real `awsJson1_1`
//! requests at KMS through one `MultiServiceRouter` over one shared engine
//! (`domain_resource_fields::emulator_with_kms`), so the keys are created, moved between
//! states, policed and read back through the service that OWNS them, and the grants asserted
//! here are the ones `kms:ListGrants` reports.
//!
//! THE RULE: a `CreateDomain` that names an `encryptionKey` of the account's resolves it
//! against KMS and takes the domain's permission on it BEFORE any domain exists — "your IAM
//! role must have kms:DescribeKey and kms:CreateGrant permissions on the encryption key that
//! is used … CodeArtifact supports only symmetric CMKs"
//! (`smithy_query(query="doc",shape="CreateDomainRequest",member="encryptionKey")`) — so:
//!
//! 1. a reference KMS resolves no key for is `ValidationException` (400);
//! 2. a key that is not a symmetric encryption key is `ValidationException` (400);
//! 3. a key whose state admits no use, and a key whose authorities refuse this service the
//!    grant, are `ValidationException` (400) — each with its own sentence;
//! 4. a key whose authorities refuse this service the READ it makes on the caller's behalf is
//!    `AccessDeniedException` (403) carrying KMS's own sentence relayed;
//! 5. a refused create leaves NO domain and NO grant, and the identical call succeeds once
//!    the key stops refusing it;
//! 6. a domain created with a key of the account's holds exactly ONE grant on that key — for
//!    this service's regional service principal as grantee and retiring principal, permitting
//!    what the domain's assets need of the key, and constrained by an encryption-context
//!    subset naming THAT domain's ARN — which `DeleteDomain` retires and a re-create takes
//!    afresh.
//!
//! The rows differ along what the rule generalises over: the FORM of the reference (key ARN,
//! bare key id, alias name, alias ARN), the key STATE (`PendingDeletion`, `Disabled`,
//! `PendingImport`, and each restored again), the key KIND (HMAC, asymmetric
//! encrypt/decrypt, asymmetric sign/verify, and the symmetric encryption key that is
//! accepted), WHICH key policy is in force (denying each of the two actions through this
//! service, denying one through ANOTHER service, and the key's original policy), and how many
//! domains share one key.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_resource_fields::{emulator_with_kms, kms};
use crate::harness::{call, create_domain, domain_not_found, Answer, ACCOUNT, REGION};

/// The `ValidationExceptionReason` every refusal about the request's `encryptionKey` carries
/// (`state::domain_encryption::VALIDATION_REASON_ENCRYPTION_KEY_ERROR`), which is the one
/// value the model declares for a key that could not be used.
const ENCRYPTION_KEY_ERROR: &str = "ENCRYPTION_KEY_ERROR";

/// A well-formed key id (8-4-4-4-12 hexadecimal, the form KMS issues) that this endpoint
/// holds no key under — the "names no key" rows resolve it in each of their forms.
const ABSENT_KEY_ID: &str = "49237235-6efc-526d-81b0-747ef643b3e7";

/// What a domain's grant must permit, exactly
/// (`state::domain_encryption::GRANT_OPERATIONS`), in the order the KMS model declares the
/// `GrantOperation` enum's values, which is the order a grant reader reports them in.
const GRANT_OPERATIONS: [&str; 5] = [
    "Decrypt",
    "Encrypt",
    "GenerateDataKey",
    "ReEncryptTo",
    "RetireGrant",
];

/// This service's regional service principal, which is the identity a domain's grant is held
/// by and retired by.
fn service_principal() -> String {
    format!("codeartifact.{REGION}.amazonaws.com")
}

/// The ARN the account holds the domain `domain` by, which is what a domain's grant is scoped
/// by.
fn domain_arn(domain: &str) -> String {
    format!("arn:aws:codeartifact:{REGION}:{ACCOUNT}:domain/{domain}")
}

/// `GET /v1/domain?domain=`.
async fn describe_domain(router: &MultiServiceRouter, domain: &str) -> Answer {
    call(router, "GET", &format!("/v1/domain?domain={domain}"), None).await
}

/// `DELETE /v1/domain?domain=`.
async fn delete_domain(router: &MultiServiceRouter, domain: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/v1/domain?domain={domain}"),
        None,
    )
    .await
}

/// One KMS key created through KMS's own `CreateKey`, as its key id and key ARN.
async fn created_key(router: &MultiServiceRouter, request: Value, case: &str) -> (String, String) {
    let (status, created) = kms(router, "CreateKey", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey must answer 200, got {created}"
    );
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey reports no KeyId: {created}"))
        .to_string();
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey reports no Arn: {created}"))
        .to_string();
    (key_id, key_arn)
}

/// One KMS management call that must succeed — the state moves and policy writes a case sets
/// up with.
async fn kms_ok(router: &MultiServiceRouter, operation: &str, request: Value, case: &str) -> Value {
    let (status, answer) = kms(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {answer}"
    );
    answer
}

/// The `KeyState` KMS reports for `key_id` — read back so a case asserts against the state
/// KMS itself says the key is in rather than against the call that moved it.
async fn key_state(router: &MultiServiceRouter, key_id: &str, case: &str) -> String {
    let described = kms_ok(router, "DescribeKey", json!({ "KeyId": key_id }), case).await;
    described["KeyMetadata"]["KeyState"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeKey reports no KeyState: {described}"))
        .to_string()
}

/// The grants KMS reports on `key_id` whose grantee is THIS service
/// ([`service_principal`]) — what a client auditing the key reads, so the assertions below
/// are about grants the service that owns them reports.
async fn service_grants(router: &MultiServiceRouter, key_id: &str, case: &str) -> Vec<Value> {
    let listed = kms_ok(router, "ListGrants", json!({ "KeyId": key_id }), case).await;
    listed["Grants"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListGrants reports no Grants: {listed}"))
        .iter()
        .filter(|grant| grant["GranteePrincipal"].as_str() == Some(service_principal().as_str()))
        .cloned()
        .collect()
}

/// Assert that `domain` does not exist: the sentence this service words for a domain the
/// account does not hold.
async fn assert_no_domain(router: &MultiServiceRouter, domain: &str, case: &str) {
    let described = describe_domain(router, domain).await;
    assert_eq!(
        (
            described.status,
            described.code(),
            described.message().as_str()
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            domain_not_found(domain, ACCOUNT).as_str()
        ),
        "case {case:?}: a refused create must leave no domain, got {described:?}"
    );
}

/// Assert that the one grant `grant` is the grant the domain `domain` holds on the key
/// `key_arn`: this service's regional principal as grantee and retiring principal, the
/// account that owns the key as the issuing account, exactly [`GRANT_OPERATIONS`], and an
/// encryption-context subset naming that domain and nothing else.
fn assert_domain_grant(grant: &Value, key_arn: &str, domain: &str, case: &str) {
    let principal = service_principal();
    assert_eq!(
        grant["GranteePrincipal"].as_str(),
        Some(principal.as_str()),
        "case {case:?}: the grantee must be this service's regional principal, got {grant}"
    );
    assert_eq!(
        grant["RetiringPrincipal"].as_str(),
        Some(principal.as_str()),
        "case {case:?}: the retiring principal must be the same, got {grant}"
    );
    assert_eq!(
        grant["KeyId"].as_str(),
        Some(key_arn),
        "case {case:?}: the grant must be on the domain's key, got {grant}"
    );
    assert_eq!(
        grant["IssuingAccount"].as_str(),
        Some(format!("arn:aws:iam::{ACCOUNT}:root").as_str()),
        "case {case:?}: the grant must be issued by the account that owns the key, got {grant}"
    );
    assert_eq!(
        grant["Operations"],
        json!(GRANT_OPERATIONS),
        "case {case:?}: the grant must permit exactly what the domain needs, got {grant}"
    );
    assert_eq!(
        grant["Constraints"],
        json!({ "EncryptionContextSubset": { "aws:codeartifact:domain": domain_arn(domain) } }),
        "case {case:?}: the grant must be scoped to this domain, got {grant}"
    );
}

// ---------------------------------------------------------------------------
// RULES 1-3 and 5: a key this service cannot use refuses the create, and leaves nothing
// ---------------------------------------------------------------------------

/// One refused create: the reference the request names, the sentence it must be refused
/// with, and the key (if any) that must still hold no grant afterwards.
struct RefusalCase {
    label: &'static str,
    reference: String,
    message: &'static str,
    /// The key id to read grants back on; `None` for a reference naming no key at all.
    key_id: Option<String>,
}

#[tokio::test]
async fn a_key_this_service_cannot_use_refuses_the_create() {
    let router = emulator_with_kms();

    // A key awaiting deletion, a disabled key, and a key awaiting imported key material: the
    // three states that admit no use, each moved there through KMS's own operations and read
    // back from KMS before the create is attempted.
    let (pending_deletion_id, _) = created_key(&router, json!({}), "pending deletion").await;
    kms_ok(
        &router,
        "ScheduleKeyDeletion",
        json!({ "KeyId": pending_deletion_id, "PendingWindowInDays": 7 }),
        "pending deletion",
    )
    .await;
    let (disabled_id, _) = created_key(&router, json!({}), "disabled").await;
    kms_ok(
        &router,
        "DisableKey",
        json!({ "KeyId": disabled_id }),
        "disabled",
    )
    .await;
    let (pending_import_id, _) = created_key(
        &router,
        json!({ "Origin": "EXTERNAL" }),
        "awaiting imported material",
    )
    .await;
    for (case, key_id, expected) in [
        ("pending deletion", &pending_deletion_id, "PendingDeletion"),
        ("disabled", &disabled_id, "Disabled"),
        (
            "awaiting imported material",
            &pending_import_id,
            "PendingImport",
        ),
    ] {
        assert_eq!(
            key_state(&router, key_id, case).await,
            expected,
            "case {case:?}: the key must be in the state the case is about"
        );
    }

    // The three kinds of key a domain's assets cannot be sealed under: an HMAC key, an
    // asymmetric encryption key and an asymmetric signing key.
    let (hmac_id, _) = created_key(
        &router,
        json!({ "KeySpec": "HMAC_256", "KeyUsage": "GENERATE_VERIFY_MAC" }),
        "HMAC",
    )
    .await;
    let (rsa_id, _) = created_key(
        &router,
        json!({ "KeySpec": "RSA_2048", "KeyUsage": "ENCRYPT_DECRYPT" }),
        "asymmetric encrypt/decrypt",
    )
    .await;
    let (ecc_id, _) = created_key(
        &router,
        json!({ "KeySpec": "ECC_NIST_P256", "KeyUsage": "SIGN_VERIFY" }),
        "asymmetric sign/verify",
    )
    .await;

    // The "names no key" rows: KMS is asked first, so each row's premise — that this
    // endpoint holds no key for the reference — is KMS's own answer.
    let absent_arn = format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{ABSENT_KEY_ID}");
    let absent_alias = "alias/no-such-codeartifact-key";
    for reference in [absent_arn.as_str(), ABSENT_KEY_ID, absent_alias] {
        let (_status, answer) = kms(&router, "DescribeKey", json!({ "KeyId": reference })).await;
        // KMS's own answer is the row's premise; which status KMS renders its
        // `NotFoundException` under is that service's business, so only the error class is
        // read here.
        assert!(
            answer["__type"]
                .as_str()
                .unwrap_or_default()
                .contains("NotFoundException"),
            "setup: KMS must hold no key for {reference:?}, got {answer}"
        );
    }

    let cases = vec![
        RefusalCase {
            label: "a key ARN of this account and Region naming no key",
            reference: absent_arn.clone(),
            message: "KMS key not found: ",
            key_id: None,
        },
        RefusalCase {
            label: "a bare key id naming no key",
            reference: ABSENT_KEY_ID.to_string(),
            message: "KMS key not found: ",
            key_id: None,
        },
        RefusalCase {
            label: "an alias naming no key",
            reference: absent_alias.to_string(),
            message: "KMS key not found: ",
            key_id: None,
        },
        RefusalCase {
            label: "a key scheduled for deletion",
            reference: pending_deletion_id.clone(),
            message: "KMS key is invalid or lacks permission to create grants.",
            key_id: Some(pending_deletion_id.clone()),
        },
        RefusalCase {
            label: "a disabled key",
            reference: disabled_id.clone(),
            message: "KMS key is invalid or lacks permission to create grants.",
            key_id: Some(disabled_id.clone()),
        },
        RefusalCase {
            label: "a key awaiting imported key material",
            reference: pending_import_id.clone(),
            message: "KMS key is invalid or lacks permission to create grants.",
            key_id: Some(pending_import_id.clone()),
        },
        RefusalCase {
            label: "an HMAC key",
            reference: hmac_id.clone(),
            message: "KMS key type not supported. The key must be symmetric",
            key_id: Some(hmac_id.clone()),
        },
        RefusalCase {
            label: "an asymmetric encryption key",
            reference: rsa_id.clone(),
            message: "KMS key type not supported. The key must be symmetric",
            key_id: Some(rsa_id.clone()),
        },
        RefusalCase {
            label: "an asymmetric signing key",
            reference: ecc_id.clone(),
            message: "KMS key type not supported. The key must be symmetric",
            key_id: Some(ecc_id.clone()),
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        let domain = format!("refused-{index}");
        let created = create_domain(&router, &domain, Some(&case.reference)).await;
        // A "names no key" row's sentence names the reference the request sent; the others
        // are entirely fixed text.
        let expected = if case.message.ends_with(": ") {
            format!("{}{}", case.message, case.reference)
        } else {
            case.message.to_string()
        };
        assert_eq!(
            (
                created.status,
                created.code(),
                created.message(),
                created.body["reason"].as_str().unwrap_or_default().to_string()
            ),
            (
                400,
                "ValidationException".to_string(),
                expected,
                ENCRYPTION_KEY_ERROR.to_string()
            ),
            "case {label:?}: expected the create to be refused for the key, got {created:?}"
        );
        assert_no_domain(&router, &domain, label).await;
        if let Some(key_id) = &case.key_id {
            let grants = service_grants(&router, key_id, label).await;
            assert!(
                grants.is_empty(),
                "case {label:?}: a refused create must leave no grant, got {grants:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 5: the identical call succeeds once the key stops refusing it
// ---------------------------------------------------------------------------

/// One key made unusable and then restored: the key, and the KMS calls that make it usable
/// again.
struct RestoredKeyCase {
    label: &'static str,
    key_id: String,
    key_arn: String,
    /// The operations that restore the key, in the order they have to be made.
    restore: Vec<(&'static str, Value)>,
}

#[tokio::test]
async fn the_same_create_succeeds_once_the_key_is_usable_again() {
    let router = emulator_with_kms();

    // Each row: how the key is made unusable, and the calls that make it usable again.
    let (disabled_id, disabled_arn) = created_key(&router, json!({}), "disabled").await;
    kms_ok(
        &router,
        "DisableKey",
        json!({ "KeyId": disabled_id }),
        "disabled",
    )
    .await;
    let (scheduled_id, scheduled_arn) = created_key(&router, json!({}), "pending deletion").await;
    kms_ok(
        &router,
        "ScheduleKeyDeletion",
        json!({ "KeyId": scheduled_id, "PendingWindowInDays": 30 }),
        "pending deletion",
    )
    .await;

    let cases = [
        RestoredKeyCase {
            label: "a disabled key, enabled again",
            key_id: disabled_id.clone(),
            key_arn: disabled_arn.clone(),
            restore: vec![("EnableKey", json!({ "KeyId": disabled_id.clone() }))],
        },
        RestoredKeyCase {
            label: "a key awaiting deletion, cancelled and enabled again",
            key_id: scheduled_id.clone(),
            key_arn: scheduled_arn.clone(),
            restore: vec![
                ("CancelKeyDeletion", json!({ "KeyId": scheduled_id.clone() })),
                ("EnableKey", json!({ "KeyId": scheduled_id.clone() })),
            ],
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let RestoredKeyCase {
            label,
            key_id,
            key_arn,
            restore,
        } = case;
        let domain = format!("restored-{index}");
        let refused = create_domain(&router, &domain, Some(key_id)).await;
        assert_eq!(
            (refused.status, refused.code(), refused.message()),
            (
                400,
                "ValidationException".to_string(),
                "KMS key is invalid or lacks permission to create grants.".to_string()
            ),
            "case {label:?}: the key must refuse the create while it is unusable, got {refused:?}"
        );
        assert_no_domain(&router, &domain, label).await;

        for (operation, request) in restore {
            kms_ok(&router, operation, request.clone(), label).await;
        }
        assert_eq!(
            key_state(&router, key_id, label).await,
            "Enabled",
            "case {label:?}: the key must be usable again before the create is retried"
        );

        let created = create_domain(&router, &domain, Some(key_id)).await;
        assert_eq!(
            (
                created.status,
                created.body["domain"]["encryptionKey"].as_str()
            ),
            (200, Some(key_arn.as_str())),
            "case {label:?}: the identical call must now succeed and report the key, got \
             {created:?}"
        );
        let grants = service_grants(&router, key_id, label).await;
        assert_eq!(
            grants.len(),
            1,
            "case {label:?}: the created domain must hold one grant, got {grants:?}"
        );
        assert_domain_grant(&grants[0], key_arn, &domain, label);
    }
}

// ---------------------------------------------------------------------------
// RULE 6: the grant a customer-key domain holds, and what retires it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_customer_key_domain_holds_one_domain_scoped_grant() {
    let router = emulator_with_kms();

    let (first_id, first_arn) = created_key(&router, json!({}), "the shared key").await;
    let (second_id, second_arn) = created_key(&router, json!({}), "the aliased key").await;
    let alias = "alias/codeartifact-grants";
    kms_ok(
        &router,
        "CreateAlias",
        json!({ "AliasName": alias, "TargetKeyId": second_id }),
        "the aliased key",
    )
    .await;
    let alias_arn = format!("arn:aws:kms:{REGION}:{ACCOUNT}:{alias}");

    // Rows differ along the FORM of the reference and along WHICH key it names, so one key
    // ends up carrying two domains' grants and each grant names its own domain.
    let cases: Vec<(&str, &str, String, String)> = vec![
        (
            "a bare key id",
            "grant-by-id",
            first_id.clone(),
            first_arn.clone(),
        ),
        (
            "the key's own ARN, a second domain on the SAME key",
            "grant-by-arn",
            first_arn.clone(),
            first_arn.clone(),
        ),
        (
            "an alias name",
            "grant-by-alias",
            alias.to_string(),
            second_arn.clone(),
        ),
        (
            "an alias ARN, a second domain on that key",
            "grant-by-alias-arn",
            alias_arn.clone(),
            second_arn.clone(),
        ),
    ];

    for (label, domain, reference, key_arn) in &cases {
        let created = create_domain(&router, domain, Some(reference)).await;
        assert_eq!(
            (
                created.status,
                created.body["domain"]["encryptionKey"].as_str()
            ),
            (200, Some(key_arn.as_str())),
            "case {label:?}: the domain must report the key the reference names, got {created:?}"
        );
    }

    // Each key now carries one grant per domain created against it, each naming its own
    // domain: the permission reaches one domain's data, not the key's whole use.
    for (key_id, key_arn, domains) in [
        (&first_id, &first_arn, ["grant-by-id", "grant-by-arn"]),
        (
            &second_id,
            &second_arn,
            ["grant-by-alias", "grant-by-alias-arn"],
        ),
    ] {
        let grants = service_grants(&router, key_id, "two domains on one key").await;
        assert_eq!(
            grants.len(),
            2,
            "case {key_arn:?}: one grant per domain on the key, got {grants:?}"
        );
        for domain in domains {
            let held = grants
                .iter()
                .find(|grant| {
                    grant["Constraints"]["EncryptionContextSubset"]["aws:codeartifact:domain"]
                        .as_str()
                        == Some(domain_arn(domain).as_str())
                })
                .unwrap_or_else(|| {
                    panic!("case {domain:?}: no grant names this domain among {grants:?}")
                });
            assert_domain_grant(held, key_arn, domain, domain);
        }
    }

    // A create that names NO key asks for the Amazon Web Services managed key of the account
    // and Region, which Amazon Web Services manages: its policy confines it to this service,
    // so no grant of this service's is taken on it.
    let managed = create_domain(&router, "grant-managed", None).await;
    let managed_key = managed.body["domain"]["encryptionKey"]
        .as_str()
        .unwrap_or_else(|| panic!("the managed-key domain reports no key: {managed:?}"))
        .to_string();
    let managed_grants = service_grants(&router, &managed_key, "the managed key").await;
    assert!(
        managed_grants.is_empty(),
        "case \"a create naming no key\": the managed key holds no grant of this service's, \
         got {managed_grants:?}"
    );

    // Deleting a domain retires ITS grant and leaves every other domain's alone.
    let retired = grants_of(&router, &first_id, "grant-by-id").await;
    let deleted = delete_domain(&router, "grant-by-id").await;
    assert_eq!(
        deleted.status, 200,
        "the delete must succeed, got {deleted:?}"
    );
    assert!(
        grants_of(&router, &first_id, "grant-by-id").await.is_none(),
        "case \"a deleted domain\": its grant must be retired"
    );
    assert!(
        grants_of(&router, &first_id, "grant-by-arn").await.is_some(),
        "case \"a deleted domain\": the other domain's grant on the same key must stay"
    );
    assert!(
        grants_of(&router, &second_id, "grant-by-alias")
            .await
            .is_some(),
        "case \"a deleted domain\": a grant on another key must stay"
    );

    // Re-creating the domain takes a FRESH grant rather than reviving the retired one.
    let again = create_domain(&router, "grant-by-id", Some(&first_id)).await;
    assert_eq!(
        again.status, 200,
        "the re-create must succeed, got {again:?}"
    );
    let fresh = grants_of(&router, &first_id, "grant-by-id")
        .await
        .unwrap_or_else(|| panic!("the re-created domain holds no grant"));
    assert_domain_grant(&fresh, &first_arn, "grant-by-id", "a re-created domain");
    assert_ne!(
        fresh["GrantId"],
        retired
            .as_ref()
            .map(|grant| grant["GrantId"].clone())
            .unwrap_or(Value::Null),
        "case \"a re-created domain\": the grant must be a fresh one, got {fresh}"
    );
}

/// The one grant this service holds on `key_id` for the domain `domain`, or `None` when it
/// holds none — the reading the retire and re-create assertions above are made from.
async fn grants_of(router: &MultiServiceRouter, key_id: &str, domain: &str) -> Option<Value> {
    service_grants(router, key_id, domain)
        .await
        .into_iter()
        .find(|grant| {
            grant["Constraints"]["EncryptionContextSubset"]["aws:codeartifact:domain"].as_str()
                == Some(domain_arn(domain).as_str())
        })
}

// ---------------------------------------------------------------------------
// RULES 3 and 4: the key policy is what decides whether this service may use the key
// ---------------------------------------------------------------------------

/// A key policy that keeps the account's own permissions and DENIES `action` for requests
/// that reach the key through `via_service` — the statement a client fences a service out of
/// its key with.
fn fencing_policy(sid: &str, action: &str, via_service: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Id": "key-default-1",
        "Statement": [
            {
                "Sid": "Enable IAM User Permissions",
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
                "Action": "kms:*",
                "Resource": "*"
            },
            {
                "Sid": sid,
                "Effect": "Deny",
                "Principal": { "AWS": "*" },
                "Action": action,
                "Resource": "*",
                "Condition": { "StringEquals": { "kms:ViaService": via_service } }
            }
        ]
    })
    .to_string()
}

#[tokio::test]
async fn a_key_policy_fencing_this_service_out_refuses_the_create() {
    let router = emulator_with_kms();
    let (key_id, key_arn) = created_key(&router, json!({}), "the fenced key").await;

    // The key's own policy, read through KMS, so each row can put it back and the next row
    // starts from the policy the key was created with.
    let original = kms_ok(
        &router,
        "GetKeyPolicy",
        json!({ "KeyId": key_id }),
        "the fenced key",
    )
    .await["Policy"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let another_service = format!("dynamodb.{REGION}.amazonaws.com");
    // Each row: the policy in force, and what the create must answer under it.
    enum Expected {
        /// The create is refused with `ValidationException` (400) and this sentence.
        Validation(&'static str),
        /// The create is refused with `AccessDeniedException` (403) carrying KMS's own
        /// sentence for an explicitly denied `kms:DescribeKey`, relayed.
        RelayedDescribeKeyDenial,
        /// The create succeeds and the key then holds the domain's one grant.
        Created,
    }
    let cases: Vec<(&str, &str, String, Expected)> = vec![
        (
            "the policy the key was created with",
            "fenced-allowed",
            original.clone(),
            Expected::Created,
        ),
        (
            "kms:CreateGrant denied through this service",
            "fenced-grant",
            fencing_policy(
                "RefuseGrantsToCodeArtifact",
                "kms:CreateGrant",
                &service_principal(),
            ),
            Expected::Validation("KMS key does not have permission to create a grant."),
        ),
        (
            "kms:DescribeKey denied through this service",
            "fenced-describe",
            fencing_policy(
                "RefuseKeyDetailsToCodeArtifact",
                "kms:DescribeKey",
                &service_principal(),
            ),
            Expected::RelayedDescribeKeyDenial,
        ),
        (
            "kms:CreateGrant denied through ANOTHER service",
            "fenced-other",
            fencing_policy(
                "RefuseGrantsToDynamoDb",
                "kms:CreateGrant",
                &another_service,
            ),
            Expected::Created,
        ),
        (
            "the original policy restored",
            "fenced-restored",
            original.clone(),
            Expected::Created,
        ),
    ];

    for (label, domain, policy, expected) in &cases {
        kms_ok(
            &router,
            "PutKeyPolicy",
            json!({ "KeyId": key_id, "Policy": policy }),
            label,
        )
        .await;

        // The caller's OWN DescribeKey is not made through this service, so a statement
        // conditioned on this service's path never applies to it.
        let described = kms_ok(&router, "DescribeKey", json!({ "KeyId": key_id }), label).await;
        assert_eq!(
            described["KeyMetadata"]["Arn"].as_str(),
            Some(key_arn.as_str()),
            "case {label:?}: the caller's own DescribeKey must still answer, got {described}"
        );

        let created = create_domain(&router, domain, Some(&key_id)).await;
        match expected {
            Expected::Validation(message) => {
                assert_eq!(
                    (created.status, created.code(), created.message()),
                    (
                        400,
                        "ValidationException".to_string(),
                        (*message).to_string()
                    ),
                    "case {label:?}: expected the policy to refuse the create, got {created:?}"
                );
                assert_no_domain(&router, domain, label).await;
                let grants = service_grants(&router, &key_id, label).await;
                assert!(
                    grants.iter().all(|grant| {
                        grant["Constraints"]["EncryptionContextSubset"]
                            ["aws:codeartifact:domain"]
                            .as_str()
                            != Some(domain_arn(domain).as_str())
                    }),
                    "case {label:?}: a refused create must leave no grant, got {grants:?}"
                );
            }
            Expected::RelayedDescribeKeyDenial => {
                let caller = service_common::caller_principal::ambient_user_arn();
                let prefix = format!(
                    "User: {caller} is not authorized to perform: kms:DescribeKey on resource: \
                     {key_arn} with an explicit deny in a resource-based policy (Service: \
                     AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: "
                );
                let message = created.message();
                assert_eq!(
                    (created.status, created.code()),
                    (403, "AccessDeniedException".to_string()),
                    "case {label:?}: expected the relayed KMS refusal, got {created:?}"
                );
                assert!(
                    message.starts_with(&prefix) && message.ends_with("; Proxy: null)"),
                    "case {label:?}: expected a message of the form {prefix:?}<request id>\"; \
                     Proxy: null)\", got {message:?}"
                );
                assert_no_domain(&router, domain, label).await;
            }
            Expected::Created => {
                assert_eq!(
                    (
                        created.status,
                        created.body["domain"]["encryptionKey"].as_str()
                    ),
                    (200, Some(key_arn.as_str())),
                    "case {label:?}: the create must be served, got {created:?}"
                );
                let held = grants_of(&router, &key_id, domain)
                    .await
                    .unwrap_or_else(|| panic!("case {label:?}: the domain holds no grant"));
                assert_domain_grant(&held, &key_arn, domain, label);
            }
        }
    }
}
