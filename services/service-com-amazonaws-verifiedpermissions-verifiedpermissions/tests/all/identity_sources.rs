// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the identity-source half of a policy store:
//! `CreateIdentitySource` and the `GetIdentitySource` that reads it back.
//!
//! Every assertion goes over the wire: an awsJson1_0 `POST /` with
//! `X-Amz-Target: VerifiedPermissions.<Operation>`, dispatched through the same
//! `MultiServiceRouter` the emulator binary serves, over ONE shared engine — so
//! a write made by one request is only visible to the next if it really reached
//! state.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The shared request shaper: this suite signs for several regions, so it reaches
// the harness's region-taking caller directly.
use super::harness::call_in;

/// A router serving this service and the Amazon Cognito user-pool service it
/// resolves a `userPoolArn` against, over a fresh shared engine. This suite signs
/// requests for several regions, so it wires its own router rather than taking the
/// harness's.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_verifiedpermissions_verifiedpermissions::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// The region every request in this suite is signed for unless it says otherwise.
const REGION: &str = "us-east-1";

/// Call one operation signed for [`REGION`].
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_in(router, REGION, operation, body).await
}

/// Call one operation, requiring success, and return the parsed body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(status, 200, "{operation} failed: {parsed}");
    parsed
}

/// Create a store with validation mode `OFF` and return its `policyStoreId`.
async fn store(router: &MultiServiceRouter) -> String {
    let created = ok(
        router,
        "CreatePolicyStore",
        &json!({ "validationSettings": { "mode": "OFF" } }),
    )
    .await;
    created["policyStoreId"]
        .as_str()
        .expect("policyStoreId is required on the CreatePolicyStore response")
        .to_string()
}

/// The error code an awsJson1_0 fault carries in `__type`, without its namespace.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The ONE pool-ARN helper this test crate has lives in the shared harness; this
/// suite reaches it rather than shaping a second copy, and seeds the pools it
/// references through the harness too ([`super::harness::user_pool`]) — an
/// identity source can only reference a user pool that exists.
use super::harness::user_pool_arn;

