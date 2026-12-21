// SPDX-License-Identifier: CC0-1.0

//! What `ListTagsForResource` reports and what `RemoveTagsFromResource` changes, end to
//! end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: the tags of a resource are the ones stored on it — by the call
//! that created it or by `AddTagsToResource` afterwards — and `ListTagsForResource`
//! reports exactly those for the resource its `ResourceARN` names — whichever of this
//! service's taggable resource kinds that ARN spells — one `Limit`-sized page at a time,
//! with a `Marker` exactly while tags remain, so a walk of the pages reaches every tag of
//! the resource once. An ARN naming no stored gateway or file share is refused as a missing
//! resource of that kind; a tapepool ARN naming no stored pool, and a value naming no
//! taggable resource of this service at all, are refused as a malformed parameter with the
//! supplied value quoted back. None of them is answered with an empty tag list.
//!
//! The second rule: `AddTagsToResource` puts the pairs its `Tags` carries on the resource
//! its `ResourceARN` names, a key the resource already carries taking the value the request
//! brought, and `RemoveTagsFromResource` drops from that resource exactly the tags whose
//! KEY its `TagKeys` names, leaving every other tag that resource carries, so a key the
//! resource does not carry drops nothing and a repeated removal changes nothing more. Both
//! are refused for the same ARNs the reading is, and a refused call writes nothing.
//!
//! The request harness (`emulator`, `call`, `Answer`, `assert_not_found` and the signing
//! constants) is the gateway suite's — see `gateway_nfs_share_lifecycle`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_storagegateway_storagegateway_20130630::state::MAX_TAGS_PER_RESOURCE;
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_nfs_share_lifecycle::{
    assert_not_found, call, emulator, Answer, ACCOUNT_ID, INVALID_GATEWAY_REQUEST, REGION,
};

/// The `error.errorCode` a refusal carries when a member's value is one the service does
/// not accept, and the fixed half of its message. Spelled out here rather than imported,
/// so changing the implementation's wording fails this suite. `InvalidParameters` is a
/// member of this service's `ErrorCode` enum
/// (`smithy_query(query="shape",shape="ErrorCode")`).
const INVALID_PARAMETERS: &str = "InvalidParameters";
const INVALID_RESOURCE_PREFIX: &str = "Invalid resource ";

/// The fixed half of the refusal a `ResourceARN` holding a tapepool ARN that names no
/// stored pool states: everything after the ARN the request supplied. Spelled out here
/// rather than imported, so changing the implementation's wording fails this suite.
const NOT_A_VALID_TAPE_POOL: &str = " is not a valid tape pool";

/// What a refusal for an ARN naming no stored resource of its kind must carry. The two are
/// told apart by `error.errorCode`, the member a caller branches on.
#[derive(Debug, Clone, Copy)]
enum Refused {
    /// A resource of a kind a member names outright went missing: that kind's own
    /// `<Resource>NotFound` code, and its error class's FIXED sentence.
    NotFound {
        code: &'static str,
        message: &'static str,
    },
    /// A `ResourceARN` holding a tapepool ARN that names no stored pool. The member accepts
    /// ANY of this service's taggable kinds, so such a value names no resource this member
    /// can address at all: the generic malformed-parameter code, with the ARN the request
    /// supplied quoted back.
    InvalidTapePool,
}

/// Check one refusal's payload against what its kind of refusal requires.
fn assert_refused(answer: &Answer, case: &str, refused: Refused, named_arn: &str) {
    match refused {
        Refused::NotFound { code, message } => {
            assert_not_found(answer, case, code, message, named_arn);
        }
        Refused::InvalidTapePool => {
            assert_eq!(
                answer.storage_gateway_error_code(),
                INVALID_PARAMETERS,
                "case {case}: expected error.errorCode {INVALID_PARAMETERS:?}, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                format!("{named_arn}{NOT_A_VALID_TAPE_POOL}"),
                "case {case}: expected the supplied ARN quoted back, got {:?}",
                answer.message()
            );
        }
    }
}

/// The rows every tagging operation is refused for: an ARN of each taggable kind this
/// service stores that names no stored resource, a pool `deleted_pool` names that was
/// deleted a moment ago, and a resource of another account.
fn missing_resources(deleted_pool: &str) -> Vec<(&'static str, String, Refused)> {
    vec![
        (
            "a gateway ARN nothing activated",
            arn("gateway/sgw-DEADBEEF"),
            Refused::NotFound {
                code: "GatewayNotFound",
                message: "The specified gateway was not found.",
            },
        ),
        (
            "a file share ARN nothing created",
            arn("share/share-DEADBEEF"),
            Refused::NotFound {
                code: "FileShareNotFound",
                message: "The specified file share was not found.",
            },
        ),
        (
            "a custom tape pool ARN nothing created",
            arn("tapepool/pool-DEADBEEF"),
            Refused::InvalidTapePool,
        ),
        (
            "a custom tape pool ARN of another form nothing created",
            arn("tapepool/pool-FFFFFFFFFFFFFFFFF"),
            Refused::InvalidTapePool,
        ),
        (
            "a custom tape pool deleted a moment ago",
            deleted_pool.to_string(),
            Refused::InvalidTapePool,
        ),
        (
            "a gateway ARN of another account",
            format!("arn:aws:storagegateway:{REGION}:111122223333:gateway/sgw-0000FFFF"),
            Refused::NotFound {
                code: "GatewayNotFound",
                message: "The specified gateway was not found.",
            },
        ),
    ]
}

