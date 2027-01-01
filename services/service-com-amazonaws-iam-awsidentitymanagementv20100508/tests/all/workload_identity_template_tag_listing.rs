// SPDX-License-Identifier: CC0-1.0

//! `ListWorkloadIdentityTemplateTags`, end to end over the awsQuery wire.
//!
//! RULE under test: the listing REPORTS the tag set the addressed workload identity
//! template PERSISTS, sorted by tag key, paged over that same key order by `MaxItems` and
//! `Marker` so every tag is reported exactly once and only a truncated page carries the
//! token that resumes after it, and it writes nothing — while an ARN the collection holds
//! no template under, a `Marker` this service did not issue for that template's tags and a
//! caller whose identity-based policies do not allow the read are each refused.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the tag
//! count from none to the published maximum, the order the tags arrive in, the alphabet and
//! the published length bounds of the keys and values, the page size, the way an ARN fails
//! to name a held template, and the statements in force on the caller — so no single
//! request is the specification.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the
//! HTTP behaviour (status, awsQuery error code, XML members) of tags that were PERSISTED by
//! `CreateWorkloadIdentityTemplate`, never a handler called directly. The awsQuery harness
//! is the one `tests/all/user_lifecycle.rs` owns, the parameter and tag readers are
//! `tests/all/role_lifecycle.rs`'s, the tag-list builders are `tests/all/role_tags.rs`'s,
//! the distinct-tag fixture is `tests/all/role_tag_removal.rs`'s and the signing principal
//! and policy documents are `tests/all/identity_policy_enforcement.rs`'s — so a request is
//! built and read exactly one way across this crate.

use std::collections::BTreeMap;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::MAX_TAGS_PER_ENTITY;
use smithy_server_runtime::MultiServiceRouter;

use crate::identity_policy_enforcement::{principal, statement};
use crate::role_lifecycle::{borrowed, param, reported_tags};
use crate::role_tag_removal::fixture;
use crate::role_tags::{expected_map, tags};
use crate::user_lifecycle::{
    account_id, assert_access_denied_message, call, call_signed_by, element, elements, error_code,
    router,
};

/// The IAM action a policy statement names this read by.
const ACTION: &str = "iam:ListWorkloadIdentityTemplateTags";

/// The awsQuery error code and status `NoSuchEntityException` carries
/// (`smithy_query(query="operation", operation="ListWorkloadIdentityTemplateTags")` ->
/// `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// A pattern that renders identifiers, whose grammar
/// `WorkloadIdentityTemplatePathPatternType` publishes: slash-delimited segments, each a
/// plain literal or exactly one whole placeholder, at least one placeholder.
const PATH_PATTERN: &str = "{aws:WorkloadAttestation/aws/eks/ClusterName}/prod";

/// The ARN a template named `name` carries in this account's collection.
fn template_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:workload-identity-template/{name}",
        account_id()
    )
}

/// One template's tag set, as the create that persists it carries it.
#[derive(Debug, Clone)]
struct TagCase {
    /// What the row is called in an assertion message.
    name: String,
    /// The tags the create carries, in REQUEST order — which is not the sorted order for
    /// most rows, because the sorting is the rule under test.
    tags: Vec<(String, String)>,
}

impl TagCase {
    fn new(name: &str, pairs: &[(&str, &str)]) -> Self {
        Self {
            name: name.to_string(),
            tags: tags(pairs),
        }
    }

    /// The tag keys in the order the listing must report them: ascending by key.
    fn sorted_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.tags.iter().map(|(key, _)| key.clone()).collect();
        keys.sort();
        keys
    }

    fn expected(&self) -> BTreeMap<String, String> {
        expected_map(&self.tags)
    }
}

/// A tag set of `count` tags whose keys arrive in an order that is NOT the sorted one (the
/// stride walks the key space), so a listing that reported insertion order would differ
/// from one that sorted.
fn scrambled(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| {
            let key = (index * 17) % count.max(1);
            (format!("key-{key:02}"), format!("value-{key:02}"))
        })
        .collect()
}