/// `IdentitySourceId`'s published shape: `IS` + 22 base62 characters, inside the
/// modelled `^[a-zA-Z0-9-]*$`.
fn looks_like_an_identity_source_id(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("IS")
        && id[2..].chars().all(|c| c.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------------------
// Create -> Get round trip
// ---------------------------------------------------------------------------

/// Every member of an identity source is read back out of state, across the
/// whole range of configurations a create may carry: both arms of the
/// `Configuration` union, both arms of `OpenIdConnectTokenSelection`, with and
/// without the optional client ids, group configuration, entity-id prefix and
/// `principalEntityType`.
#[tokio::test]
async fn identity_source_round_trips_every_configuration_it_was_created_with() {
    let router = router();
    let store_id = store(&router).await;
    let pool = super::harness::user_pool(&router, "round-trip-pool").await;
    let arn = user_pool_arn(REGION, &pool);
    // Two app clients of that pool: a Cognito source's `clientIds` name app
    // clients OF the pool it points at, so the row that configures them names
    // clients the pool really holds.
    let first_client = crate::is_authorized_with_token::app_client(
        &router,
        &pool,
        "round-trip-client-one",
    )
    .await;
    let second_client = crate::is_authorized_with_token::app_client(
        &router,
        &pool,
        "round-trip-client-two",
    )
    .await;
    // The issuer the model documents for a Cognito user pool:
    // `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>`. The deprecated
    // `details.discoveryUrl` was replaced by that same member and carries the same
    // value.
    let issuer = format!("https://cognito-idp.{REGION}.amazonaws.com/{pool}");
    let discovery = issuer.clone();
    let arn = arn.as_str();

    // (case, request members beside policyStoreId, expected principalEntityType,
    //  expected configuration, expected deprecated details)
    let cases: Vec<(&str, Value, &str, Value, Value)> = vec![
        (
            // No principalEntityType: the create's optional member resolves to
            // the service's default, because every read requires one. No
            // groupConfiguration either, which resolves the same way.
            "cognito-minimal",
            json!({ "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } } }),
            "AWS::Cognito",
            json!({
                "cognitoUserPoolConfiguration": {
                    "userPoolArn": arn,
                    "clientIds": [],
                    "issuer": issuer,
                    "groupConfiguration": { "groupEntityType": "AWS::CognitoGroup" },
                }
            }),
            json!({
                "clientIds": [],
                "userPoolArn": arn,
                "discoveryUrl": discovery,
                "openIdIssuer": "COGNITO",
            }),
        ),
        (
            "cognito-clients-groups-and-entity-type",
            json!({
                "configuration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": arn,
                        "clientIds": [first_client, second_client],
                        "groupConfiguration": { "groupEntityType": "MyCorp::Group" },
                    }
                },
                "principalEntityType": "MyCorp::User",
            }),
            "MyCorp::User",
            json!({
                "cognitoUserPoolConfiguration": {
                    "userPoolArn": arn,
                    "clientIds": [first_client, second_client],
                    "issuer": issuer,
                    "groupConfiguration": { "groupEntityType": "MyCorp::Group" },
                }
            }),
            json!({
                "clientIds": [first_client, second_client],
                "userPoolArn": arn,
                "discoveryUrl": discovery,
                "openIdIssuer": "COGNITO",
            }),
        ),
        (
            "oidc-access-token-only",
            json!({
                "configuration": {
                    "openIdConnectConfiguration": {
                        "issuer": "https://auth.example.com",
                        "tokenSelection": {
                            "accessTokenOnly": {
                                "principalIdClaim": "sub",
                                "audiences": ["https://myapp.example.com"],
                            }
                        },
                    }
                },
                "principalEntityType": "MyCorp::User",
            }),
            "MyCorp::User",
            json!({
                "openIdConnectConfiguration": {
                    "issuer": "https://auth.example.com",
                    "tokenSelection": {
                        "accessTokenOnly": {
                            "principalIdClaim": "sub",
                            "audiences": ["https://myapp.example.com"],
                        }
                    },
                }
            }),
            // `details` describes a Cognito user pool, so an OIDC source has none.
            Value::Null,
        ),
        (
            "oidc-identity-token-with-prefix-and-groups",
            json!({
                "configuration": {
                    "openIdConnectConfiguration": {
                        "issuer": "https://oidc.example.org/tenant",
                        "entityIdPrefix": "MyOIDCProvider",
                        "groupConfiguration": {
                            "groupClaim": "groups",
                            "groupEntityType": "MyCorp::UserGroup",
                        },
                        "tokenSelection": {
                            "identityTokenOnly": {
                                "principalIdClaim": "sub",
                                "clientIds": ["clientone", "clienttwo"],
                            }
                        },
                    }
                },
                "principalEntityType": "MyCorp::Person",
            }),
            "MyCorp::Person",
            json!({
                "openIdConnectConfiguration": {
                    "issuer": "https://oidc.example.org/tenant",
                    "entityIdPrefix": "MyOIDCProvider",
                    "groupConfiguration": {
                        "groupClaim": "groups",
                        "groupEntityType": "MyCorp::UserGroup",
                    },
                    "tokenSelection": {
                        "identityTokenOnly": {
                            "principalIdClaim": "sub",
                            "clientIds": ["clientone", "clienttwo"],
                        }
                    },
                }
            }),
            Value::Null,
        ),
    ];

    let mut seen: Vec<String> = Vec::new();
    for (case, members, principal_entity_type, configuration, details) in cases {
        let mut request = members;
        request["policyStoreId"] = json!(store_id);
        let created = ok(&router, "CreateIdentitySource", &request).await;

        let id = created["identitySourceId"].as_str().unwrap_or_default();
        assert!(
            looks_like_an_identity_source_id(id),
            "case {case:?}: expected an IS-prefixed identity source id, got {id:?}"
        );
        assert!(
            !seen.contains(&id.to_string()),
            "case {case:?}: expected a distinct identity source id, got the already-minted {id:?}"
        );
        seen.push(id.to_string());
        assert_eq!(
            created["policyStoreId"], json!(store_id),
            "case {case:?}: expected the response to name the store it was created in, got {:?}",
            created["policyStoreId"]
        );
        assert_eq!(
            created["createdDate"], created["lastUpdatedDate"],
            "case {case:?}: a just-created identity source was never updated, got {created:?}"
        );

        let got = ok(
            &router,
            "GetIdentitySource",
            &json!({ "policyStoreId": store_id, "identitySourceId": id }),
        )
        .await;
        assert_eq!(
            got["identitySourceId"], json!(id),
            "case {case:?}: expected the read to name the identity source asked for, got {:?}",
            got["identitySourceId"]
        );
        assert_eq!(
            got["policyStoreId"], json!(store_id),
            "case {case:?}: expected the read to name the store, got {:?}",
            got["policyStoreId"]
        );
        assert_eq!(
            got["principalEntityType"], json!(principal_entity_type),
            "case {case:?}: expected principalEntityType {principal_entity_type:?}, got {:?}",
            got["principalEntityType"]
        );
        assert_eq!(
            got["configuration"], configuration,
            "case {case:?}: expected configuration {configuration}, got {:?}",
            got["configuration"]
        );
        assert_eq!(
            got["details"], details,
            "case {case:?}: expected details {details}, got {:?}",
            got["details"]
        );
        assert_eq!(
            got["createdDate"], created["createdDate"],
            "case {case:?}: expected the stored createdDate {:?}, got {:?}",
            created["createdDate"], got["createdDate"]
        );
        assert_eq!(
            got["lastUpdatedDate"], created["lastUpdatedDate"],
            "case {case:?}: expected the stored lastUpdatedDate {:?}, got {:?}",
            created["lastUpdatedDate"], got["lastUpdatedDate"]
        );

        // A policy store holds ONE identity source (the published quota), so the
        // row makes room for the next one once its own round trip has been read
        // back. The ids stay distinct across rows because they are minted from
        // the store's own strictly increasing counter.
        ok(
            &router,
            "DeleteIdentitySource",
            &json!({ "policyStoreId": store_id, "identitySourceId": id }),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// A provider reference the service cannot resolve
// ---------------------------------------------------------------------------

/// A `userPoolArn` naming a pool this emulator does not hold is refused, and
/// persists nothing. The rows differ along WHICH segment of the ARN puts the
/// pool out of reach: the account, the ARN's region, and the region the pool id
/// itself names.
#[tokio::test]
async fn a_user_pool_this_emulator_cannot_resolve_is_refused() {
    let cases: Vec<(&str, String)> = vec![
        (
            // Every resource this emulator holds is in `emulator_account_id()`.
            "another-account",
            "arn:aws:cognito-idp:us-east-1:123456789012:userpool/us-east-1_1a2b3c4d5".to_string(),
        ),
        (
            // A pool has to be in the policy store's own region.
            "another-region",
            user_pool_arn("eu-west-1", "eu-west-1_1a2b3c4d5"),
        ),
        (
            // A user pool id names the region the pool was created in, so an id
            // that disagrees with its own ARN names no pool at all.
            "pool-id-region-disagrees-with-the-arn",
            user_pool_arn(REGION, "eu-west-1_1a2b3c4d5"),
        ),
        (
            // A pool in another partition is not reachable from this one, even
            // with this emulator's own account and the request's own region.
            "another-partition",
            "arn:aws-us-gov:cognito-idp:us-east-1:000000000000:userpool/us-east-1_1a2b3c4d5"
                .to_string(),
        ),
        (
            "another-partition-and-account",
            "arn:aws-us-gov:cognito-idp:us-east-1:210987654321:userpool/us-east-1_9z8y7x6w5"
                .to_string(),
        ),
    ];

    let router = router();
    let store_id = store(&router).await;
    // The pool the fallback row below references really exists, so the only reason
    // a row is refused is the segment of ITS ARN that row changed.
    let live_pool_arn =
        user_pool_arn(REGION, &super::harness::user_pool(&router, "live-pool").await);
    for (case, arn) in cases {
        let (status, body) = call(
            &router,
            "CreateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "clientToken": format!("token-{case}"),
                "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {arn}, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException for {arn}, got {body}"
        );

        // Nothing was persisted — not even the client token, which a refused
        // request must leave unrecorded: re-using it with other parameters
        // succeeds instead of conflicting.
        let replayed = ok(
            &router,
            "CreateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "clientToken": format!("token-{case}"),
                "configuration": {
                    "cognitoUserPoolConfiguration": { "userPoolArn": live_pool_arn },
                },
            }),
        )
        .await;
        assert!(
            looks_like_an_identity_source_id(
                replayed["identitySourceId"].as_str().unwrap_or_default()
            ),
            "case {case:?}: a refused create must record no client token, got {replayed}"
        );

        // A policy store holds ONE identity source (the published quota), so the
        // row makes room for the next one.
        ok(
            &router,
            "DeleteIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "identitySourceId": replayed["identitySourceId"],
            }),
        )
        .await;
    }
}

/// Which pools resolve follows the region the REQUEST is signed for, not one
/// fixed region: the same ARN is accepted in its own region and refused from
/// another.
#[tokio::test]
async fn the_signed_region_decides_which_user_pools_resolve() {
    // (case, signing region, the region the pool is created in, expected status)
    let cases: &[(&str, &str, &str, u16)] = &[
        ("home-region", "us-east-1", "us-east-1", 200),
        ("other-home-region", "eu-west-1", "eu-west-1", 200),
        ("ap-home-region", "ap-southeast-2", "ap-southeast-2", 200),
        ("cross-region", "eu-west-1", "us-east-1", 400),
        ("cross-region-reversed", "us-east-1", "ap-southeast-2", 400),
    ];

    let router = router();
    let store_id = store(&router).await;
    for (case, signing_region, pool_region, expected) in cases {
        // Each row's pool is seeded in the region the row names, so its id names
        // that region and the pool really exists there.
        let pool = super::harness::user_pool_in(&router, pool_region, &format!("pool-{case}")).await;
        let arn = user_pool_arn(pool_region, &pool);
        let (status, body) = call_in(
            &router,
            signing_region,
            "CreateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } },
            }),
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected HTTP {expected} for {arn} signed for {signing_region}, \
             got {status} {body}"
        );
        if *expected == 200 {
            // The issuer is derived from the pool's own region, whichever it is.
            let id = body["identitySourceId"].as_str().unwrap_or_default();
            let got = call_in(
                &router,
                signing_region,
                "GetIdentitySource",
                &json!({ "policyStoreId": store_id, "identitySourceId": id }),
            )
            .await
            .1;
            let expected_issuer = format!("https://cognito-idp.{pool_region}.amazonaws.com/{pool}");
            assert_eq!(
                got["configuration"]["cognitoUserPoolConfiguration"]["issuer"],
                json!(expected_issuer),
                "case {case:?}: expected issuer {expected_issuer}, got {got}"
            );
            // A policy store holds ONE identity source (the published quota), so
            // the row makes room for the next one.
            call_in(
                &router,
                signing_region,
                "DeleteIdentitySource",
                &json!({ "policyStoreId": store_id, "identitySourceId": id }),
            )
            .await;
        } else {
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected a ValidationException for {arn}, got {body}"
            );
        }
    }
}

