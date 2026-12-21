// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListResources`, the read that reports which resources the
//! resource shares of an account share.
//!
//! The rules under test, each asserted over a table of inputs rather than one case:
//!
//! * the read reports one entry per `RESOURCE` association the store holds for a
//!   selected share — the resource's own ARN, the resource share that shares it, its
//!   `status` following that association, its Region scope read off the ARN and its
//!   `type` reported as the resource-type catalog publishes it;
//! * every filter narrows that set and nothing else: `resourceShareArns` and
//!   `resourceArns` by ARN, `resourceType` by resource type however it is spelled,
//!   `resourceRegionScope` by scope (default `ALL`), `principal` by the principal the
//!   share is shared with, and `resourceOwner` by the account that owns the share;
//! * the read is `@paginated`: a page holds at most `maxResults` entries, following
//!   `nextToken` walks every entry exactly once, and the last page carries no token;
//! * a resource the share no longer shares, and a share that was deleted, report
//!   nothing;
//! * a malformed ARN, a share ARN nothing has, a resource type this service cannot
//!   share and a `nextToken` this service did not issue are each refused with the
//!   modelled error for that case.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// An Amazon EC2 subnet: a regional resource of a type the catalog publishes as
/// `ec2:Subnet`, spelled `subnet` in its own ARN.
const SUBNET: &str = LOCAL_RESOURCE;
/// A second subnet, so a share can hold two resources of one type.
const SUBNET_TWO: &str = LOCAL_RESOURCE_TWO;
/// A Systems Manager parameter: a regional resource whose published type carries a
/// capital the ARN's own spelling does not (`ssm:Parameter` against `ssm:parameter`).
const PARAMETER: &str = "arn:aws:ssm:us-west-2:000000000000:parameter/shared-config";
/// An IPAM pool, whose ARN names no Region, so its scope is `GLOBAL`; the catalog
/// publishes the type as `ec2:IpamPool` against the ARN's `ipam-pool`.
const IPAM_POOL: &str = "arn:aws:ec2::000000000000:ipam-pool/ipam-pool-0123456789abcdef0";
/// A custom billing view: a resource RAM shares whose type the catalog does NOT
/// publish, so the type reported for it is the one read off its own ARN.
const BILLING_VIEW: &str = "arn:aws:billing::000000000000:billingview/custom-0123456789ab";

/// An account outside the one that owns the shares.
const FOREIGN_ACCOUNT: &str = "111122223333";
/// A second one, shared with nothing.
const UNINVOLVED_ACCOUNT: &str = "444455556666";

/// The published maximum of the modelled `MaxResults` range (1..500).
const MAX_PAGE_SIZE: i64 = 500;

// ---------------------------------------------------------------------------
// What a reported resource carries
// ---------------------------------------------------------------------------