/// The values naming no taggable resource of this service AT ALL: another service's ARN, a
/// resource portion carrying no type, and a value that is no ARN. Every one is inside
/// `ResourceARN`'s modelled 50..500, so each is refused by the handler's own rule rather
/// than at the boundary.
fn malformed_resources() -> Vec<(&'static str, String)> {
    vec![
        ("another service's ARN", ROLE.to_string()),
        (
            "a resource portion carrying no type",
            arn("sgw-DEADBEEFDEADBEEF"),
        ),
        (
            "a value that is no ARN at all",
            "gateway/sgw-DEADBEEF-is-not-an-amazon-resource-name".to_string(),
        ),
    ]
}

/// An IAM role ARN matching `CreateNFSFileShareInput$Role`'s pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/storage-gateway-share";

/// The S3 location an NFS file share is created against.
const LOCATION: &str = "arn:aws:s3:::amzn-s3-demo-bucket";

/// An ARN of this service, in the region and account every call below is signed for.
fn arn(resource: &str) -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:{resource}")
}

/// One tag, as the wire carries it.
pub(crate) fn tag(key: &str, value: &str) -> Value {
    json!({ "Key": key, "Value": value })
}

/// The tags one `ListTagsForResource` request reports, with the answer it came in.
async fn list_tags(router: &MultiServiceRouter, request: Value) -> (Answer, Vec<Value>) {
    let answer = call(router, "ListTagsForResource", request.clone()).await;
    assert_eq!(
        answer.status, 200,
        "case {request:?}: expected HTTP 200 from ListTagsForResource, got {} with {:?}",
        answer.status, answer.body
    );
    let tags = answer.body["Tags"].as_array().cloned().unwrap_or_else(|| {
        panic!(
            "case {request:?}: ListTagsForResource must report a Tags array, got {:?}",
            answer.body
        )
    });
    (answer, tags)
}

/// Every tag `ListTagsForResource` reports for `resource_arn`, following `Marker` to the
/// end: key to value, and how many pages the walk took.
///
/// Each page is checked for what the rule says of a page: it echoes the resource it is
/// about, carries at most `Limit` tags, and reports no key twice.
pub(crate) async fn all_tags(
    router: &MultiServiceRouter,
    resource_arn: &str,
    limit: Option<i32>,
) -> (BTreeMap<String, String>, usize) {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let mut pages = 0;
    let mut marker: Option<String> = None;
    loop {
        let mut request = json!({ "ResourceARN": resource_arn });
        if let Some(limit) = limit {
            request["Limit"] = json!(limit);
        }
        if let Some(marker) = &marker {
            request["Marker"] = json!(marker);
        }
        let (answer, tags) = list_tags(router, request).await;
        pages += 1;
        assert_eq!(
            answer.string("ResourceARN"),
            resource_arn,
            "case Limit={limit:?}: every page must echo the resource it is about, got {:?}",
            answer.body
        );
        if let Some(limit) = limit {
            assert!(
                tags.len() <= limit as usize,
                "case Limit={limit}: a page carries at most {limit} tags, got {tags:?}"
            );
        }
        for entry in &tags {
            let key = entry["Key"].as_str().unwrap_or_default().to_string();
            let value = entry["Value"].as_str().unwrap_or_default().to_string();
            assert!(
                found.insert(key.clone(), value).is_none(),
                "case Limit={limit:?}: the walk must report the key {key:?} once, got it \
                 twice"
            );
        }
        match answer.body["Marker"].as_str() {
            Some(next) => marker = Some(next.to_string()),
            None => return (found, pages),
        }
        assert!(
            pages < 1_000,
            "case Limit={limit:?}: pagination did not terminate, walked {pages} pages"
        );
    }
}