/// An OIDC identity source generates principals of an entity type only the
/// caller can name, so a create that omits `principalEntityType` for one is
/// refused rather than given a Cognito default.
#[tokio::test]
async fn an_oidc_identity_source_needs_a_principal_entity_type() {
    let router = router();
    let store_id = store(&router).await;
    let configuration = json!({
        "openIdConnectConfiguration": {
            "issuer": "https://auth.example.com",
            "tokenSelection": { "accessTokenOnly": { "principalIdClaim": "sub" } },
        }
    });

    let (status, body) = call(
        &router,
        "CreateIdentitySource",
        &json!({ "policyStoreId": store_id, "configuration": configuration }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"oidc-without-principal-entity-type\": expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case \"oidc-without-principal-entity-type\": expected a ValidationException, got {body}"
    );

    // The same configuration WITH the entity type is accepted.
    let created = ok(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "configuration": configuration,
            "principalEntityType": "MyCorp::User",
        }),
    )
    .await;
    assert!(
        looks_like_an_identity_source_id(created["identitySourceId"].as_str().unwrap_or_default()),
        "case \"oidc-with-principal-entity-type\": expected an identity source id, got {created}"
    );
}

// ---------------------------------------------------------------------------
// Resources that do not exist
// ---------------------------------------------------------------------------

/// A reference to a policy store or an identity source that does not exist is a
/// 404 `ResourceNotFoundException` naming the resource that was not found —
/// including an identity source read through a DIFFERENT store, because an
/// identity source belongs to the store it was created in.
#[tokio::test]
async fn an_unknown_policy_store_or_identity_source_is_not_found() {
    let router = router();
    let store_id = store(&router).await;
    let other_store_id = store(&router).await;
    let pool_arn = user_pool_arn(REGION, &super::harness::user_pool(&router, "not-found-pool").await);
    let created = ok(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": pool_arn } },
        }),
    )
    .await;
    let id = created["identitySourceId"]
        .as_str()
        .expect("identitySourceId is required on the CreateIdentitySource response")
        .to_string();

    // (case, operation, request, expected resourceType)
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "create-in-an-unknown-store",
            "CreateIdentitySource",
            json!({
                "policyStoreId": "PSdoesnotexist11111111",
                "configuration": {
                    "cognitoUserPoolConfiguration": { "userPoolArn": pool_arn },
                },
            }),
            "POLICY_STORE",
        ),
        (
            "create-under-an-unknown-alias",
            "CreateIdentitySource",
            json!({
                "policyStoreId": "policy-store-alias/not-an-alias",
                "configuration": {
                    "cognitoUserPoolConfiguration": { "userPoolArn": pool_arn },
                },
            }),
            // The reference named an ALIAS, so the alias is the resource reported
            // missing — `ResourceNotFoundException$resourceType` is "the resource
            // type of the resource referenced in the failed request".
            "POLICY_STORE_ALIAS",
        ),
        (
            "get-from-an-unknown-store",
            "GetIdentitySource",
            json!({ "policyStoreId": "PSdoesnotexist11111111", "identitySourceId": id }),
            "POLICY_STORE",
        ),
        (
            "get-an-unknown-identity-source",
            "GetIdentitySource",
            json!({ "policyStoreId": store_id, "identitySourceId": "ISdoesnotexist11111111" }),
            "IDENTITY_SOURCE",
        ),
        (
            "get-through-another-store",
            "GetIdentitySource",
            json!({ "policyStoreId": other_store_id, "identitySourceId": id }),
            "IDENTITY_SOURCE",
        ),
    ];

    for (case, operation, request, resource_type) in cases {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            body["resourceType"], json!(resource_type),
            "case {case:?}: expected resourceType {resource_type:?}, got {:?}",
            body["resourceType"]
        );
    }
}