/// The tag-set table. Rows span the tag count (none, one, a few, the published maximum),
/// the arrival order (reversed, scrambled), and the alphabet and length bounds
/// `tagKeyType` (len 1..128, pattern `^[\p{L}\p{Z}\p{N}_.:/=+\-@]+$`) and `tagValueType`
/// (len 0..256, the same pattern with `*`) publish
/// (`smithy_query(query="shape", shape="Tag")`).
fn tag_cases() -> Vec<TagCase> {
    let longest_key = "k".repeat(128);
    let longest_value = "v".repeat(256);
    vec![
        // "If no tags are attached to the specified resource, the response contains an
        // empty list" (`ListWorkloadIdentityTemplateTags$Tags`).
        TagCase::new("NoTags", &[]),
        // `Tag$Key`'s own documented example ("Department or Cost Center are common
        // choices").
        TagCase::new("OneTag", &[("Department", "Engineering")]),
        TagCase::new(
            "ArrivingReversed",
            &[("zone", "c"), ("owner", "ops"), ("app", "portal")],
        ),
        TagCase::new(
            "ArrivingUnsorted",
            &[
                ("zone", "c"),
                ("Application", "portal"),
                ("owner", "ops"),
                ("Account", "42"),
            ],
        ),
        TagCase::new(
            "AlphabetSpanning",
            &[
                ("Cost Center", "Human Resources"),
                ("owner@example.com", "ops"),
                ("project/name", "emulator"),
                ("key=value", "="),
                ("dash-key", "-"),
                ("dot.key", "."),
                ("colon:key", ":"),
                ("plus+key", "+"),
                ("under_score", "_"),
                ("Ünicode", "Grüße"),
                ("7", "seven"),
                ("empty-value", ""),
            ],
        ),
        TagCase::new(
            "LengthBounds",
            &[
                (longest_key.as_str(), "at the key bound"),
                ("longest-value", longest_value.as_str()),
                ("x", ""),
            ],
        ),
        TagCase {
            name: "MaxTags".to_string(),
            tags: fixture(MAX_TAGS_PER_ENTITY),
        },
        TagCase {
            name: "MaxTagsScrambled".to_string(),
            tags: scrambled(MAX_TAGS_PER_ENTITY),
        },
    ]
}

/// Create the fixture provider named `name`, and answer its ARN.
async fn create_provider(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let params = vec![
        param("ProviderName", name),
        param("Scheme", "SPIFFE"),
        param(
            "WorkloadIdentityDomain",
            &format!("{}.example.com", name.to_lowercase()),
        ),
    ];
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture provider must be created, got {status} with body {body}"
    );
    format!(
        "arn:aws:iam::{}:workload-identity-provider/{name}",
        account_id()
    )
}

/// Create a template named `name` under a provider of its own, carrying `held`, and answer
/// the template's ARN.
async fn create_template(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    held: &[(String, String)],
) -> String {
    let provider = create_provider(router, case, &format!("P{name}")).await;
    let mut params = vec![
        param("Name", name),
        param("WorkloadIdentityProviderArn", &provider),
        param("PathPattern", PATH_PATTERN),
    ];
    for (index, (key, value)) in held.iter().enumerate() {
        let position = index + 1;
        params.push(param(&format!("Tags.member.{position}.Key"), key));
        params.push(param(&format!("Tags.member.{position}.Value"), value));
    }
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture template must be created, got {status} with body {body}"
    );
    template_arn(name)
}

/// One `ListWorkloadIdentityTemplateTags` call, with an optional page size and marker.
async fn list_tags(
    router: &MultiServiceRouter,
    arn: &str,
    max_items: Option<i32>,
    marker: Option<&str>,
) -> (u16, String) {
    list_tags_signed(router, None, arn, max_items, marker).await
}