/// The tags `tags` carries, as the map a reading must answer.
pub(crate) fn expected_tags(tags: &[Value]) -> BTreeMap<String, String> {
    tags.iter()
        .map(|entry| {
            (
                entry["Key"].as_str().unwrap_or_default().to_string(),
                entry["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Activate a gateway carrying `tags` and answer its ARN.
pub(crate) async fn activate_gateway(
    router: &MultiServiceRouter,
    name: &str,
    tags: &[Value],
) -> String {
    let answer = call(
        router,
        "ActivateGateway",
        json!({
            "ActivationKey": format!("activation-key-{name}"),
            "GatewayName": name,
            "GatewayTimezone": "GMT",
            "GatewayRegion": REGION,
            "GatewayType": "FILE_S3",
            "Tags": tags,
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

/// Create an NFS file share on `gateway_arn` carrying `tags` and answer its ARN.
pub(crate) async fn create_share(
    router: &MultiServiceRouter,
    gateway_arn: &str,
    token: &str,
    tags: &[Value],
) -> String {
    let answer = call(
        router,
        "CreateNFSFileShare",
        json!({
            "ClientToken": token,
            "GatewayARN": gateway_arn,
            "Role": ROLE,
            "LocationARN": LOCATION,
            "Tags": tags,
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

/// Create a custom tape pool carrying `tags` and answer its ARN.
async fn create_pool(router: &MultiServiceRouter, name: &str, tags: &[Value]) -> String {
    let answer = call(
        router,
        "CreateTapePool",
        json!({ "PoolName": name, "StorageClass": "GLACIER", "Tags": tags }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name}: expected HTTP 200 from CreateTapePool, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("PoolARN")
}

/// The taggable resource kinds this service stores, so each row of the table below is
/// created through the operation that owns that kind.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Gateway,
    FileShare,
    TapePool,
}

/// One row: a resource of some kind, created carrying some set of tags.
struct Case {
    name: &'static str,
    kind: Kind,
    tags: Vec<Value>,
}

/// The rows the rule generalises over: every taggable resource kind this service stores,
/// and tag sets differing in COUNT (none, one, several), in VALUE (an empty value, which
/// `TagValue`'s `@length(min: 0)` admits, and the punctuation `TagKey`'s pattern
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` admits), and at the published LENGTH bounds of
/// `TagKey` (1..128) and `TagValue` (0..256). The member bounds and the pattern come from
/// `smithy_query(query="shape",shape="Tag")`.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a gateway carrying several tags",
            kind: Kind::Gateway,
            tags: vec![
                tag("team", "backup"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
            ],
        },
        Case {
            name: "a gateway carrying no tag at all",
            kind: Kind::Gateway,
            tags: vec![],
        },
        Case {
            name: "a file share carrying one tag",
            kind: Kind::FileShare,
            tags: vec![tag("owner", "storage")],
        },
        Case {
            name: "a file share carrying a tag with an empty value",
            kind: Kind::FileShare,
            tags: vec![tag("retain", ""), tag("env", "staging")],
        },
        Case {
            name: "a custom tape pool carrying keys with the punctuation TagKey admits",
            kind: Kind::TapePool,
            tags: vec![
                tag("backup:window", "02:00"),
                tag("path/to/thing", "a b c"),
                tag("plus+minus-equals=at@", "_.:/=+-@"),
            ],
        },
        Case {
            name: "a custom tape pool carrying a tag at both published length maxima",
            kind: Kind::TapePool,
            tags: vec![
                tag(&"k".repeat(128), &"v".repeat(256)),
                // `TagKey`'s minimum length is one character.
                tag("x", ""),
            ],
        },
        Case {
            name: "a custom tape pool carrying no tag at all",
            kind: Kind::TapePool,
            tags: vec![],
        },
    ]
}

/// RULE: the tags reported for a resource are the ones the call that created it stored on
/// it, whatever kind of resource it is, and reading them changes nothing.
#[tokio::test]
async fn tags_reported_are_the_ones_stored_on_the_named_resource() {
    let router = emulator();
    let host = activate_gateway(&router, "tag-host-gw", &[tag("role", "host")]).await;

    for (index, case) in cases().into_iter().enumerate() {
        let Case { name, kind, tags } = case;
        let resource = match kind {
            Kind::Gateway => activate_gateway(&router, &format!("tagged-gw-{index}"), &tags).await,
            Kind::FileShare => {
                create_share(&router, &host, &format!("tag-token-{index}"), &tags).await
            }
            Kind::TapePool => create_pool(&router, &format!("tagged-pool-{index}"), &tags).await,
        };

        let expected = expected_tags(&tags);
        let (reported, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            reported, expected,
            "case {name}: expected the tags the create stored, got {reported:?}"
        );

        // A reporting operation changes nothing: the same request answers the same tags.
        let (again, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            again, expected,
            "case {name}: reading the tags must not change them, got {again:?}"
        );
    }

    // The resource every share was created on still reports its own tags, so no reading
    // of one resource's tags reported or disturbed another's.
    let (host_tags, _) = all_tags(&router, &host, None).await;
    assert_eq!(
        host_tags,
        expected_tags(&[tag("role", "host")]),
        "case the host gateway: each resource reports its own tags, got {host_tags:?}"
    );
}

/// RULE: `Limit` sizes a page, `Marker` walks the rest, and a walk reaches every tag of
/// the resource exactly once whatever the page size.
#[tokio::test]
async fn list_tags_for_resource_paginates_every_tag() {
    let router = emulator();
    let tags: Vec<Value> = (0..7)
        .map(|index| tag(&format!("paged-{index}"), &format!("value-{index}")))
        .collect();
    let pool = create_pool(&router, "paged-pool", &tags).await;
    let expected = expected_tags(&tags);

    // One tag per page, several pages, exactly as many as there are, more than there are,
    // and no limit at all.
    for limit in [Some(1), Some(2), Some(3), Some(7), Some(50), None] {
        let (reported, pages) = all_tags(&router, &pool, limit).await;
        assert_eq!(
            reported, expected,
            "case Limit={limit:?}: a walk must reach every tag, got {reported:?}"
        );
        let wanted_pages = match limit {
            Some(limit) if (limit as usize) < tags.len() => tags.len().div_ceil(limit as usize),
            _ => 1,
        };
        assert_eq!(
            pages, wanted_pages,
            "case Limit={limit:?}: expected {wanted_pages} pages of {} tags, got {pages}",
            tags.len()
        );
    }

    // A truncated answer carries a marker, and an answer that reported the last tag does
    // not.
    let (truncated, first_page) = list_tags(
        &router,
        json!({ "ResourceARN": &pool, "Limit": tags.len() - 1 }),
    )
    .await;
    assert_eq!(
        first_page.len(),
        tags.len() - 1,
        "case a truncated page: expected {} tags, got {first_page:?}",
        tags.len() - 1
    );
    assert!(
        truncated.body["Marker"].as_str().is_some(),
        "case a truncated page: a truncated answer must carry a Marker, got {:?}",
        truncated.body
    );
    let (whole, every_tag) = list_tags(&router, json!({ "ResourceARN": &pool })).await;
    assert_eq!(
        every_tag.len(),
        tags.len(),
        "case the whole set: expected every tag on one page, got {every_tag:?}"
    );
    assert!(
        whole.body["Marker"].as_str().is_none(),
        "case the whole set: an answer with no tag left must carry no Marker, got {:?}",
        whole.body
    );
}

/// RULE: an ARN naming no stored gateway or file share is refused as a missing resource of
/// THAT kind, and a tapepool ARN naming no stored pool — like a value naming no taggable
/// resource of this service at all — as a malformed parameter; never as a resource carrying
/// no tags.
#[tokio::test]
async fn list_tags_for_resource_refuses_an_arn_that_names_no_stored_resource() {
    let router = emulator();
    // One resource of each kind stays stored, so the rows below are refused for naming no
    // resource rather than because the store is empty.
    let gateway = activate_gateway(&router, "kept-gw", &[tag("team", "backup")]).await;
    let share = create_share(&router, &gateway, "kept-token", &[tag("env", "prod")]).await;
    let pool = create_pool(&router, "kept-pool", &[tag("owner", "storage")]).await;

    // A pool created and deleted a moment ago: the record is gone, so its ARN names no
    // pool any more.
    let deleted = create_pool(&router, "deleted-pool", &[tag("team", "backup")]).await;
    let removed = call(&router, "DeleteTapePool", json!({ "PoolARN": &deleted })).await;
    assert_eq!(
        removed.status, 200,
        "the delete that sets up the deleted-pool row must succeed, got {} with {:?}",
        removed.status, removed.body
    );

    let missing = missing_resources(&deleted);

    for (case, resource_arn, refused) in &missing {
        let answer = call(
            &router,
            "ListTagsForResource",
            json!({ "ResourceARN": resource_arn }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from ListTagsForResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            INVALID_GATEWAY_REQUEST,
            "case {case}: expected the modelled client error, got {:?}",
            answer.body
        );
        assert_refused(&answer, case, *refused, resource_arn);
        assert!(
            answer.body["Tags"].as_array().is_none(),
            "case {case}: a refusal reports no tags, got {:?}",
            answer.body
        );
    }

    // A value that names no taggable resource of this service at all.
    let malformed = malformed_resources();

    for (case, resource_arn) in &malformed {
        let answer = call(
            &router,
            "ListTagsForResource",
            json!({ "ResourceARN": resource_arn }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from ListTagsForResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.storage_gateway_error_code(),
            INVALID_PARAMETERS,
            "case {case}: expected error.errorCode {INVALID_PARAMETERS:?}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            format!("{INVALID_RESOURCE_PREFIX}{resource_arn}"),
            "case {case}: expected the supplied value quoted back, got {:?}",
            answer.message()
        );
    }

    // Every refusal left the store alone: each kept resource still reports its own tags.
    for (case, resource, expected) in [
        ("the kept gateway", &gateway, tag("team", "backup")),
        ("the kept file share", &share, tag("env", "prod")),
        ("the kept tape pool", &pool, tag("owner", "storage")),
    ] {
        let (reported, _) = all_tags(&router, resource, None).await;
        assert_eq!(
            reported,
            expected_tags(&[expected]),
            "case {case}: a refused reading must leave the stored tags alone, got \
             {reported:?}"
        );
    }
}

/// Create a resource of `kind` carrying `tags` and answer its ARN; a kind that lives on a
/// gateway is created on `host`.
async fn create_resource(
    router: &MultiServiceRouter,
    kind: Kind,
    host: &str,
    name: &str,
    tags: &[Value],
) -> String {
    match kind {
        Kind::Gateway => activate_gateway(router, name, tags).await,
        Kind::FileShare => create_share(router, host, name, tags).await,
        Kind::TapePool => create_pool(router, name, tags).await,
    }
}

/// Ask `RemoveTagsFromResource` to drop `keys` from `resource_arn`.
pub(crate) async fn remove_tags(
    router: &MultiServiceRouter,
    resource_arn: &str,
    keys: &[String],
) -> Answer {
    call(
        router,
        "RemoveTagsFromResource",
        json!({ "ResourceARN": resource_arn, "TagKeys": keys }),
    )
    .await
}

/// The keys `keys` names, as the request's `TagKeys` carries them.
fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// One removal row: a resource of some kind created carrying `tags`, the keys the removal
/// names, and the tags that must be left on it afterwards.
struct Removal {
    name: &'static str,
    kind: Kind,
    tags: Vec<Value>,
    removed: Vec<String>,
    kept: Vec<Value>,
}

/// The rows the removal rule generalises over: every taggable resource kind this service
/// stores, and removals differing in COUNT (none named, one, several, every key the
/// resource carries), in whether a named key is one the resource CARRIES, and in the FORM
/// of the key — the punctuation `TagKey`'s pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` admits
/// and its published length bounds 1..128, from `smithy_query(query="shape",shape="Tag")`.
fn removals() -> Vec<Removal> {
    let long_key = "k".repeat(128);
    vec![
        Removal {
            name: "one key of several on a gateway",
            kind: Kind::Gateway,
            tags: vec![
                tag("team", "backup"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
            ],
            removed: keys(&["cost-center"]),
            kept: vec![tag("team", "backup"), tag("env", "prod")],
        },
        Removal {
            name: "several keys of several on a gateway",
            kind: Kind::Gateway,
            tags: vec![
                tag("team", "backup"),
                tag("cost-center", "4711"),
                tag("env", "prod"),
            ],
            removed: keys(&["team", "env"]),
            kept: vec![tag("cost-center", "4711")],
        },
        Removal {
            name: "every key a gateway carries",
            kind: Kind::Gateway,
            tags: vec![tag("team", "backup"), tag("env", "prod")],
            removed: keys(&["env", "team"]),
            kept: vec![],
        },
        Removal {
            name: "a key naming no tag on a gateway carrying none at all",
            kind: Kind::Gateway,
            tags: vec![],
            removed: keys(&["team"]),
            kept: vec![],
        },
        Removal {
            name: "the only key a file share carries",
            kind: Kind::FileShare,
            tags: vec![tag("owner", "storage")],
            removed: keys(&["owner"]),
            kept: vec![],
        },
        Removal {
            name: "a key whose tag holds an empty value, on a file share",
            kind: Kind::FileShare,
            tags: vec![tag("retain", ""), tag("env", "staging")],
            removed: keys(&["retain"]),
            kept: vec![tag("env", "staging")],
        },
        Removal {
            name: "a key the file share does not carry, beside one it does",
            kind: Kind::FileShare,
            tags: vec![tag("owner", "storage"), tag("env", "staging")],
            removed: keys(&["owner", "nothing-carries-this"]),
            kept: vec![tag("env", "staging")],
        },
        Removal {
            name: "keys carrying the punctuation TagKey admits, on a tape pool",
            kind: Kind::TapePool,
            tags: vec![
                tag("backup:window", "02:00"),
                tag("path/to/thing", "a b c"),
                tag("plus+minus-equals=at@", "_.:/=+-@"),
            ],
            removed: keys(&["path/to/thing", "plus+minus-equals=at@"]),
            kept: vec![tag("backup:window", "02:00")],
        },
        Removal {
            name: "a key at TagKey's published maximum length, on a tape pool",
            kind: Kind::TapePool,
            tags: vec![tag(&long_key, &"v".repeat(256)), tag("x", "")],
            removed: vec![long_key.clone()],
            // `TagKey`'s minimum length is one character, and that tag stays.
            kept: vec![tag("x", "")],
        },
        Removal {
            name: "no key at all, on a tape pool",
            kind: Kind::TapePool,
            tags: vec![tag("team", "backup"), tag("env", "prod")],
            removed: Vec::new(),
            kept: vec![tag("team", "backup"), tag("env", "prod")],
        },
        Removal {
            name: "only keys the tape pool does not carry",
            kind: Kind::TapePool,
            tags: vec![tag("team", "backup"), tag("env", "prod")],
            removed: keys(&["Team", "owner", "env-prod"]),
            kept: vec![tag("team", "backup"), tag("env", "prod")],
        },
    ]
}

/// RULE: a removal drops exactly the tags whose key it names and leaves every other tag
/// the resource carries, whatever kind of resource it is — so naming a key the resource
/// does not carry drops nothing, and removing the same keys again changes nothing more.
#[tokio::test]
async fn remove_tags_from_resource_drops_only_the_named_keys() {
    let router = emulator();
    let host = activate_gateway(&router, "removal-host-gw", &[tag("role", "host")]).await;

    for (index, case) in removals().into_iter().enumerate() {
        let Removal {
            name,
            kind,
            tags,
            removed,
            kept,
        } = case;
        let resource =
            create_resource(&router, kind, &host, &format!("removal-{index}"), &tags).await;

        let answer = remove_tags(&router, &resource, &removed).await;
        assert_eq!(
            answer.status, 200,
            "case {name}: expected HTTP 200 from RemoveTagsFromResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.string("ResourceARN"),
            resource,
            "case {name}: the answer must echo the resource the tags were removed from, \
             got {:?}",
            answer.body
        );

        let expected = expected_tags(&kept);
        let (reported, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            reported, expected,
            "case {name}: expected the tags the removal kept, got {reported:?}"
        );

        // The same removal again: the keys it names carry no tag any more, so there is
        // nothing left for it to drop and the resource reports the same tags.
        let again = remove_tags(&router, &resource, &removed).await;
        assert_eq!(
            again.status, 200,
            "case {name}: a repeated removal is answered too, got {} with {:?}",
            again.status, again.body
        );
        let (after, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            after, expected,
            "case {name}: a repeated removal must change nothing more, got {after:?}"
        );
    }

    // The gateway every share was created on kept its own tag: a removal reaches the one
    // resource its ARN names and no other.
    let (host_tags, _) = all_tags(&router, &host, None).await;
    assert_eq!(
        host_tags,
        expected_tags(&[tag("role", "host")]),
        "case the host gateway: a removal elsewhere must leave its tags alone, got \
         {host_tags:?}"
    );
}

/// RULE: a removal reaches the one resource its `ResourceARN` names, so two resources
/// carrying the same keys are independent.
#[tokio::test]
async fn remove_tags_from_resource_touches_only_the_named_resource() {
    let router = emulator();
    let shared = vec![tag("team", "backup"), tag("env", "prod")];
    let gateway = activate_gateway(&router, "shared-keys-gw", &shared).await;
    let share = create_share(&router, &gateway, "shared-keys-token", &shared).await;
    let pool = create_pool(&router, "shared-keys-pool", &shared).await;

    let answer = remove_tags(&router, &share, &keys(&["team"])).await;
    assert_eq!(
        answer.status, 200,
        "expected HTTP 200 from RemoveTagsFromResource, got {} with {:?}",
        answer.status, answer.body
    );

    for (case, resource, expected) in [
        ("the file share the removal named", &share, vec![tag("env", "prod")]),
        ("the gateway carrying the same keys", &gateway, shared.clone()),
        ("the tape pool carrying the same keys", &pool, shared.clone()),
    ] {
        let (reported, _) = all_tags(&router, resource, None).await;
        assert_eq!(
            reported,
            expected_tags(&expected),
            "case {case}: expected the tags that resource keeps, got {reported:?}"
        );
    }
}

/// RULE: a removal is refused for the ARNs a reading is refused for — a missing resource
/// of the kind the ARN spells, or a malformed parameter for a tapepool ARN naming no pool
/// and for a value naming no taggable resource of this service — and a refused removal
/// writes nothing.
#[tokio::test]
async fn remove_tags_from_resource_refuses_an_arn_that_names_no_stored_resource() {
    let router = emulator();
    let kept_tags = vec![tag("team", "backup"), tag("env", "prod")];
    let gateway = activate_gateway(&router, "removal-kept-gw", &kept_tags).await;
    let share = create_share(&router, &gateway, "removal-kept-token", &kept_tags).await;
    let pool = create_pool(&router, "removal-kept-pool", &kept_tags).await;

    // A pool created and deleted a moment ago: the record is gone, so its ARN names no
    // pool any more.
    let deleted = create_pool(&router, "removal-deleted-pool", &kept_tags).await;
    let removed = call(&router, "DeleteTapePool", json!({ "PoolARN": &deleted })).await;
    assert_eq!(
        removed.status, 200,
        "the delete that sets up the deleted-pool row must succeed, got {} with {:?}",
        removed.status, removed.body
    );

    let missing = missing_resources(&deleted);

    for (case, resource_arn, refused) in &missing {
        let answer = remove_tags(&router, resource_arn, &keys(&["team"])).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from RemoveTagsFromResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            INVALID_GATEWAY_REQUEST,
            "case {case}: expected the modelled client error, got {:?}",
            answer.body
        );
        assert_refused(&answer, case, *refused, resource_arn);
        assert!(
            answer.body["ResourceARN"].as_str().is_none(),
            "case {case}: a refusal reports no resource, got {:?}",
            answer.body
        );
    }

    // A value that names no taggable resource of this service at all.
    let malformed = malformed_resources();

    for (case, resource_arn) in &malformed {
        let answer = remove_tags(&router, resource_arn, &keys(&["team"])).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from RemoveTagsFromResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.storage_gateway_error_code(),
            INVALID_PARAMETERS,
            "case {case}: expected error.errorCode {INVALID_PARAMETERS:?}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            format!("{INVALID_RESOURCE_PREFIX}{resource_arn}"),
            "case {case}: expected the supplied value quoted back, got {:?}",
            answer.message()
        );
    }

    // Every refusal wrote nothing: each stored resource still carries both its tags.
    for (case, resource) in [
        ("the kept gateway", &gateway),
        ("the kept file share", &share),
        ("the kept tape pool", &pool),
    ] {
        let (reported, _) = all_tags(&router, resource, None).await;
        assert_eq!(
            reported,
            expected_tags(&kept_tags),
            "case {case}: a refused removal must leave the stored tags alone, got \
             {reported:?}"
        );
    }
}

/// Ask `AddTagsToResource` to put `tags` on `resource_arn`.
pub(crate) async fn add_tags(
    router: &MultiServiceRouter,
    resource_arn: &str,
    tags: &[Value],
) -> Answer {
    call(
        router,
        "AddTagsToResource",
        json!({ "ResourceARN": resource_arn, "Tags": tags }),
    )
    .await
}

/// One addition row: a resource of some kind created carrying `created`, the tags the
/// addition names, and the tags the resource must report afterwards.
struct Addition {
    name: &'static str,
    kind: Kind,
    created: Vec<Value>,
    added: Vec<Value>,
    reported: Vec<Value>,
}

/// The rows the addition rule generalises over: every taggable resource kind this service
/// stores, and additions differing in COUNT (none named, one, several), in whether a named
/// key is one the resource already CARRIES, in the VALUE put on it (an empty value, which
/// `TagValue`'s `@length(min: 0)` admits), and in the FORM of the key — the punctuation
/// `TagKey`'s pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$` admits and its published length
/// bounds 1..128, from `smithy_query(query="shape",shape="Tag")`.
fn additions() -> Vec<Addition> {
    let long_key = "k".repeat(128);
    let long_value = "v".repeat(256);
    vec![
        Addition {
            name: "one tag onto a gateway carrying none",
            kind: Kind::Gateway,
            created: vec![],
            added: vec![tag("team", "backup")],
            reported: vec![tag("team", "backup")],
        },
        Addition {
            name: "several tags onto a gateway already carrying one",
            kind: Kind::Gateway,
            created: vec![tag("team", "backup")],
            added: vec![tag("env", "prod"), tag("cost-center", "4711")],
            reported: vec![
                tag("team", "backup"),
                tag("env", "prod"),
                tag("cost-center", "4711"),
            ],
        },
        Addition {
            name: "a key the file share already carries, with another value",
            kind: Kind::FileShare,
            created: vec![tag("env", "staging"), tag("owner", "storage")],
            added: vec![tag("env", "prod")],
            reported: vec![tag("env", "prod"), tag("owner", "storage")],
        },
        Addition {
            name: "a tag whose value is empty, onto a file share",
            kind: Kind::FileShare,
            created: vec![tag("owner", "storage")],
            added: vec![tag("retain", "")],
            reported: vec![tag("owner", "storage"), tag("retain", "")],
        },
        Addition {
            name: "keys carrying the punctuation TagKey admits, onto a tape pool",
            kind: Kind::TapePool,
            created: vec![],
            added: vec![
                tag("backup:window", "02:00"),
                tag("path/to/thing", "a b c"),
                tag("plus+minus-equals=at@", "_.:/=+-@"),
            ],
            reported: vec![
                tag("backup:window", "02:00"),
                tag("path/to/thing", "a b c"),
                tag("plus+minus-equals=at@", "_.:/=+-@"),
            ],
        },
        Addition {
            name: "a tag at both published length maxima, onto a tape pool",
            kind: Kind::TapePool,
            created: vec![tag("team", "backup")],
            added: vec![tag(&long_key, &long_value), tag("x", "")],
            reported: vec![
                tag("team", "backup"),
                tag(&long_key, &long_value),
                tag("x", ""),
            ],
        },
        Addition {
            name: "no tag at all, onto a tape pool carrying two",
            kind: Kind::TapePool,
            created: vec![tag("team", "backup"), tag("env", "prod")],
            added: vec![],
            reported: vec![tag("team", "backup"), tag("env", "prod")],
        },
    ]
}

/// RULE: adding tags puts every pair the request carried on the resource its `ResourceARN`
/// names — a key the resource already carries taking the value the request brought, a key
/// it does not carry added, every other tag it carries left alone — so a reading of that
/// resource reports exactly those afterwards.
#[tokio::test]
async fn add_tags_to_resource_puts_the_named_tags_on_the_resource() {
    let router = emulator();
    let host = activate_gateway(&router, "addition-host-gw", &[tag("role", "host")]).await;

    for (index, case) in additions().into_iter().enumerate() {
        let Addition {
            name,
            kind,
            created,
            added,
            reported,
        } = case;
        let resource =
            create_resource(&router, kind, &host, &format!("addition-{index}"), &created).await;

        let answer = add_tags(&router, &resource, &added).await;
        assert_eq!(
            answer.status, 200,
            "case {name}: expected HTTP 200 from AddTagsToResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.string("ResourceARN"),
            resource,
            "case {name}: the answer must echo the resource the tags were added to, got {:?}",
            answer.body
        );

        let expected = expected_tags(&reported);
        let (found, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            found, expected,
            "case {name}: expected the resource to report the tags set on it, got {found:?}"
        );

        // A tag is a key-value pair, so adding the same tags again leaves the resource
        // carrying each key once with the same value.
        let again = add_tags(&router, &resource, &added).await;
        assert_eq!(
            again.status, 200,
            "case {name}: a repeated addition is answered too, got {} with {:?}",
            again.status, again.body
        );
        let (after, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            after, expected,
            "case {name}: a repeated addition must change nothing more, got {after:?}"
        );
    }

    // The gateway every share was created on kept its own tag: an addition reaches the one
    // resource its ARN names and no other.
    let (host_tags, _) = all_tags(&router, &host, None).await;
    assert_eq!(
        host_tags,
        expected_tags(&[tag("role", "host")]),
        "case the host gateway: an addition elsewhere must leave its tags alone, got \
         {host_tags:?}"
    );
}

/// RULE: an addition is refused for the ARNs a reading is refused for — a missing resource
/// of the kind the ARN spells, or a malformed parameter for a tapepool ARN naming no pool
/// and for a value naming no taggable resource of this service — and a refused addition
/// writes nothing.
#[tokio::test]
async fn add_tags_to_resource_refuses_an_arn_that_names_no_stored_resource() {
    let router = emulator();
    let kept_tags = vec![tag("team", "backup"), tag("env", "prod")];
    let gateway = activate_gateway(&router, "addition-kept-gw", &kept_tags).await;
    let share = create_share(&router, &gateway, "addition-kept-token", &kept_tags).await;
    let pool = create_pool(&router, "addition-kept-pool", &kept_tags).await;

    // A pool created and deleted a moment ago: the record is gone, so its ARN names no
    // pool any more.
    let deleted = create_pool(&router, "addition-deleted-pool", &kept_tags).await;
    let removed = call(&router, "DeleteTapePool", json!({ "PoolARN": &deleted })).await;
    assert_eq!(
        removed.status, 200,
        "the delete that sets up the deleted-pool row must succeed, got {} with {:?}",
        removed.status, removed.body
    );

    for (case, resource_arn, refused) in &missing_resources(&deleted) {
        let answer = add_tags(&router, resource_arn, &[tag("owner", "storage")]).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from AddTagsToResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            INVALID_GATEWAY_REQUEST,
            "case {case}: expected the modelled client error, got {:?}",
            answer.body
        );
        assert_refused(&answer, case, *refused, resource_arn);
        assert!(
            answer.body["ResourceARN"].as_str().is_none(),
            "case {case}: a refusal reports no resource, got {:?}",
            answer.body
        );
    }

    // A value that names no taggable resource of this service at all.
    for (case, resource_arn) in &malformed_resources() {
        let answer = add_tags(&router, resource_arn, &[tag("owner", "storage")]).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from AddTagsToResource, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.storage_gateway_error_code(),
            INVALID_PARAMETERS,
            "case {case}: expected error.errorCode {INVALID_PARAMETERS:?}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            format!("{INVALID_RESOURCE_PREFIX}{resource_arn}"),
            "case {case}: expected the supplied value quoted back, got {:?}",
            answer.message()
        );
    }

    // A tag set past the published maximum of tags per resource: refused, and the resource
    // keeps exactly the tags it carried. The maximum comes from `AddTagsToResource`'s own
    // documentation ("You can create a maximum of 50 tags for each resource"), while the
    // refusal states the resultant tag set and that ceiling, the sentence this service
    // answers a tag-cap refusal with — the only part of it that varies is the ceiling, so
    // no key, value or ARN the request carried appears in it.
    let past_the_maximum: Vec<Value> = (0..=MAX_TAGS_PER_RESOURCE)
        .map(|index| tag(&format!("over-{index:03}"), "v"))
        .collect();
    let mut repeating_a_key = past_the_maximum.clone();
    repeating_a_key.push(tag("over-000", "again"));
    for (case, over_cap) in [
        ("a tag set past the maximum", past_the_maximum),
        (
            "a tag set past the maximum with one key repeated",
            repeating_a_key,
        ),
    ] {
        let answer = add_tags(&router, &gateway, &over_cap).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400 from AddTagsToResource, got {} with {:?}",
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
            format!(
                "The resultant tag set must not have more than {MAX_TAGS_PER_RESOURCE} user \
                 tags."
            ),
            "case {case}: expected the tag-cap refusal sentence, got {:?}",
            answer.message()
        );
    }

    // Every refusal wrote nothing: each stored resource still carries both its tags.
    for (case, resource) in [
        ("the kept gateway", &gateway),
        ("the kept file share", &share),
        ("the kept tape pool", &pool),
    ] {
        let (reported, _) = all_tags(&router, resource, None).await;
        assert_eq!(
            reported,
            expected_tags(&kept_tags),
            "case {case}: a refused addition must leave the stored tags alone, got \
             {reported:?}"
        );
    }
}

/// RULE: a tag write is refused exactly when the RESULTANT tag set — the keys the resource
/// would carry once the request's pairs are merged into the ones it already carries — would
/// pass this service's per-resource user-tag cap, so a write at the cap that only gives
/// keys the resource already carries new values is stored; the refusal states the resultant
/// set and the cap in one fixed sentence whose only variable part is the cap, carrying no
/// value the request supplied.
#[tokio::test]
async fn add_tags_to_resource_refuses_only_a_resultant_tag_set_past_the_cap() {
    let router = emulator();
    let host = activate_gateway(&router, "cap-host-gw", &[tag("role", "host")]).await;
    let refusal =
        format!("The resultant tag set must not have more than {MAX_TAGS_PER_RESOURCE} user tags.");

    // Every taggable resource kind this service stores: the cap is the resource's, not one
    // operation's, so each kind is filled to it and pushed past it.
    for (index, (case, kind)) in [
        ("a gateway", Kind::Gateway),
        ("a file share", Kind::FileShare),
        ("a custom tape pool", Kind::TapePool),
    ]
    .into_iter()
    .enumerate()
    {
        let resource = create_resource(
            &router,
            kind,
            &host,
            &format!("cap-{index}"),
            &[tag("sim2real", "cap")],
        )
        .await;

        // Filled to exactly the cap: the last key the resource may carry is stored.
        let fill: Vec<Value> = (1..MAX_TAGS_PER_RESOURCE)
            .map(|key| tag(&format!("key-{key:03}"), "v"))
            .collect();
        let filled = add_tags(&router, &resource, &fill).await;
        assert_eq!(
            filled.status, 200,
            "case {case}: filling to the cap must be stored, got {} with {:?}",
            filled.status, filled.body
        );
        let (at_cap, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            at_cap.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {case}: expected {MAX_TAGS_PER_RESOURCE} tags at the cap, got {at_cap:?}"
        );

        // At the cap, a write naming only keys the resource already carries adds no key, so
        // the resultant set is still exactly the cap: it is stored.
        let overwrite = add_tags(
            &router,
            &resource,
            &[tag("sim2real", "again"), tag("key-001", "again")],
        )
        .await;
        assert_eq!(
            overwrite.status, 200,
            "case {case}: overwriting keys it carries at the cap must be stored, got {} with \
             {:?}",
            overwrite.status, overwrite.body
        );
        let (overwritten, _) = all_tags(&router, &resource, None).await;
        assert_eq!(
            overwritten.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {case}: an overwrite adds no key, expected {MAX_TAGS_PER_RESOURCE} tags, \
             got {overwritten:?}"
        );
        assert_eq!(
            overwritten.get("sim2real").map(String::as_str),
            Some("again"),
            "case {case}: expected the overwritten value, got {overwritten:?}"
        );

        // One key the resource does not carry: the resultant set would pass the cap, so the
        // write is refused in the service's own words and stores nothing.
        for (over_case, over_cap) in [
            ("one key it does not carry", vec![tag("overflow", "x")]),
            (
                "one key it does not carry beside one it does",
                vec![tag("key-001", "changed"), tag("overflow", "x")],
            ),
        ] {
            let answer = add_tags(&router, &resource, &over_cap).await;
            assert_eq!(
                answer.status, 400,
                "case {case}, {over_case}: expected HTTP 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                INVALID_GATEWAY_REQUEST,
                "case {case}, {over_case}: expected the modelled client error, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                refusal,
                "case {case}, {over_case}: expected the tag-cap refusal sentence, got {:?}",
                answer.message()
            );
            let (unchanged, _) = all_tags(&router, &resource, None).await;
            assert_eq!(
                unchanged, overwritten,
                "case {case}, {over_case}: a refused write stores nothing, got {unchanged:?}"
            );
        }
    }
}