/// A row of the reported-resources table: the resources a share is created with, and
/// `(arn, type, resourceRegionScope)` for every resource the read must report.
struct ResourcesCase {
    case: &'static str,
    resources: Vec<&'static str>,
    expected: Vec<(&'static str, &'static str, &'static str)>,
}

#[tokio::test]
async fn a_share_reports_every_resource_it_shares() {
    // The rule generalises over the resources a share holds, so the rows differ along
    // their COUNT, their Region scope and their type: types the catalog publishes with
    // a different spelling from the one their ARNs carry, and one it does not publish
    // at all. The published spellings come from the catalog `ListResourceTypes`
    // reports (`RESOURCE_TYPES` in `src/state.rs`).
    let cases = vec![
        ResourcesCase {
            case: "a share with no resources",
            resources: vec![],
            expected: vec![],
        },
        ResourcesCase {
            case: "one subnet",
            resources: vec![SUBNET],
            expected: vec![(SUBNET, "ec2:Subnet", "REGIONAL")],
        },
        ResourcesCase {
            case: "a parameter, whose published type is spelled with a capital",
            resources: vec![PARAMETER],
            expected: vec![(PARAMETER, "ssm:Parameter", "REGIONAL")],
        },
        ResourcesCase {
            case: "two resources of one type",
            resources: vec![SUBNET, SUBNET_TWO],
            expected: vec![
                (SUBNET, "ec2:Subnet", "REGIONAL"),
                (SUBNET_TWO, "ec2:Subnet", "REGIONAL"),
            ],
        },
        ResourcesCase {
            case: "a global resource, whose ARN names no Region",
            resources: vec![IPAM_POOL],
            expected: vec![(IPAM_POOL, "ec2:IpamPool", "GLOBAL")],
        },
        ResourcesCase {
            case: "a resource whose type the catalog does not publish",
            resources: vec![BILLING_VIEW],
            expected: vec![(BILLING_VIEW, "billing:billingview", "GLOBAL")],
        },
        ResourcesCase {
            case: "resources of four services at once",
            resources: vec![BILLING_VIEW, PARAMETER, IPAM_POOL, SUBNET],
            expected: vec![
                (BILLING_VIEW, "billing:billingview", "GLOBAL"),
                (PARAMETER, "ssm:Parameter", "REGIONAL"),
                (IPAM_POOL, "ec2:IpamPool", "GLOBAL"),
                (SUBNET, "ec2:Subnet", "REGIONAL"),
            ],
        },
    ];

    for ResourcesCase {
        case,
        resources,
        expected,
    } in cases
    {
        let router = emulator();
        let share_arn = share_with(&router, case, "list-resources", &resources).await;

        let body = list_ok(
            &router,
            case,
            &json!({"resourceOwner": "SELF", "resourceShareArns": [share_arn.clone()]}),
        )
        .await;
        let reported = resources_of(case, &body);
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {case:?}: expected {} resources, got {body:?}",
            expected.len()
        );
        assert_eq!(
            body.get("nextToken"),
            None,
            "case {case:?}: a single page of results carries no nextToken, got {body:?}"
        );

        for (arn, resource_type, scope) in expected {
            let resource = reported
                .iter()
                .find(|reported| member(reported, "arn") == Some(arn))
                .unwrap_or_else(|| panic!("case {case:?}: {arn} was not reported, got {reported:?}"));
            assert_eq!(
                member(resource, "type"),
                Some(resource_type),
                "case {case:?}: expected type {resource_type} for {arn}, got {resource:?}"
            );
            assert_eq!(
                member(resource, "resourceRegionScope"),
                Some(scope),
                "case {case:?}: expected scope {scope} for {arn}, got {resource:?}"
            );
            assert_eq!(
                member(resource, "resourceShareArn"),
                Some(share_arn.as_str()),
                "case {case:?}: {arn} must name the share that shares it, got {resource:?}"
            );
            assert!(
                matches!(member(resource, "status"), Some("PENDING") | Some("AVAILABLE")),
                "case {case:?}: a resource of a live share is PENDING or AVAILABLE, got {resource:?}"
            );
            // Both timestamps are "the date and time when the resource was associated
            // with the resource share", so every reported resource carries them.
            for stamp in ["creationTime", "lastUpdatedTime"] {
                assert!(
                    resource.get(stamp).and_then(Value::as_f64).is_some(),
                    "case {case:?}: {arn} reported no {stamp}, got {resource:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_resources_status_follows_the_association_that_shares_it() {
    let router = emulator();
    let case = "a resource whose association has not settled yet";
    let share_arn = share_with(&router, case, "list-status", &[SUBNET]).await;
    let request = json!({"resourceOwner": "SELF", "resourceShareArns": [share_arn.clone()]});

    let body = list_ok(&router, case, &request).await;
    let resource = resources_of(case, &body).first().cloned().unwrap_or_default();
    assert_eq!(
        member(&resource, "status"),
        Some("PENDING"),
        "case {case:?}: a resource still being associated is PENDING, got {resource:?}"
    );

    // Reaching `ASSOCIATED` is a move the clock owes the association; once it falls due
    // the resource is available. Nothing in the service sleeps for it, and neither does
    // the test wait a fixed span: it looks again until the status holds.
    let case = "a resource whose association has settled";
    let resource = poll_for_status(&router, case, &request, "AVAILABLE").await;
    assert_eq!(
        member(&resource, "status"),
        Some("AVAILABLE"),
        "case {case:?}: an associated resource is AVAILABLE, got {resource:?}"
    );
}

// ---------------------------------------------------------------------------
// Filtering
// ---------------------------------------------------------------------------

/// A row of the filter table: a request body, and the resource ARNs it must report.
struct FilterCase {
    case: &'static str,
    request: Value,
    expected: Vec<&'static str>,
}

#[tokio::test]
async fn every_filter_narrows_the_reported_resources() {
    let router = emulator();
    // Two shares, so a filter that selects by share, by principal or by owner has
    // something to leave out.
    let first = share_with_principals(
        &router,
        "fixture",
        "list-filter-first",
        &[SUBNET, PARAMETER],
        &[FOREIGN_ACCOUNT],
    )
    .await;
    let second = share_with_principals(
        &router,
        "fixture",
        "list-filter-second",
        &[SUBNET_TWO, IPAM_POOL],
        &[ACCOUNT],
    )
    .await;

    // The rows differ along WHICH member filters and along the FORM of its value: one
    // ARN and several, a resource type spelled as the catalog publishes it and as the
    // resource's own ARN spells it, each value of the Region-scope filter and its
    // default, a principal a share names and one no share names, and both resource
    // owners.
    let cases = vec![
        FilterCase {
            case: "no filter but the required owner",
            request: json!({"resourceOwner": "SELF"}),
            expected: vec![SUBNET, PARAMETER, SUBNET_TWO, IPAM_POOL],
        },
        FilterCase {
            case: "one resourceShareArn",
            request: json!({"resourceOwner": "SELF", "resourceShareArns": [first.clone()]}),
            expected: vec![SUBNET, PARAMETER],
        },
        FilterCase {
            case: "both resourceShareArns",
            request: json!({
                "resourceOwner": "SELF",
                "resourceShareArns": [first.clone(), second.clone()],
            }),
            expected: vec![SUBNET, PARAMETER, SUBNET_TWO, IPAM_POOL],
        },
        FilterCase {
            case: "one resourceArn",
            request: json!({"resourceOwner": "SELF", "resourceArns": [PARAMETER]}),
            expected: vec![PARAMETER],
        },
        FilterCase {
            case: "two resourceArns, in different shares",
            request: json!({"resourceOwner": "SELF", "resourceArns": [SUBNET, IPAM_POOL]}),
            expected: vec![SUBNET, IPAM_POOL],
        },
        FilterCase {
            case: "a resourceArn no share holds",
            request: json!({"resourceOwner": "SELF", "resourceArns": [BILLING_VIEW]}),
            expected: vec![],
        },
        FilterCase {
            case: "resourceType as the catalog publishes it",
            request: json!({"resourceOwner": "SELF", "resourceType": "ssm:Parameter"}),
            expected: vec![PARAMETER],
        },
        FilterCase {
            case: "resourceType as the resource's own ARN spells it",
            request: json!({"resourceOwner": "SELF", "resourceType": "ssm:parameter"}),
            expected: vec![PARAMETER],
        },
        FilterCase {
            case: "resourceType matching two resources",
            request: json!({"resourceOwner": "SELF", "resourceType": "ec2:Subnet"}),
            expected: vec![SUBNET, SUBNET_TWO],
        },
        FilterCase {
            case: "resourceType whose published spelling carries no separator",
            request: json!({"resourceOwner": "SELF", "resourceType": "ec2:ipam-pool"}),
            expected: vec![IPAM_POOL],
        },
        FilterCase {
            case: "resourceType this service shares that no share here holds",
            request: json!({"resourceOwner": "SELF", "resourceType": "glue:Database"}),
            expected: vec![],
        },
        FilterCase {
            case: "resourceRegionScope GLOBAL",
            request: json!({"resourceOwner": "SELF", "resourceRegionScope": "GLOBAL"}),
            expected: vec![IPAM_POOL],
        },
        FilterCase {
            case: "resourceRegionScope REGIONAL",
            request: json!({"resourceOwner": "SELF", "resourceRegionScope": "REGIONAL"}),
            expected: vec![SUBNET, PARAMETER, SUBNET_TWO],
        },
        FilterCase {
            case: "resourceRegionScope ALL, which is also the default",
            request: json!({"resourceOwner": "SELF", "resourceRegionScope": "ALL"}),
            expected: vec![SUBNET, PARAMETER, SUBNET_TWO, IPAM_POOL],
        },
        FilterCase {
            case: "a principal one share is shared with",
            request: json!({"resourceOwner": "SELF", "principal": FOREIGN_ACCOUNT}),
            expected: vec![SUBNET, PARAMETER],
        },
        FilterCase {
            case: "a principal the other share is shared with",
            request: json!({"resourceOwner": "SELF", "principal": ACCOUNT}),
            expected: vec![SUBNET_TWO, IPAM_POOL],
        },
        FilterCase {
            case: "a principal no share is shared with",
            request: json!({"resourceOwner": "SELF", "principal": UNINVOLVED_ACCOUNT}),
            expected: vec![],
        },
        FilterCase {
            case: "resourceOwner OTHER-ACCOUNTS, which reports the shares owned elsewhere",
            request: json!({"resourceOwner": "OTHER-ACCOUNTS"}),
            expected: vec![],
        },
        FilterCase {
            case: "a share ARN and a resource type together",
            request: json!({
                "resourceOwner": "SELF",
                "resourceShareArns": [first.clone()],
                "resourceType": "ec2:Subnet",
            }),
            expected: vec![SUBNET],
        },
        FilterCase {
            case: "filters that select disjoint resources together",
            request: json!({
                "resourceOwner": "SELF",
                "resourceShareArns": [second.clone()],
                "resourceArns": [PARAMETER],
            }),
            expected: vec![],
        },
    ];

    for FilterCase {
        case,
        request,
        expected,
    } in cases
    {
        let reported = reported_arns(&router, case, &request).await;
        let wanted: BTreeSet<String> = expected.iter().map(|arn| arn.to_string()).collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected {wanted:?}, got {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Pagination
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_pages_together_report_every_resource_once() {
    let router = emulator();
    let all = [SUBNET, SUBNET_TWO, PARAMETER, IPAM_POOL];
    share_with(&router, "fixture", "list-page-first", &all[..2]).await;
    share_with(&router, "fixture", "list-page-second", &all[2..]).await;
    let expected: BTreeSet<String> = all.iter().map(|arn| arn.to_string()).collect();

    // One page size per row: below, at and above the number of resources, plus the
    // published maximum of the modelled `MaxResults` range (1..500).
    for page in [1i64, 2, 3, all.len() as i64, MAX_PAGE_SIZE] {
        let case = format!("maxResults={page}");
        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({"resourceOwner": "SELF", "maxResults": page});
            if let Some(token) = &next_token {
                request["nextToken"] = json!(token);
            }
            let body = list_ok(&router, &case, &request).await;
            let arns: Vec<String> = resources_of(&case, &body)
                .iter()
                .filter_map(|resource| member(resource, "arn").map(str::to_string))
                .collect();
            assert!(
                arns.len() as i64 <= page,
                "case {case:?}: a page carried {} resources, more than the {page} asked for",
                arns.len()
            );
            seen.extend(arns);
            next_token = body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            pages += 1;
            assert!(
                pages <= all.len() + 1,
                "case {case:?}: pagination did not terminate after {pages} pages"
            );
            if next_token.is_none() {
                break;
            }
        }
        let unique: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            unique.len(),
            seen.len(),
            "case {case:?}: a resource was reported twice across pages, got {seen:?}"
        );
        assert_eq!(
            unique, expected,
            "case {case:?}: the pages together must report every shared resource"
        );
    }

    // Each published bound of the modelled range, and one step past each.
    for (max_results, expect_ok) in [(1, true), (MAX_PAGE_SIZE, true), (0, false), (501, false)] {
        let case = format!("bound maxResults={max_results}");
        let (status, body) = list_resources(
            &router,
            &json!({"resourceOwner": "SELF", "maxResults": max_results}),
        )
        .await;
        if expect_ok {
            assert_eq!(
                status, 200,
                "case {case:?}: a value inside the range is accepted, got {status} with {body:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a value outside the range is refused, got {status} with {body:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// What a share no longer shares
// ---------------------------------------------------------------------------

#[tokio::test]
async fn only_what_a_share_currently_shares_is_reported() {
    let router = emulator();
    let case = "a share whose membership changes";
    let share_arn = share_with(&router, case, "list-membership", &[SUBNET]).await;
    let request = json!({"resourceOwner": "SELF", "resourceShareArns": [share_arn.clone()]});

    assert_eq!(
        reported_arns(&router, "after create", &request).await,
        BTreeSet::from([SUBNET.to_string()]),
        "case {case:?}: a created share reports the resource it was created with"
    );

    let (status, body) = associate(
        &router,
        &json!({"resourceShareArn": share_arn.clone(), "resourceArns": [PARAMETER]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: associate expected 200, got {status} with {body:?}"
    );
    assert_eq!(
        reported_arns(&router, "after associate", &request).await,
        BTreeSet::from([SUBNET.to_string(), PARAMETER.to_string()]),
        "case {case:?}: a newly associated resource is reported"
    );

    // A principal association is not a resource, however many of them a share has.
    let (status, body) = associate(
        &router,
        &json!({"resourceShareArn": share_arn.clone(), "principals": [FOREIGN_ACCOUNT]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: associate expected 200, got {status} with {body:?}"
    );
    assert_eq!(
        reported_arns(&router, "after a principal association", &request).await,
        BTreeSet::from([SUBNET.to_string(), PARAMETER.to_string()]),
        "case {case:?}: only RESOURCE associations are reported as resources"
    );

    let (status, body) = disassociate(
        &router,
        &json!({"resourceShareArn": share_arn.clone(), "resourceArns": [SUBNET]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: disassociate expected 200, got {status} with {body:?}"
    );
    assert_eq!(
        reported_arns(&router, "after disassociate", &request).await,
        BTreeSet::from([PARAMETER.to_string()]),
        "case {case:?}: a resource the share no longer shares is not reported"
    );

    let (status, body) = delete(&router, &share_arn, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: delete expected 200, got {status} with {body:?}"
    );
    assert_eq!(
        reported_arns(&router, "after delete", &json!({"resourceOwner": "SELF"})).await,
        BTreeSet::new(),
        "case {case:?}: a deleted share shares nothing"
    );
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// A row of the refusal table: a request, the modelled error it must be refused with,
/// and something its message must name.
struct RefusalCase {
    case: &'static str,
    request: Value,
    error: &'static str,
    message_names: String,
}

#[tokio::test]
async fn an_unanswerable_request_is_refused_with_the_modelled_error() {
    let router = emulator();
    share_with(&router, "fixture", "list-refusal", &[SUBNET]).await;
    let absent_share = format!("arn:aws:ram:{REGION}:{ACCOUNT}:resource-share/00000000-0000-0000-0000-000000000000");

    let cases = vec![
        RefusalCase {
            case: "a resourceShareArn that is not an ARN at all",
            request: json!({"resourceOwner": "SELF", "resourceShareArns": ["not-an-arn"]}),
            error: "MalformedArnException",
            message_names: "not-an-arn".to_string(),
        },
        RefusalCase {
            case: "a resourceShareArn naming another kind of resource",
            request: json!({
                "resourceOwner": "SELF",
                "resourceShareArns": [format!("arn:aws:ram:{REGION}:{ACCOUNT}:permission/example")],
            }),
            error: "MalformedArnException",
            message_names: "permission/example".to_string(),
        },
        RefusalCase {
            case: "a resourceArn that is not an ARN at all",
            request: json!({"resourceOwner": "SELF", "resourceArns": ["subnet-1111"]}),
            error: "MalformedArnException",
            message_names: "subnet-1111".to_string(),
        },
        RefusalCase {
            case: "a resourceArn of a type this service cannot share",
            request: json!({"resourceOwner": "SELF", "resourceArns": ["arn:aws:s3:::example-bucket"]}),
            error: "MalformedArnException",
            message_names: "cannot share".to_string(),
        },
        RefusalCase {
            case: "a well-formed share ARN no share has",
            request: json!({"resourceOwner": "SELF", "resourceShareArns": [absent_share.clone()]}),
            error: "UnknownResourceException",
            message_names: absent_share.clone(),
        },
        RefusalCase {
            case: "a resourceType this service does not share",
            request: json!({"resourceOwner": "SELF", "resourceType": "ec2:NotAResourceType"}),
            error: "InvalidParameterException",
            message_names: "ec2:NotAResourceType".to_string(),
        },
        RefusalCase {
            case: "a resourceType that is not a resource type at all",
            request: json!({"resourceOwner": "SELF", "resourceType": "parameter"}),
            error: "InvalidParameterException",
            message_names: "parameter".to_string(),
        },
        RefusalCase {
            case: "a nextToken this service did not issue",
            request: json!({"resourceOwner": "SELF", "nextToken": "not-a-token"}),
            error: "InvalidNextTokenException",
            message_names: "nextToken".to_string(),
        },
        RefusalCase {
            case: "a nextToken that decodes to something that is no association",
            request: json!({"resourceOwner": "SELF", "nextToken": "6e6f7065"}),
            error: "InvalidNextTokenException",
            message_names: "nextToken".to_string(),
        },
    ];

    for RefusalCase {
        case,
        request,
        error,
        message_names,
    } in cases
    {
        let (status, body) = list_resources(&router, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            error,
            "case {case:?}: expected {error}, got {body:?}"
        );
        let message = error_message(&body);
        assert!(
            message.contains(&message_names),
            "case {case:?}: the message must name {message_names:?}, got {message:?}"
        );
    }

    // A refused read reports nothing, so the resource the fixture share holds is still
    // reported by a request the service can answer.
    assert_eq!(
        reported_arns(&router, "after the refusals", &json!({"resourceOwner": "SELF"})).await,
        BTreeSet::from([SUBNET.to_string()]),
        "a refused read leaves what the shares share untouched"
    );
}

/// A row of the resource-type filter table: the value `resourceType` carries, and the
/// value the refusal sentence must name, or `None` when the type is one this service
/// shares and the read is served.
struct ResourceTypeFilterCase {
    case: &'static str,
    resource_type: String,
    refused_naming: Option<String>,
}

#[tokio::test]
async fn a_resource_type_filter_naming_no_shared_type_is_refused_with_rams_wording() {
    let router = emulator();
    share_with(&router, "fixture", "type-filter-share", &[SUBNET, BILLING_VIEW]).await;

    // The rule generalises over the VALUE the filter carries, so the rows differ along
    // the way a value misses the catalog: a resource code the service does not have, a
    // service this one cannot share at all, a value carrying no service code, one
    // carrying too many, and one longer than a refusal names in full. The served rows
    // are types this service shares — the catalog `ListResourceTypes` publishes
    // (`RESOURCE_TYPES` in `src/state.rs`), plus the shareable type it does not publish
    // — spelled as the catalog publishes them and as a resource's own ARN spells them.
    let long_type = format!("ec2:{}", "Z".repeat(120));
    let cases = vec![
        ResourceTypeFilterCase {
            case: "a resource code a service this one shares does not have",
            resource_type: "ec2:NoSuchResourceCode".to_string(),
            refused_naming: Some("ec2:NoSuchResourceCode".to_string()),
        },
        ResourceTypeFilterCase {
            case: "a resource code of a service that shares other types",
            resource_type: "backup:RecoveryPointVault".to_string(),
            refused_naming: Some("backup:RecoveryPointVault".to_string()),
        },
        ResourceTypeFilterCase {
            case: "a well-formed type of a service this one cannot share",
            resource_type: "s3:Bucket".to_string(),
            refused_naming: Some("s3:Bucket".to_string()),
        },
        ResourceTypeFilterCase {
            case: "a value carrying no service code",
            resource_type: "Subnet".to_string(),
            refused_naming: Some("Subnet".to_string()),
        },
        ResourceTypeFilterCase {
            case: "a value carrying a third segment",
            resource_type: "ec2:Subnet:extra".to_string(),
            refused_naming: Some("ec2:Subnet:extra".to_string()),
        },
        ResourceTypeFilterCase {
            case: "a value longer than a refusal names in full",
            resource_type: long_type.clone(),
            refused_naming: Some(format!("{}\u{2026}", &long_type[..64])),
        },
        ResourceTypeFilterCase {
            case: "a type the catalog publishes",
            resource_type: "ec2:Subnet".to_string(),
            refused_naming: None,
        },
        ResourceTypeFilterCase {
            case: "a published type spelled as a resource's own ARN spells it",
            resource_type: "ssm:parameter".to_string(),
            refused_naming: None,
        },
        ResourceTypeFilterCase {
            case: "a type this service shares that the catalog does not publish",
            resource_type: "billing:billingview".to_string(),
            refused_naming: None,
        },
    ];

    for ResourceTypeFilterCase {
        case,
        resource_type,
        refused_naming,
    } in cases
    {
        let request = json!({"resourceOwner": "SELF", "resourceType": resource_type});
        let (status, body) = list_resources(&router, &request).await;
        let Some(named) = refused_naming else {
            assert_eq!(
                status, 200,
                "case {case:?}: a type this service shares is served, got {status} with {body:?}"
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterException",
            "case {case:?}: expected InvalidParameterException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            format!("Invalid resource type: {named}"),
            "case {case:?}: unexpected refusal wording, got {body:?}"
        );
    }

    // A refused read reports nothing, so the resources the fixture share holds are still
    // reported by a read this service can answer.
    assert_eq!(
        reported_arns(&router, "after the refusals", &json!({"resourceOwner": "SELF"})).await,
        BTreeSet::from([SUBNET.to_string(), BILLING_VIEW.to_string()]),
        "a refused read leaves what the shares share untouched"
    );
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// A string member of a reported object.
fn member<'a>(value: &'a Value, member: &str) -> Option<&'a str> {
    value.get(member).and_then(Value::as_str)
}

/// `ListResources` over the wire.
async fn list_resources(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listresources", Some(body)).await
}

/// The same call, which must have succeeded.
async fn list_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, reported) = list_resources(router, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} with {reported:?}"
    );
    reported
}

/// The `resources` a successful read reported. A read that reports none must report an
/// empty list, so a caller can tell "no resources" from "resources not reported".
fn resources_of(case: &str, body: &Value) -> Vec<Value> {
    body.get("resources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: response carried no resources, got {body:?}"))
}

/// The set of resource ARNs a successful read reported.
async fn reported_arns(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
) -> BTreeSet<String> {
    let body = list_ok(router, case, request).await;
    resources_of(case, &body)
        .iter()
        .filter_map(|resource| member(resource, "arn").map(str::to_string))
        .collect()
}

/// A share holding `resources`, created through `CreateResourceShare`; answers its ARN.
async fn share_with(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    resources: &[&str],
) -> String {
    share_with_principals(router, case, name, resources, &[]).await
}

/// The same, shared with `principals` as well.
async fn share_with_principals(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    resources: &[&str],
    principals: &[&str],
) -> String {
    let share = create_ok(
        router,
        case,
        &json!({"name": name, "resourceArns": resources, "principals": principals}),
    )
    .await;
    arn_of(case, &share)
}

/// Read until the first reported resource carries `status`, or a generous deadline
/// passes; answers whatever the last read reported.
async fn poll_for_status(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    status: &str,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let body = list_ok(router, case, request).await;
        let resource = resources_of(case, &body).first().cloned().unwrap_or_default();
        if member(&resource, "status") == Some(status) || Instant::now() >= deadline {
            return resource;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