/// One `ListWorkloadIdentityTemplateTags` call presented as signed by `access_key_id`.
async fn list_tags_signed(
    router: &MultiServiceRouter,
    access_key_id: Option<&str>,
    arn: &str,
    max_items: Option<i32>,
    marker: Option<&str>,
) -> (u16, String) {
    let mut params = vec![param("WorkloadIdentityTemplateArn", arn)];
    if let Some(size) = max_items {
        params.push(param("MaxItems", &size.to_string()));
    }
    if let Some(token) = marker {
        params.push(param("Marker", token));
    }
    call_signed_by(
        router,
        access_key_id,
        "ListWorkloadIdentityTemplateTags",
        &borrowed(&params),
    )
    .await
}

/// RULE: the listing reports the tag set the addressed template PERSISTS, sorted by tag
/// key, and a set that fits one page is not truncated and carries no `Marker`.
#[tokio::test]
async fn the_listing_reports_the_persisted_tags_sorted_by_key() {
    let router = router();

    for (index, case) in tag_cases().iter().enumerate() {
        let arn = create_template(&router, &case.name, &format!("Sorted{index}"), &case.tags).await;

        let (status, body) = list_tags(&router, &arn, None, None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with body {body}",
            case.name
        );
        assert_eq!(
            elements(&body, "Key"),
            case.sorted_keys(),
            "case {:?}: expected every tag key sorted by key {:?}, got {body}",
            case.name,
            case.sorted_keys()
        );
        assert_eq!(
            reported_tags(&body),
            case.expected(),
            "case {:?}: expected the persisted tags {:?}, got {body}",
            case.name,
            case.expected()
        );
        // A tag set can hold at most the tags one IAM resource may carry, and a request
        // that omits `MaxItems` "leaves the page size to the service" — which reports the
        // whole set — so an unpaged listing is never truncated.
        assert_eq!(
            element(&body, "IsTruncated"),
            "false",
            "case {:?}: expected a whole tag set to fit one unpaged listing, got {body}",
            case.name
        );
        assert!(
            elements(&body, "Marker").is_empty(),
            "case {:?}: expected an untruncated page to carry no Marker, got {body}",
            case.name
        );
    }
}

/// RULE: paging walks the SAME key order, so whatever the page size every tag is reported
/// exactly once, in ascending key order, and only a truncated page carries the `Marker` that
/// resumes after it.
#[tokio::test]
async fn paging_reports_every_tag_exactly_once_in_key_order() {
    let router = router();

    for (index, case) in tag_cases().iter().enumerate() {
        let arn = create_template(&router, &case.name, &format!("Paged{index}"), &case.tags).await;
        let expected = case.sorted_keys();
        // Rows span the page size: the published minimum, sizes that do and do not divide
        // the set, a size equal to the set, the published maximum, and the
        // absent-parameter case. `maxItemsType` is range 1..1000
        // (`smithy_query(query="operation", operation="ListWorkloadIdentityTemplateTags")`).
        let page_sizes: Vec<Option<i32>> = vec![
            Some(1),
            Some(2),
            Some(7),
            Some(expected.len().max(1) as i32),
            Some(1000),
            None,
        ];

        for page_size in page_sizes {
            let label = format!("{} with MaxItems={page_size:?}", case.name);
            let mut seen: Vec<String> = Vec::new();
            let mut marker: Option<String> = None;
            let mut pages = 0;

            loop {
                let (status, body) = list_tags(&router, &arn, page_size, marker.as_deref()).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: expected HTTP 200, got {status} with body {body}"
                );
                let page = elements(&body, "Key");
                if let Some(size) = page_size {
                    assert!(
                        page.len() <= size as usize,
                        "case {label:?}: expected at most {size} tags on a page, got {}",
                        page.len()
                    );
                }
                seen.extend(page);

                let truncated = element(&body, "IsTruncated");
                let page_marker = elements(&body, "Marker");
                if truncated == "true" {
                    assert_eq!(
                        page_marker.len(),
                        1,
                        "case {label:?}: expected a truncated page to carry one Marker, got \
                         {page_marker:?}"
                    );
                    marker = Some(page_marker.into_iter().next().expect("a marker"));
                } else {
                    assert_eq!(
                        truncated, "false",
                        "case {label:?}: expected IsTruncated true or false, got {truncated:?}"
                    );
                    assert!(
                        page_marker.is_empty(),
                        "case {label:?}: expected a final page to carry no Marker, got \
                         {page_marker:?}"
                    );
                    break;
                }

                pages += 1;
                assert!(
                    pages <= expected.len() + 1,
                    "case {label:?}: expected pagination to terminate, it did not after \
                     {pages} pages"
                );
            }

            assert_eq!(
                seen, expected,
                "case {label:?}: expected every tag exactly once in key order {expected:?}, got \
                 {seen:?}"
            );
        }
    }
}

