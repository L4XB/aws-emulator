// SPDX-License-Identifier: CC0-1.0

//! What this service answers an ARN member handed an ARN of the WRONG RESOURCE TYPE, end
//! to end over HTTP.
//!
//! The rule under test holds for the whole service rather than for one operation: every
//! ARN member names one resource type — a `GatewayARN` a gateway, a `FileShareARN` a file
//! share, a `PoolARN` a custom tape pool — and the ARN itself carries the type of the
//! resource it names, so a member handed an ARN of another type (or a value that is no ARN
//! of this service at all) was handed a value it does not accept. That is a MALFORMED
//! PARAMETER: HTTP 400 with the one modelled client error, `error.errorCode`
//! `InvalidParameters`, and the message "Invalid resource " followed by the value the
//! request supplied — decided before anything is looked up, so it is never reported as the
//! benign "that resource is not there" a caller's cleanup path swallows.
//!
//! The not-found path stays for the ARNs that really do name the member's resource type,
//! which is the second rule checked here, over the same operations.
//!
//! The request harness (`emulator`, `call`, `Answer` and the signing constants) is the
//! gateway suite's — see `gateway_nfs_share_lifecycle`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_nfs_share_lifecycle::{
    call, emulator, Answer, ACCOUNT_ID, INVALID_GATEWAY_REQUEST, REGION,
};

/// The `error.errorCode` a refusal carries when a member's value is one the service does
/// not accept. Spelled out here rather than imported, so changing the implementation's
/// code fails this suite. It is a member of this service's `ErrorCode` enum
/// (`smithy_query(query="shape",shape="ErrorCode")`).
const INVALID_PARAMETERS: &str = "InvalidParameters";

/// The fixed half of that refusal's message; the ARN the request supplied follows it.
const INVALID_RESOURCE_PREFIX: &str = "Invalid resource ";

/// The `error.errorCode` values a refusal carries when a CORRECTLY typed ARN names no
/// stored resource of its kind — the path a wrong-typed ARN must never reach.
///
/// These rows pin WHICH path a correctly typed ARN keeps, not the wording of that path's
/// refusal: this service's `ErrorCode` enum lists a `<Resource>NotFound` member per kind it
/// carries (`GatewayNotFound`, `VolumeNotFound`, `SnapshotNotFound`,
/// `TapeCartridgeNotFound`, …) but none for a file share or a custom tape pool, so those
/// two spellings follow that convention rather than the shipped enum, and what the rule
/// under test needs of them is only that they are NOT the malformed-parameter refusal.
/// The sibling lifecycle suites own their wording.
const GATEWAY_NOT_FOUND: &str = "GatewayNotFound";
const FILE_SHARE_NOT_FOUND: &str = "FileShareNotFound";
const POOL_NOT_FOUND: &str = "PoolNotFound";

/// `LdapTransport`'s plaintext value (`smithy_query(query="shape",shape="LdapTransport")`),
/// so `UpdateSMBLdapsSettings` rows carry its other required member.
const LDAP: &str = "LDAP";

/// An ARN of this service, in the region and account every call below is signed for.
/// `resource` is the whole resource portion, type and id, as the ARN spells it.
fn arn(resource: &str) -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:{resource}")
}

/// Activate an S3 File Gateway — the type an NFS share and the SMB settings need — and
/// answer its ARN.
async fn activate_file_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "ActivateGateway",
        json!({
            "ActivationKey": "activation-key-0001",
            "GatewayName": name,
            "GatewayTimezone": "GMT",
            "GatewayRegion": REGION,
            "GatewayType": "FILE_S3",
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name}: expected HTTP 200 from ActivateGateway, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("GatewayARN")
}