// ---------------------------------------------------------------------------
// Idempotency
// ---------------------------------------------------------------------------
/// A replayed `clientToken` answers with the identity source the first call
/// created; the same token with different parameters conflicts. The rows differ
/// along WHICH parameter changed.
#[tokio::test]
async fn a_replayed_client_token_answers_with_the_identity_source_it_created() {
    let router = router();
    let store_id = store(&router).await;
    let arn = user_pool_arn(REGION, &super::harness::user_pool(&router, "replay-pool").await);
    // The row that changes the pool names a SECOND pool that also exists, so what
    // the conflict is about is the changed parameter and not an unresolvable ARN.
    let other_arn =
        user_pool_arn(REGION, &super::harness::user_pool(&router, "replay-other-pool").await);
    let first = json!({
        "policyStoreId": store_id,
        "clientToken": "11111111-2222-3333-4444-555555555555",
        "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } },
        "principalEntityType": "MyCorp::User",
    });

    let created = ok(&router, "CreateIdentitySource", &first).await;
    let id = created["identitySourceId"].as_str().unwrap_or_default();
    let replayed = ok(&router, "CreateIdentitySource", &first).await;
    assert_eq!(
        replayed, created,
        "case \"same-token-same-parameters\": expected the first result {created}, got {replayed}"
    );

    // Each row changes exactly one parameter under the same token.
    let conflicts: Vec<(&str, Value)> = vec![
        (
            "principal-entity-type-changed",
            json!({
                "policyStoreId": store_id,
                "clientToken": "11111111-2222-3333-4444-555555555555",
                "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } },
                "principalEntityType": "MyCorp::Person",
            }),
        ),
        (
            "user-pool-changed",
            json!({
                "policyStoreId": store_id,
                "clientToken": "11111111-2222-3333-4444-555555555555",
                "configuration": {
                    "cognitoUserPoolConfiguration": { "userPoolArn": other_arn },
                },
                "principalEntityType": "MyCorp::User",
            }),
        ),
        (
            "client-ids-added",
            json!({
                "policyStoreId": store_id,
                "clientToken": "11111111-2222-3333-4444-555555555555",
                "configuration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": arn,
                        "clientIds": ["a1b2c3d4e5f6g7h8i9j0kalbmc"],
                    }
                },
                "principalEntityType": "MyCorp::User",
            }),
        ),
        (
            "provider-kind-changed",
            json!({
                "policyStoreId": store_id,
                "clientToken": "11111111-2222-3333-4444-555555555555",
                "configuration": {
                    "openIdConnectConfiguration": {
                        "issuer": "https://auth.example.com",
                        "tokenSelection": { "accessTokenOnly": { "principalIdClaim": "sub" } },
                    }
                },
                "principalEntityType": "MyCorp::User",
            }),
        ),
    ];

    for (case, request) in conflicts {
        let (status, body) = call(&router, "CreateIdentitySource", &request).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ConflictException",
            "case {case:?}: expected a ConflictException, got {body}"
        );
        assert_eq!(
            body["resources"],
            json!([{ "resourceId": id, "resourceType": "IDENTITY_SOURCE" }]),
            "case {case:?}: expected the conflict to name {id}, got {:?}",
            body["resources"]
        );
    }

    // A different token creates a second, distinct identity source — once the
    // first is deleted, since a policy store holds ONE identity source (the
    // published quota). The ids stay distinct because they are minted from the
    // store's own strictly increasing counter.
    ok(
        &router,
        "DeleteIdentitySource",
        &json!({ "policyStoreId": store_id, "identitySourceId": id }),
    )
    .await;
    let other = ok(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "clientToken": "66666666-7777-8888-9999-000000000000",
            "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } },
            "principalEntityType": "MyCorp::User",
        }),
    )
    .await;
    assert_ne!(
        other["identitySourceId"], created["identitySourceId"],
        "case \"another-token\": expected a distinct identity source, got {other}"
    );
}

// ---------------------------------------------------------------------------
// The per-store bound
// ---------------------------------------------------------------------------

/// A store at its identity-source bound refuses the next create with the
/// modelled 402 `ServiceQuotaExceededException`, and the sources it already
/// holds are still readable. Two rows: the create that reaches the bound, and
/// the one past it.
#[tokio::test]
async fn a_store_at_its_identity_source_bound_refuses_the_next_one() {
    // The bound this crate publishes, so the test follows the constant rather
    // than a copy of its value.
    let bound = service_com_amazonaws_verifiedpermissions_verifiedpermissions::state::MAX_IDENTITY_SOURCES_PER_STORE;

    let router = router();
    let store_id = store(&router).await;
    let mut first_id = String::new();
    for index in 0..bound {
        // Each source references a pool of its own, every one of them seeded, so
        // the only thing that stops the next create is the bound.
        let pool = super::harness::user_pool(&router, &format!("bound-pool{index}")).await;
        let created = ok(
            &router,
            "CreateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "configuration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": user_pool_arn(REGION, &pool),
                    }
                },
            }),
        )
        .await;
        if index == 0 {
            first_id = created["identitySourceId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
    }

    let one_too_many = super::harness::user_pool(&router, "bound-pool-one-too-many").await;
    let (status, body) = call(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "configuration": {
                "cognitoUserPoolConfiguration": {
                    "userPoolArn": user_pool_arn(REGION, &one_too_many),
                }
            },
        }),
    )
    .await;
    assert_eq!(
        status, 402,
        "case \"one-past-the-bound\": expected HTTP 402 after {bound} identity sources, \
         got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ServiceQuotaExceededException",
        "case \"one-past-the-bound\": expected a ServiceQuotaExceededException, got {body}"
    );
    assert_eq!(
        body["resourceType"], json!("IDENTITY_SOURCE"),
        "case \"one-past-the-bound\": expected resourceType IDENTITY_SOURCE, got {:?}",
        body["resourceType"]
    );
    assert_eq!(
        body["resourceId"], json!(store_id),
        "case \"one-past-the-bound\": expected the refusal to name the store, got {:?}",
        body["resourceId"]
    );

    // The refusal changed nothing: what the store already holds still reads back.
    let got = ok(
        &router,
        "GetIdentitySource",
        &json!({ "policyStoreId": store_id, "identitySourceId": first_id }),
    )
    .await;
    assert_eq!(
        got["identitySourceId"], json!(first_id),
        "case \"at-the-bound\": expected the first identity source to still read back, got {got}"
    );
}