/// RULE: the listing is a READ — two calls report the same tags, and the template the
/// reporting half (`GetWorkloadIdentityTemplate`) reads back is unchanged by having been
/// listed.
#[tokio::test]
async fn listing_tags_changes_nothing_a_later_caller_sees() {
    let router = router();

    for (index, case) in tag_cases().iter().enumerate() {
        let arn = create_template(&router, &case.name, &format!("Read{index}"), &case.tags).await;

        let (_, first) = list_tags(&router, &arn, None, None).await;
        // A paged walk, which issues markers, must leave the set alone too.
        let (_, paged) = list_tags(&router, &arn, Some(1), None).await;
        let (_, second) = list_tags(&router, &arn, None, None).await;
        assert_eq!(
            elements(&first, "Key"),
            elements(&second, "Key"),
            "case {:?}: expected two listings to report the same tag keys in the same order, \
             the paged walk answered {paged}",
            case.name
        );
        assert_eq!(
            reported_tags(&first),
            reported_tags(&second),
            "case {:?}: expected two listings to report the same tags, got {first} then \
             {second}",
            case.name
        );

        let (status, read) = call(
            &router,
            "GetWorkloadIdentityTemplate",
            &[("WorkloadIdentityTemplateArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the template to still read back, got {status} with body {read}",
            case.name
        );
        assert_eq!(
            reported_tags(&read),
            case.expected(),
            "case {:?}: expected listing the tags to leave the held tags {:?} alone, got {read}",
            case.name,
            case.expected()
        );
    }
}

/// RULE: an ARN the collection holds no template under names no template whose tags could be
/// reported, so the call is refused `NoSuchEntity` (HTTP 404) with IAM's absent-entity
/// sentence naming the template the ARN addressed, and the held template's tags are left
/// exactly as its create stored them.
#[tokio::test]
async fn an_arn_naming_no_held_template_is_not_found() {
    let router = router();
    let held = tags(&[("env", "prod"), ("team", "payments")]);
    let arn = create_template(&router, "the held template", "Held", &held).await;

    // Rows: a name nothing is held under, the held name in another case (an ARN's resource
    // part is case-sensitive), another collection's ARN for the held name, an ARN of
    // another IAM resource type, and a template ARN in another account.
    let absent = [
        ("a name nothing is held under", template_arn("Nothing")),
        ("the held name in another case", template_arn("held")),
        (
            "another collection's template ARN",
            "arn:aws:iam::o-a1b2c3d4e5:workload-identity-template/Held".to_string(),
        ),
        (
            "an ARN of another resource type",
            format!("arn:aws:iam::{}:saml-provider/Held", account_id()),
        ),
        (
            "another account's template ARN",
            "arn:aws:iam::111122223333:workload-identity-template/Held".to_string(),
        ),
    ];

    for (case, absent_arn) in &absent {
        // IAM states an absent entity as `The <Entity> with name <name> cannot be found.`:
        // fixed text around the NAME read off the ARN the request carried, which is the
        // leaf of its resource part.
        let name = absent_arn
            .rsplit_once('/')
            .map_or(absent_arn.as_str(), |(_, leaf)| leaf);
        let expected_message =
            format!("The Workload Identity Template with name {name} cannot be found.");
        let (status, body) = list_tags(&router, absent_arn, None, None).await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected HTTP {NO_SUCH_ENTITY_STATUS} for {absent_arn:?}, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {body}"
        );
    }

    // Every refusal above left the held template's tags exactly as its create stored them.
    let (status, body) = list_tags(&router, &arn, None, None).await;
    assert_eq!(
        status, 200,
        "expected the held template's tags to still be served, got {status} with body {body}"
    );
    assert_eq!(
        reported_tags(&body),
        expected_map(&held),
        "expected the persisted tags {:?}, got {body}",
        expected_map(&held)
    );
}

/// RULE: a `Marker` names a position in ONE template's tag order, so a token this service did
/// not issue for that template's tags — a foreign string, or a token it issued while paging
/// ANOTHER template's tags — is refused with the code IAM answers a pagination marker it did
/// not issue with (`ValidationError`) rather than read as "start from the beginning", while
/// the template's own marker resumes the walk.
#[tokio::test]
async fn a_marker_this_service_did_not_issue_for_these_tags_is_refused() {
    let router = router();
    let paged = tags(&[("app", "portal"), ("owner", "ops"), ("zone", "c")]);
    let arn = create_template(&router, "the paged template", "Marked", &paged).await;
    let other_arn = create_template(
        &router,
        "another template",
        "OtherMarked",
        &tags(&[("alpha", "1"), ("beta", "2")]),
    )
    .await;

    for bogus in ["not-a-marker", "zz", "0g", "  "] {
        let (status, body) = list_tags(&router, &arn, None, Some(bogus)).await;
        assert_eq!(
            status, 400,
            "case {bogus:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationError",
            "case {bogus:?}: expected ValidationError, got {body}"
        );
    }

    // A marker issued while paging the OTHER template's tags names no position in this
    // template's.
    let (status, first_page) = list_tags(&router, &other_arn, Some(1), None).await;
    assert_eq!(
        status, 200,
        "expected the fixture page to be served, got {status} with body {first_page}"
    );
    let foreign = element(&first_page, "Marker");
    let (status, body) = list_tags(&router, &arn, Some(1), Some(&foreign)).await;
    assert_eq!(
        status, 400,
        "case {foreign:?}: expected HTTP 400 for a marker issued for another template's tags, \
         got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationError",
        "case {foreign:?}: expected ValidationError, got {body}"
    );

    // And the template's OWN marker resumes the walk: the page after it is the rest of the
    // set, in key order.
    let (_, own_first) = list_tags(&router, &arn, Some(1), None).await;
    let own_marker = element(&own_first, "Marker");
    let (status, rest) = list_tags(&router, &arn, None, Some(&own_marker)).await;
    assert_eq!(
        status, 200,
        "expected a marker this service issued to be accepted, got {status} with body {rest}"
    );
    let mut keys: Vec<String> = paged.iter().map(|(key, _)| key.clone()).collect();
    keys.sort();
    assert_eq!(
        elements(&rest, "Key"),
        keys[1..].to_vec(),
        "expected the page after the first marker to be the rest of the set in key order {:?}, \
         got {rest}",
        &keys[1..]
    );
}

/// RULE: `MaxItems` outside its published range is refused before the operation runs, and
/// each published bound itself is accepted.
#[tokio::test]
async fn a_page_size_outside_the_published_range_is_refused() {
    let router = router();
    let arn = create_template(
        &router,
        "the page-size template",
        "Bounds",
        &tags(&[("Department", "Engineering")]),
    )
    .await;

    // One past each bound of `maxItemsType` (range 1..1000).
    for out_of_range in [0, 1001, -1] {
        let (status, body) = list_tags(&router, &arn, Some(out_of_range), None).await;
        assert_eq!(
            status, 400,
            "case {out_of_range:?}: expected HTTP 400, got {status} with body {body}"
        );
    }
    // Each published bound itself.
    for in_range in [1, 1000] {
        let (status, body) = list_tags(&router, &arn, Some(in_range), None).await;
        assert_eq!(
            status, 200,
            "case {in_range:?}: expected HTTP 200, got {status} with body {body}"
        );
    }
}

/// What a signed row expects the call to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decided {
    /// HTTP 200: the policies in force permit the read.
    Served,
    /// HTTP 403 `AccessDenied` because a statement about the request says `Deny`.
    ExplicitDeny,
    /// HTTP 403 `AccessDenied` because no statement about the request says `Allow`.
    NoAllow,
}