/// Create one NFS file share on `gateway_arn` and answer its ARN.
async fn create_share(router: &MultiServiceRouter, gateway_arn: &str, token: &str) -> String {
    let answer = call(
        router,
        "CreateNFSFileShare",
        json!({
            "ClientToken": token,
            "GatewayARN": gateway_arn,
            "Role": "arn:aws:iam::000000000000:role/storage-gateway-share",
            "LocationARN": "arn:aws:s3:::amzn-s3-demo-bucket",
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {token}: expected HTTP 200 from CreateNFSFileShare, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("FileShareARN")
}

/// Create one custom tape pool and answer its ARN.
async fn create_pool(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "CreateTapePool",
        json!({ "PoolName": name, "StorageClass": "GLACIER" }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name}: expected HTTP 200 from CreateTapePool, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("PoolARN")
}

/// One request whose ARN member carries a value of the wrong kind.
struct WrongTypeCase {
    /// What this row varies.
    name: &'static str,
    operation: &'static str,
    /// The value the ARN member carries — the one the message must quote back.
    supplied: String,
    request: Value,
}

/// Every row of the class the rule generalises over, built around `supplied`: the
/// OPERATION (a delete, a describe, a list, a create), the MEMBER (a single ARN, an
/// optional one, a list element, a parent named by a create), the member's own resource
/// type (gateway, file share, custom tape pool) and the KIND of value supplied (another of
/// this service's resource types, a resource that hangs off another one, an id with no
/// type, another service's ARN, a value that is no ARN at all).
///
/// Every supplied value is inside the 50..500 every ARN member of this service is modelled
/// with, so each row is refused by the handler's own rule rather than at the boundary.
fn wrong_type_cases(stored_share: &str) -> Vec<WrongTypeCase> {
    let gateway = arn("gateway/sgw-DEADBEEF");
    let share = arn("share/share-DEADBEEF");
    let pool = arn("tapepool/pool-DEADBEEF");
    // `TapeARN`'s and `VolumeARN`'s modelled patterns are where these two spellings come
    // from: `…:tape/<barcode>` and `…:gateway/<gatewayId>/volume/vol-<id>`.
    let tape = arn("tape/TAPEDEADBEEF");
    let volume = arn("gateway/sgw-DEADBEEF/volume/vol-DEADBEEF");
    // A resource portion carrying an id and no type at all, padded to the modelled
    // minimum length.
    let untyped = arn("sgw-DEADBEEFDEADBEEF");
    // Another service's ARN, and a value that is no ARN at all, both inside 50..500.
    let role = "arn:aws:iam::000000000000:role/storage-gateway-share".to_string();
    let not_an_arn = "gateway/sgw-DEADBEEF-is-not-an-amazon-resource-name".to_string();

    vec![
        WrongTypeCase {
            name: "DeleteFileShare handed a gateway ARN",
            operation: "DeleteFileShare",
            supplied: gateway.clone(),
            request: json!({ "FileShareARN": gateway }),
        },
        WrongTypeCase {
            name: "DeleteFileShare handed a tape ARN",
            operation: "DeleteFileShare",
            supplied: tape.clone(),
            request: json!({ "FileShareARN": tape }),
        },
        WrongTypeCase {
            name: "DeleteFileShare handed a value that is no ARN",
            operation: "DeleteFileShare",
            supplied: not_an_arn.clone(),
            request: json!({ "FileShareARN": not_an_arn }),
        },
        WrongTypeCase {
            name: "DeleteGateway handed a custom tape pool ARN",
            operation: "DeleteGateway",
            supplied: pool.clone(),
            request: json!({ "GatewayARN": pool }),
        },
        WrongTypeCase {
            name: "DeleteGateway handed a volume ARN, which hangs off a gateway",
            operation: "DeleteGateway",
            supplied: volume.clone(),
            request: json!({ "GatewayARN": volume }),
        },
        WrongTypeCase {
            name: "DeleteGateway handed a resource portion with no type",
            operation: "DeleteGateway",
            supplied: untyped.clone(),
            request: json!({ "GatewayARN": untyped }),
        },
        WrongTypeCase {
            name: "DeleteTapePool handed a gateway ARN",
            operation: "DeleteTapePool",
            supplied: gateway.clone(),
            request: json!({ "PoolARN": gateway }),
        },
        WrongTypeCase {
            name: "DeleteTapePool handed a file share ARN",
            operation: "DeleteTapePool",
            supplied: share.clone(),
            request: json!({ "PoolARN": share }),
        },
        WrongTypeCase {
            name: "DescribeGatewayInformation handed a file share ARN",
            operation: "DescribeGatewayInformation",
            supplied: share.clone(),
            request: json!({ "GatewayARN": share }),
        },
        WrongTypeCase {
            name: "DescribeSMBSettings handed another service's ARN",
            operation: "DescribeSMBSettings",
            supplied: role.clone(),
            request: json!({ "GatewayARN": role }),
        },
        WrongTypeCase {
            name: "UpdateSMBLdapsSettings handed a custom tape pool ARN",
            operation: "UpdateSMBLdapsSettings",
            supplied: pool.clone(),
            request: json!({ "GatewayARN": pool, "Transport": LDAP }),
        },
        WrongTypeCase {
            name: "ListFileShares handed a custom tape pool ARN in its optional member",
            operation: "ListFileShares",
            supplied: pool.clone(),
            request: json!({ "GatewayARN": pool }),
        },
        WrongTypeCase {
            name: "CreateNFSFileShare handed a file share ARN as the gateway to build on",
            operation: "CreateNFSFileShare",
            supplied: share.clone(),
            request: json!({
                "ClientToken": "token-wrong-type",
                "GatewayARN": share,
                "Role": "arn:aws:iam::000000000000:role/storage-gateway-share",
                "LocationARN": "arn:aws:s3:::amzn-s3-demo-bucket",
            }),
        },
        WrongTypeCase {
            name: "DescribeNFSFileShares handed a gateway ARN in its list",
            operation: "DescribeNFSFileShares",
            supplied: gateway.clone(),
            request: json!({ "FileShareARNList": [gateway] }),
        },
        WrongTypeCase {
            name: "DescribeNFSFileShares handed a stored share beside a gateway ARN",
            operation: "DescribeNFSFileShares",
            supplied: gateway.clone(),
            request: json!({ "FileShareARNList": [stored_share, gateway] }),
        },
    ]
}

/// Check one refusal: the modelled client error, the malformed-parameter code, and the
/// whole message — the fixed prefix and the supplied value, and nothing else.
fn assert_invalid_resource(answer: &Answer, case: &str, operation: &str, supplied: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected HTTP 400 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        INVALID_GATEWAY_REQUEST,
        "case {case}: expected the modelled client error, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.storage_gateway_error_code(),
        INVALID_PARAMETERS,
        "case {case}: expected error.errorCode {INVALID_PARAMETERS:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        format!("{INVALID_RESOURCE_PREFIX}{supplied}"),
        "case {case}: expected {:?}, got {:?}",
        format!("{INVALID_RESOURCE_PREFIX}{supplied}"),
        answer.message()
    );
}

/// RULE: an ARN member handed an ARN of another resource type is refused as a malformed
/// parameter — `InvalidParameters` with the supplied value quoted back — and nothing it
/// addressed is touched.
#[tokio::test]
async fn an_arn_of_the_wrong_resource_type_is_refused_as_a_malformed_parameter() {
    let router = emulator();
    let gateway = activate_file_gateway(&router, "wrong-type-gw").await;
    let share = create_share(&router, &gateway, "token-wrong-type-01").await;
    let pool = create_pool(&router, "wrong-type-pool").await;

    for WrongTypeCase {
        name,
        operation,
        supplied,
        request,
    } in wrong_type_cases(&share)
    {
        let answer = call(&router, operation, request).await;
        assert_invalid_resource(&answer, name, operation, &supplied);
        // A refusal says nothing about what is stored: no resource kind's not-found code
        // may appear, since the request named no resource of the member's kind at all.
        for code in [GATEWAY_NOT_FOUND, FILE_SHARE_NOT_FOUND, POOL_NOT_FOUND] {
            assert_ne!(
                answer.storage_gateway_error_code(),
                code,
                "case {name}: a wrong-typed ARN must not be reported as a missing \
                 resource, got {:?}",
                answer.body
            );
        }
    }

    // Every refused call left the store exactly as it was: the gateway, its share and the
    // pool are all still reported.
    let gateways = call(&router, "ListGateways", json!({})).await;
    let listed: Vec<&str> = gateways.body["Gateways"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["GatewayARN"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        vec![gateway.as_str()],
        "the refusals must leave the stored gateways alone, got {:?}",
        gateways.body
    );

    let shares = call(&router, "ListFileShares", json!({})).await;
    let listed: Vec<&str> = shares.body["FileShareInfoList"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["FileShareARN"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        vec![share.as_str()],
        "the refusals must leave the stored file shares alone, got {:?}",
        shares.body
    );

    let pools = call(&router, "ListTapePools", json!({})).await;
    let listed: Vec<&str> = pools.body["PoolInfos"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["PoolARN"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        vec![pool.as_str()],
        "the refusals must leave the stored custom tape pools alone, got {:?}",
        pools.body
    );
}

/// RULE: the not-found path is kept for the ARNs that really do name the member's resource
/// type — a correctly typed ARN naming nothing is still that resource kind's own
/// `<Resource>NotFound`, and never the malformed-parameter refusal.
#[tokio::test]
async fn a_correctly_typed_arn_naming_nothing_is_still_a_missing_resource() {
    let router = emulator();
    let gateway = arn("gateway/sgw-DEADBEEF");
    let share = arn("share/share-DEADBEEF");
    let pool = arn("tapepool/pool-DEADBEEF");

    // (case, operation, request, the not-found code of the member's own resource kind)
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a gateway ARN naming no activated gateway",
            "DeleteGateway",
            json!({ "GatewayARN": &gateway }),
            GATEWAY_NOT_FOUND,
        ),
        (
            "a gateway ARN in a describe",
            "DescribeGatewayInformation",
            json!({ "GatewayARN": &gateway }),
            GATEWAY_NOT_FOUND,
        ),
        (
            "a gateway ARN in a listing",
            "ListFileShares",
            json!({ "GatewayARN": &gateway }),
            GATEWAY_NOT_FOUND,
        ),
        (
            "a file share ARN naming no created share",
            "DeleteFileShare",
            json!({ "FileShareARN": &share }),
            FILE_SHARE_NOT_FOUND,
        ),
        (
            "a file share ARN in a list member",
            "DescribeNFSFileShares",
            json!({ "FileShareARNList": [&share] }),
            FILE_SHARE_NOT_FOUND,
        ),
        (
            "a pool ARN naming no created pool",
            "DeleteTapePool",
            json!({ "PoolARN": &pool }),
            POOL_NOT_FOUND,
        ),
    ];

    for (case, operation, request, expected) in cases {
        let answer = call(&router, operation, request).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from {operation}, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.storage_gateway_error_code(),
            expected,
            "case {case}: expected error.errorCode {expected:?}, got {:?}",
            answer.body
        );
        assert!(
            !answer.message().starts_with(INVALID_RESOURCE_PREFIX),
            "case {case}: a correctly typed ARN is no malformed parameter, got {:?}",
            answer.message()
        );
    }
}

/// RULE: the check refuses nothing a correctly typed ARN asks for — a stored resource is
/// still read back and deleted through the very members the rows above were refused on.
#[tokio::test]
async fn a_correctly_typed_arn_naming_a_stored_resource_is_served() {
    let router = emulator();
    let gateway = activate_file_gateway(&router, "well-typed-gw").await;
    let share = create_share(&router, &gateway, "token-well-typed-01").await;
    let pool = create_pool(&router, "well-typed-pool").await;

    let described = call(
        &router,
        "DescribeNFSFileShares",
        json!({ "FileShareARNList": [&share] }),
    )
    .await;
    assert_eq!(
        described.status, 200,
        "case a stored share: expected HTTP 200 from DescribeNFSFileShares, got {} with {:?}",
        described.status, described.body
    );
    assert_eq!(
        described.body["NFSFileShareInfoList"][0]["FileShareARN"].as_str(),
        Some(share.as_str()),
        "case a stored share: expected the share read back, got {:?}",
        described.body
    );

    // (case, operation, request, the member the answer echoes, the ARN it must echo)
    let deletes: Vec<(&str, &str, Value, &str, &String)> = vec![
        (
            "a stored file share",
            "DeleteFileShare",
            json!({ "FileShareARN": &share }),
            "FileShareARN",
            &share,
        ),
        (
            "a stored custom tape pool",
            "DeleteTapePool",
            json!({ "PoolARN": &pool }),
            "PoolARN",
            &pool,
        ),
        (
            "a stored gateway",
            "DeleteGateway",
            json!({ "GatewayARN": &gateway }),
            "GatewayARN",
            &gateway,
        ),
    ];

    for (case, operation, request, member, expected) in deletes {
        let answer = call(&router, operation, request).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected HTTP 200 from {operation}, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            &answer.string(member),
            expected,
            "case {case}: expected {operation} to answer {member} {expected:?}, got {:?}",
            answer.body
        );
    }
}