/// The sentence the identity-source quota refusal carries, written out here
/// rather than imported, so the test states it independently of the code that
/// renders it.
const IDENTITY_SOURCE_LIMIT_MESSAGE: &str = "Identity Source Limit Exceeded.";

/// RULE: the quota counts ONE policy store's own identity sources, so a store
/// that already holds its quota refuses the next create with the modelled 402
/// naming that store, keeps exactly the source it had, and the very provider it
/// refused still attaches to a DIFFERENT store.
///
/// The rows span what the second create describes: another Cognito user pool, the
/// same pool again, an OIDC provider beside a Cognito one, and a second OIDC
/// provider — none of which the quota distinguishes, because what it counts is
/// the store's sources.
#[tokio::test]
async fn the_identity_source_quota_counts_one_stores_own_sources() {
    let router = router();
    let first_pool = user_pool_arn(
        REGION,
        &super::harness::user_pool(&router, "quota-pool-one").await,
    );
    let second_pool = user_pool_arn(
        REGION,
        &super::harness::user_pool(&router, "quota-pool-two").await,
    );
    let cognito = |arn: &str| {
        json!({ "configuration": { "cognitoUserPoolConfiguration": { "userPoolArn": arn } } })
    };
    let oidc = |issuer: &str| {
        json!({
            "principalEntityType": "MyCorp::Person",
            "configuration": {
                "openIdConnectConfiguration": {
                    "issuer": issuer,
                    "tokenSelection": { "accessTokenOnly": { "principalIdClaim": "sub" } },
                }
            },
        })
    };

    // (case, the create that fills the store, the create the quota refuses)
    let cases: Vec<(&str, Value, Value)> = vec![
        (
            "another Cognito user pool",
            cognito(&first_pool),
            cognito(&second_pool),
        ),
        (
            "the same Cognito user pool again",
            cognito(&first_pool),
            cognito(&first_pool),
        ),
        (
            "an OIDC provider beside a Cognito one",
            cognito(&first_pool),
            oidc("https://accounts.example.com"),
        ),
        (
            "a second OIDC provider",
            oidc("https://accounts.example.com"),
            oidc("https://login.example.org"),
        ),
    ];

    for (case, fills, refused) in &cases {
        let store_a = store(&router).await;
        let store_b = store(&router).await;
        let addressed = |members: &Value, store: &str| {
            let mut request = members.clone();
            request["policyStoreId"] = json!(store);
            request
        };

        let created = ok(&router, "CreateIdentitySource", &addressed(fills, &store_a)).await;
        let held = created["identitySourceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let (status, body) = call(
            &router,
            "CreateIdentitySource",
            &addressed(refused, &store_a),
        )
        .await;
        assert_eq!(
            status, 402,
            "case {case:?}: expected HTTP 402 on a store at its quota, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ServiceQuotaExceededException",
            "case {case:?}: unexpected error code, got {body}"
        );
        assert_eq!(
            body["message"], json!(IDENTITY_SOURCE_LIMIT_MESSAGE),
            "case {case:?}: expected the message {IDENTITY_SOURCE_LIMIT_MESSAGE:?}, got {body}"
        );
        assert_eq!(
            body["resourceType"], json!("IDENTITY_SOURCE"),
            "case {case:?}: expected resourceType IDENTITY_SOURCE, got {body}"
        );
        assert_eq!(
            body["resourceId"], json!(store_a),
            "case {case:?}: expected the refusal to name the store at its quota, got {body}"
        );

        // The store keeps exactly the source it had: the refusal minted nothing.
        let listed = ok(
            &router,
            "ListIdentitySources",
            &json!({ "policyStoreId": store_a }),
        )
        .await;
        let ids: Vec<String> = listed["identitySources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| {
                item["identitySourceId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            ids,
            vec![held.clone()],
            "case {case:?}: expected the store to hold only {held}, got {listed}"
        );

        // The quota is the STORE's: the very provider it refused is accepted by
        // another store.
        let elsewhere = ok(
            &router,
            "CreateIdentitySource",
            &addressed(refused, &store_b),
        )
        .await;
        assert!(
            looks_like_an_identity_source_id(
                elsewhere["identitySourceId"].as_str().unwrap_or_default()
            ),
            "case {case:?}: expected another store to accept the refused provider, got \
             {elsewhere}"
        );
    }
}

// ---------------------------------------------------------------------------
// The deprecated `discoveryUrl`
// ---------------------------------------------------------------------------

/// The deprecated `discoveryUrl` of one reported identity source: it carries the
/// issuer the SAME response reports for the source, and that issuer is the one
/// `expected_issuer` names.
fn assert_discovery_url_is_the_issuer(
    case: &str,
    reader: &str,
    reported: &Value,
    expected_issuer: &str,
) {
    let issuer = &reported["configuration"]["cognitoUserPoolConfiguration"]["issuer"];
    let discovery = &reported["details"]["discoveryUrl"];
    assert_eq!(
        issuer,
        &json!(expected_issuer),
        "case {case:?} read through {reader}: expected issuer {expected_issuer:?}, \
         got {issuer:?} in {reported}"
    );
    assert_eq!(
        discovery, issuer,
        "case {case:?} read through {reader}: the deprecated discoveryUrl carries the issuer \
         {issuer:?}, got {discovery:?}"
    );
}

/// RULE: the deprecated `discoveryUrl` of a Cognito identity source — the member
/// the model marks "replaced by configuration.cognitoUserPoolConfiguration.issuer"
/// — carries exactly that issuer identifier of the user pool the source points at,
/// with no path appended to it.
///
/// The rows move both variable parts of the issuer the service reports (the pool's
/// Region and the pool itself) and what else the source carries beside it (no app
/// client id, one, two). Every row is checked through BOTH readers of the
/// deprecated view, `GetIdentitySource` and `ListIdentitySources`, and once more
/// after an `UpdateIdentitySource` has rewritten the source, since every read
/// reaches the same projection.
#[tokio::test]
async fn the_deprecated_discovery_url_is_the_reported_issuer() {
    // (case, the Region the store and the pool live in, how many app clients the
    //  source names)
    let cases: &[(&str, &str, usize)] = &[
        ("home-region-no-client-ids", "us-east-1", 0),
        ("home-region-one-client-id", "us-east-1", 1),
        ("eu-region-two-client-ids", "eu-west-1", 2),
        ("ap-region-one-client-id", "ap-southeast-2", 1),
    ];

    let router = router();
    for (case, region, clients) in cases {
        let store_id = super::harness::store_with_validation_off_in(&router, region).await;
        let pool =
            super::harness::user_pool_in(&router, region, &format!("discovery-pool-{case}")).await;
        let arn = user_pool_arn(region, &pool);
        // `clientIds` names app clients OF the pool the source points at, so each
        // one is minted by the service that owns pools.
        let mut client_ids: Vec<String> = Vec::new();
        for index in 0..*clients {
            let created = super::harness::cognito_in(
                &router,
                region,
                "CreateUserPoolClient",
                &json!({
                    "UserPoolId": pool,
                    "ClientName": format!("discovery-client-{case}-{index}"),
                }),
            )
            .await;
            client_ids.push(
                created["UserPoolClient"]["ClientId"]
                    .as_str()
                    .expect("a minted app client id")
                    .to_string(),
            );
        }
        // The issuer the model documents for a Cognito user pool, with both of its
        // variable parts taken from this row:
        // `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>`.
        let expected_issuer = format!("https://cognito-idp.{region}.amazonaws.com/{pool}");

        let created = super::harness::ok_in(
            &router,
            region,
            "CreateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "configuration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": arn,
                        "clientIds": client_ids,
                    }
                },
            }),
        )
        .await;
        let id = created["identitySourceId"]
            .as_str()
            .expect("identitySourceId is required on the CreateIdentitySource response")
            .to_string();

        let got = super::harness::ok_in(
            &router,
            region,
            "GetIdentitySource",
            &json!({ "policyStoreId": store_id, "identitySourceId": id }),
        )
        .await;
        assert_discovery_url_is_the_issuer(case, "GetIdentitySource", &got, &expected_issuer);

        let listed = super::harness::ok_in(
            &router,
            region,
            "ListIdentitySources",
            &json!({ "policyStoreId": store_id }),
        )
        .await;
        let item = listed["identitySources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|item| item["identitySourceId"] == json!(id))
            .unwrap_or_else(|| panic!("case {case:?}: {id} must be listed, got {listed}"));
        assert_discovery_url_is_the_issuer(case, "ListIdentitySources", &item, &expected_issuer);

        // The source is rewritten — the client ids it names are dropped — and the
        // pool it points at, so the issuer both members carry, is unchanged.
        super::harness::ok_in(
            &router,
            region,
            "UpdateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "identitySourceId": id,
                "updateConfiguration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": arn,
                        "clientIds": [],
                    }
                },
            }),
        )
        .await;
        let after = super::harness::ok_in(
            &router,
            region,
            "GetIdentitySource",
            &json!({ "policyStoreId": store_id, "identitySourceId": id }),
        )
        .await;
        assert_discovery_url_is_the_issuer(
            case,
            "GetIdentitySource after UpdateIdentitySource",
            &after,
            &expected_issuer,
        );
    }
}