/// The documents in force on the row's caller, built from the row's own template ARN — which
/// is only known once the template exists.
type Policies = Box<dyn Fn(&str) -> Vec<(String, String)>>;

/// RULE: IAM authorizes its own API, so a signed listing is decided against the signing
/// principal's identity-based policies before any tag is reported — a `Deny` about the
/// request refuses it whatever any `Allow` says, an `Allow` with no such `Deny` serves it,
/// and a principal with neither is refused — and a refusal is HTTP 403 `AccessDenied` naming
/// the principal, the action and the template.
#[tokio::test]
async fn a_signed_listing_is_decided_against_the_callers_identity_policies() {
    let router = router();
    let held = tags(&[("env", "prod"), ("team", "payments")]);

    let rows: Vec<(&str, Policies, Decided)> = vec![
        (
            "no identity-based policy at all",
            Box::new(|_arn: &str| Vec::new()),
            Decided::NoAllow,
        ),
        (
            "an Allow naming the action on every resource",
            Box::new(|_arn: &str| {
                vec![("allow-list".to_string(), statement("Allow", ACTION, "*"))]
            }),
            Decided::Served,
        ),
        (
            "an Allow scoped to the template the request addresses",
            Box::new(|arn: &str| {
                vec![(
                    "allow-this-template".to_string(),
                    statement("Allow", ACTION, arn),
                )]
            }),
            Decided::Served,
        ),
        (
            "an Allow whose action element is a wildcard run",
            Box::new(|_arn: &str| {
                vec![(
                    "allow-list-star".to_string(),
                    statement("Allow", "iam:List*", "*"),
                )]
            }),
            Decided::Served,
        ),
        (
            "an Allow for the template's own read only",
            Box::new(|_arn: &str| {
                vec![(
                    "allow-get".to_string(),
                    statement("Allow", "iam:GetWorkloadIdentityTemplate", "*"),
                )]
            }),
            Decided::NoAllow,
        ),
        (
            "an Allow scoped to another template's ARN",
            Box::new(|_arn: &str| {
                vec![(
                    "allow-other-template".to_string(),
                    statement("Allow", ACTION, &template_arn("Elsewhere")),
                )]
            }),
            Decided::NoAllow,
        ),
        (
            "a Deny naming the action beside an Allow",
            Box::new(|_arn: &str| {
                vec![
                    ("allow-list".to_string(), statement("Allow", ACTION, "*")),
                    ("deny-list".to_string(), statement("Deny", ACTION, "*")),
                ]
            }),
            Decided::ExplicitDeny,
        ),
        (
            "a Deny scoped to the template the request addresses",
            Box::new(|arn: &str| {
                vec![
                    ("allow-list".to_string(), statement("Allow", ACTION, "*")),
                    (
                        "deny-this-template".to_string(),
                        statement("Deny", ACTION, arn),
                    ),
                ]
            }),
            Decided::ExplicitDeny,
        ),
    ];

    for (index, (case, policies, expect)) in rows.iter().enumerate() {
        let arn = create_template(&router, case, &format!("Signed{index}"), &held).await;
        let user_name = format!("templatetaglister{index}");
        let access_key_id = principal(&router, case, &user_name, &policies(&arn)).await;

        let (status, body) = list_tags_signed(&router, Some(&access_key_id), &arn, None, None).await;

        match expect {
            Decided::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the call to be served, got {status} with body {body}"
                );
                assert_eq!(
                    reported_tags(&body),
                    expected_map(&held),
                    "case {case:?}: expected the persisted tags {:?}, got {body}",
                    expected_map(&held)
                );
            }
            Decided::ExplicitDeny | Decided::NoAllow => {
                assert_eq!(
                    status, 403,
                    "case {case:?}: expected HTTP 403, got {status} with body {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "AccessDenied",
                    "case {case:?}: expected the error code AccessDenied, got {body}"
                );
                let reason = if *expect == Decided::ExplicitDeny {
                    "with an explicit deny in an identity-based policy".to_string()
                } else {
                    format!("because no identity-based policy allows the {ACTION} action")
                };
                assert_access_denied_message(
                    case,
                    &element(&body, "Message"),
                    &format!("arn:aws:iam::{}:user/{user_name}", account_id()),
                    ACTION,
                    &format!("workload-identity-template {arn}"),
                    &reason,
                );
            }
        }
    }
}