// ---------------------------------------------------------------------------
// Where the reported endpoint URLs POINT
// ---------------------------------------------------------------------------

/// The path an OpenID Connect provider publishes its discovery document under
/// (OpenID Connect Discovery 1.0 section 4), which is where a relying party
/// holding an issuer starts.
const DISCOVERY_PATH: &str = "/.well-known/openid-configuration";

/// The DNS zone AWS publishes its OWN service endpoints in. No URL this emulator
/// hands a caller to fetch later may announce a host inside it: nothing on the
/// machine this emulator runs on answers there.
const AWS_ENDPOINT_ZONE: &str = ".amazonaws.com";

/// The authority and the path of an absolute `https` URL — the two halves a client
/// needs to dial it: the host it resolves, and the path it asks that host for.
fn dialled_parts(url: &str) -> (&str, &str) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("a published URL is an absolute https URL, got {url:?}"));
    match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash..]),
        None => (rest, "/"),
    }
}

/// DIAL `url` the way a relying party fetches a published document: an anonymous
/// GET of its path, at the authority the URL itself names.
async fn fetch(router: &MultiServiceRouter, url: &str) -> (u16, Value) {
    let (authority, path) = dialled_parts(url);
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("the fetch request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, body)
}

/// Both URL members one reader reports for a Cognito source: the `issuer` of its
/// configuration detail and the deprecated `details.discoveryUrl`.
fn reported_endpoint_urls(case: &str, reader: &str, reported: &Value) -> (String, String) {
    let member = |name: &str, value: &Value| {
        value.as_str().map(str::to_string).unwrap_or_else(|| {
            panic!("case {case:?} read through {reader}: {name} is reported, got {reported}")
        })
    };
    (
        member(
            "configuration.cognitoUserPoolConfiguration.issuer",
            &reported["configuration"]["cognitoUserPoolConfiguration"]["issuer"],
        ),
        member("details.discoveryUrl", &reported["details"]["discoveryUrl"]),
    )
}

/// Assert both URL members of one reader's report carry `expected` — the issuer
/// the referenced pool publishes — and that neither announces an address of AWS's
/// own, which this emulator does not answer on.
fn assert_endpoint_urls(case: &str, reader: &str, reported: &Value, expected: &str) {
    let (issuer, discovery) = reported_endpoint_urls(case, reader, reported);
    assert_eq!(
        issuer, expected,
        "case {case:?} read through {reader}: expected the issuer the pool publishes \
         {expected:?}, got {issuer:?}"
    );
    assert_eq!(
        discovery, issuer,
        "case {case:?} read through {reader}: the deprecated discoveryUrl carries that same \
         issuer {issuer:?}, got {discovery:?}"
    );
    for (name, url) in [("issuer", &issuer), ("discoveryUrl", &discovery)] {
        let (authority, _) = dialled_parts(url);
        // The HOST the authority names, read with the workspace's own reading of it
        // so a port does not hide the zone behind it.
        let host = service_common::data_plane_addressing::host_only(authority);
        assert!(
            !host.ends_with(AWS_ENDPOINT_ZONE),
            "case {case:?} read through {reader}: {name} has to announce an address this \
             emulator answers on, got the AWS endpoint host {host:?} in {url:?}"
        );
    }
}

/// RULE: a URL this emulator hands a caller to FETCH or FOLLOW later carries the
/// authority of the emulator endpoint the resource it describes is reached at,
/// with the published path shape unchanged — so for a Cognito user-pool identity
/// source both URL members of the reported detail
/// (`CognitoUserPoolConfigurationDetail$issuer`, "the OpenID Connect (OIDC)
/// `issuer` ID of the Amazon Cognito user pool", and the deprecated
/// `IdentitySourceDetails$discoveryUrl` it replaced) are the issuer the referenced
/// POOL itself publishes: the pool's id under the endpoint of this emulator that
/// pool was created through.
///
/// The rows differ along what the rule generalises over: which endpoint of this
/// emulator the pool was created through (an IPv4 loopback literal with a port and
/// without one, the loopback name with a port, a bracketed IPv6 literal with a
/// port), the pool's Region, and how many app clients the source names beside the
/// URLs. Every row is read through all three readers of a stored source —
/// `GetIdentitySource`, `ListIdentitySources`, and `GetIdentitySource` once more
/// after an `UpdateIdentitySource` has rewritten the source, so the two write paths
/// cannot drift — and each reported URL is then DIALLED, which is what shows the
/// announced address is one this emulator answers on.
#[tokio::test]
async fn reported_endpoint_urls_lead_back_to_this_emulator() {
    // (case, the endpoint of this emulator the pool was created through, the
    //  pool's Region, how many app clients the source names)
    let cases: &[(&str, &str, &str, usize)] = &[
        ("ipv4-loopback-with-port", "127.0.0.1:9297", "us-east-1", 0),
        ("loopback-name-with-port", "localhost:4566", "eu-west-1", 1),
        ("ipv4-loopback-no-port", "127.0.0.1", "us-west-2", 2),
        ("ipv6-loopback-with-port", "[::1]:9297", "ap-southeast-2", 1),
    ];

    let router = router();
    for (case, endpoint, region, clients) in cases {
        // The pool is created THROUGH this endpoint, which is the address it keeps
        // as the one it publishes its documents on, and so the authority an
        // identity source referencing it reports.
        let pool = super::harness::user_pool_at(
            &router,
            endpoint,
            region,
            &format!("endpoint-pool-{case}"),
        )
        .await;
        let arn = user_pool_arn(region, &pool);
        // `clientIds` names app clients OF the pool the source points at, so each
        // one is minted by the service that owns pools.
        let mut client_ids: Vec<String> = Vec::new();
        for index in 0..*clients {
            let created = super::harness::cognito_at(
                &router,
                endpoint,
                region,
                "CreateUserPoolClient",
                &json!({
                    "UserPoolId": pool,
                    "ClientName": format!("endpoint-client-{case}-{index}"),
                }),
            )
            .await;
            client_ids.push(
                created["UserPoolClient"]["ClientId"]
                    .as_str()
                    .expect("a minted app client id")
                    .to_string(),
            );
        }
        // The issuer this pool publishes: its own id under the address it was
        // created through, which is the one authority a client that reached this
        // emulator resolves.
        let expected = format!("https://{endpoint}/{pool}");

        let store_id = super::harness::store_with_validation_off_in(&router, region).await;
        let created = super::harness::ok_in(
            &router,
            region,
            "CreateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "configuration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": arn,
                        "clientIds": client_ids,
                    }
                },
            }),
        )
        .await;
        let id = created["identitySourceId"]
            .as_str()
            .expect("identitySourceId is required on the CreateIdentitySource response")
            .to_string();

        let got = super::harness::ok_in(
            &router,
            region,
            "GetIdentitySource",
            &json!({ "policyStoreId": store_id, "identitySourceId": id }),
        )
        .await;
        assert_endpoint_urls(case, "GetIdentitySource", &got, &expected);

        let listed = super::harness::ok_in(
            &router,
            region,
            "ListIdentitySources",
            &json!({ "policyStoreId": store_id }),
        )
        .await;
        let item = listed["identitySources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|item| item["identitySourceId"] == json!(id))
            .unwrap_or_else(|| panic!("case {case:?}: {id} must be listed, got {listed}"));
        assert_endpoint_urls(case, "ListIdentitySources", &item, &expected);

        // The source is rewritten — the app clients it names are dropped — and the
        // pool it points at, so the URLs both members carry, is unchanged: the
        // update path announces the address the create path announced.
        super::harness::ok_in(
            &router,
            region,
            "UpdateIdentitySource",
            &json!({
                "policyStoreId": store_id,
                "identitySourceId": id,
                "updateConfiguration": {
                    "cognitoUserPoolConfiguration": {
                        "userPoolArn": arn,
                        "clientIds": [],
                    }
                },
            }),
        )
        .await;
        let after = super::harness::ok_in(
            &router,
            region,
            "GetIdentitySource",
            &json!({ "policyStoreId": store_id, "identitySourceId": id }),
        )
        .await;
        assert_endpoint_urls(
            case,
            "GetIdentitySource after UpdateIdentitySource",
            &after,
            &expected,
        );

        // And the announced address really leads back here: the discovery document
        // under the reported issuer is served by this emulator and STATES that same
        // issuer, which is what a relying party checks before it trusts the key set
        // the document locates.
        let (issuer, _) = reported_endpoint_urls(case, "GetIdentitySource", &got);
        let (status, document) = fetch(&router, &format!("{issuer}{DISCOVERY_PATH}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the discovery document under the reported issuer {issuer:?} is \
             served by this emulator, got {status} with {document}"
        );
        assert_eq!(
            document["issuer"].as_str(),
            Some(issuer.as_str()),
            "case {case:?}: the document under {issuer:?} states that issuer as its own, got \
             {:?}",
            document["issuer"]
        );
        // The key set that document locates is served here too, so a party that
        // bootstrapped from the reported URL can verify a token of this pool.
        let jwks_uri = document["jwks_uri"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the document locates a key set, got {document}")
            })
            .to_string();
        let (status, key_set) = fetch(&router, &jwks_uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key set at {jwks_uri:?} is served by this emulator, got {status} \
             with {key_set}"
        );
        assert!(
            key_set["keys"]
                .as_array()
                .is_some_and(|keys| !keys.is_empty()),
            "case {case:?}: the key set at {jwks_uri:?} publishes a signing key, got {key_set}"
        );
    }
}