/// RULE: the decision precedes the store lookup, so a caller whose policies do not allow the
/// action is refused HTTP 403 `AccessDenied` for an ARN the collection holds no template
/// under — the refusal says nothing about whether that template exists — while the same
/// request from a caller the policies DO allow reaches the lookup and is answered with the
/// missing entity.
#[tokio::test]
async fn an_unauthorized_caller_is_refused_before_the_template_is_looked_up() {
    let router = router();

    // Rows: a name nothing is held under, another collection's ARN and an ARN of another
    // IAM resource type.
    let absent = [
        ("a name nothing is held under", template_arn("Absent")),
        (
            "another collection's template ARN",
            "arn:aws:iam::o-a1b2c3d4e5:workload-identity-template/Absent".to_string(),
        ),
        (
            "an ARN of another resource type",
            format!("arn:aws:iam::{}:saml-provider/Absent", account_id()),
        ),
    ];

    let refused_key = principal(&router, "no grant", "unauthorized-template-lister", &[]).await;
    for (case, arn) in &absent {
        let (status, body) = list_tags_signed(&router, Some(&refused_key), arn, None, None).await;
        assert_eq!(
            status, 403,
            "case {case:?}: expected HTTP 403 for {arn:?}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "AccessDenied",
            "case {case:?}: expected the error code AccessDenied, got {body}"
        );
    }

    let allowed_key = principal(
        &router,
        "an Allow on every resource",
        "authorized-template-lister",
        &[("allow-list".to_string(), statement("Allow", ACTION, "*"))],
    )
    .await;
    for (case, arn) in &absent {
        let (status, body) = list_tags_signed(&router, Some(&allowed_key), arn, None, None).await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected HTTP {NO_SUCH_ENTITY_STATUS} for {arn:?}, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );
    }

    // And the same allowed caller reads a template the collection does hold, so the grant is
    // what the two answers above differ by rather than the request.
    let held = tags(&[("team", "payments")]);
    let arn = create_template(&router, "the held template", "HeldByAccount", &held).await;
    let (status, body) = list_tags_signed(&router, Some(&allowed_key), &arn, None, None).await;
    assert_eq!(
        status, 200,
        "expected an allowed caller to read a held template's tags, got {status} with body \
         {body}"
    );
    assert_eq!(
        reported_tags(&body),
        expected_map(&held),
        "expected the persisted tags {:?}, got {body}",
        expected_map(&held)
    );
}