/// The `iss` claim of one token the pool minted, read with this workspace's own reading of a
/// compact JWS rather than a second decoder written here.
fn issuer_claim(case: &str, token: &str) -> String {
    let read = service_common::jwt::read_unsecured(token)
        .unwrap_or_else(|defect| panic!("case {case:?}: {token:?} is a compact JWS ({defect:?})"));
    read.claim_str("iss")
        .unwrap_or_else(|| panic!("case {case:?}: a minted token carries a string iss claim"))
        .to_string()
}

/// RULE: the OIDC issuer this service reports for ANOTHER service's resource is the issuer
/// that resource publishes — so the `issuer` of a Cognito user-pool identity source, and the
/// deprecated `details.discoveryUrl` it replaced, are the very string the named pool stamps
/// into the `iss` claim of every token it mints. One pool has ONE issuer, whichever side of
/// the emulator is asked, and a source whose pool is GONE still reports the issuer its stored
/// ARN names, which is the member the model requires of it.
///
/// The rows span what the rule generalises over: TWO pools (so a reported issuer names its
/// own pool rather than the emulator), both tokens a sign-in mints (the access token and the
/// identity token), both readers of a stored source (`GetIdentitySource` and
/// `ListIdentitySources`), and a pool deleted out from under its source.
///
/// Relocated here from the router's own test target, whose single test binary links every
/// service crate of the workspace and has to stay inside the x86-64 link budget: this rule
/// needs this service and the user-pool service this crate already depends on — both of which
/// [`super::harness::router`] mounts on one engine, exactly as the emulator's own binary
/// mounts them — so it belongs in this crate's test binary.
#[tokio::test]
async fn an_identity_source_reports_the_issuer_its_user_pool_mints_tokens_under() {
    let router = super::harness::router();

    // (the case, the pool, the source's store, the issuer the source reports)
    let mut reported: Vec<(&str, String, String, String)> = Vec::new();
    for case in ["the first pool of the store", "a second pool beside it"] {
        let pool = super::harness::user_pool(&router, &format!("issuer-pool-{}", reported.len()))
            .await;
        let client = super::is_authorized_with_token::app_client(
            &router,
            &pool,
            &format!("issuer-app-{}", reported.len()),
        )
        .await;
        let signed_in = super::is_authorized_with_token::sign_in(
            &router,
            &pool,
            &client,
            "issuer-user",
            &[],
            &json!([]),
        )
        .await;
        // A policy store holds ONE identity source, so each pool's source gets a store of its
        // own: the issuer a read reports is the POOL's and names no store.
        let store = store(&router).await;
        let source = super::is_authorized_with_token::identity_source(
            &router,
            &store,
            &pool,
            &[&client],
            None,
        )
        .await;

        let read = ok(
            &router,
            "GetIdentitySource",
            &json!({ "policyStoreId": &store, "identitySourceId": &source }),
        )
        .await;
        let (issuer, discovery_url) = reported_endpoint_urls(case, "GetIdentitySource", &read);
        assert_eq!(
            discovery_url, issuer,
            "case {case:?}: the deprecated discoveryUrl carries the reported issuer {issuer:?}, \
             got {discovery_url:?}"
        );

        // What the POOL says: every token that sign-in minted claims the same issuer.
        for (token_case, token) in [
            ("the access token of a sign-in", &signed_in.access_token),
            ("the identity token of a sign-in", &signed_in.id_token),
        ] {
            let claimed = issuer_claim(token_case, token);
            assert_eq!(
                claimed, issuer,
                "case {case:?}: {token_case} must claim the issuer the source reports \
                 {issuer:?}, got {claimed:?}"
            );
        }

        // The other reader of a stored source reports that same issuer.
        let listed = ok(
            &router,
            "ListIdentitySources",
            &json!({ "policyStoreId": &store }),
        )
        .await;
        let item = listed["identitySources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|item| item["identitySourceId"] == json!(source))
            .unwrap_or_else(|| panic!("case {case:?}: {source} must be listed, got {listed}"));
        let (listed_issuer, listed_discovery) =
            reported_endpoint_urls(case, "ListIdentitySources", &item);
        assert_eq!(
            (listed_issuer.as_str(), listed_discovery.as_str()),
            (issuer.as_str(), issuer.as_str()),
            "case {case:?}: ListIdentitySources reports the same issuer in both members, \
             expected {issuer:?}"
        );

        reported.push((case, pool, store, issuer));
    }

    // One issuer per POOL, not one per emulator.
    assert_ne!(
        reported[0].3, reported[1].3,
        "two pools must report two issuers, got {:?} twice",
        reported[0].3
    );

    // A pool that is GONE publishes nothing, and the source still reports the member the model
    // requires: the issuer the ARN it stored names.
    let (case, pool, store, issuer) = reported[1].clone();
    super::harness::delete_user_pool(&router, &pool).await;
    let sources = ok(
        &router,
        "ListIdentitySources",
        &json!({ "policyStoreId": &store }),
    )
    .await;
    let orphaned = sources["identitySources"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the source outlives its pool, got {sources}"));
    let (after, _) = reported_endpoint_urls(case, "ListIdentitySources after DeleteUserPool", &orphaned);
    assert_eq!(
        after, issuer,
        "case {case:?}: a source whose pool is gone reports the issuer its stored ARN names \
         {issuer:?}, got {after:?}"
    );
}
