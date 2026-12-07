// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENVELOPE a base path mapping listing answers an EMPTY page in.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees,
//! not what a handler returns.
//!
//! The RULE under test: the collection member of this listing reports the mapping collection
//! the addressed RECORD holds. A record a mapping has been stored on holds that collection
//! from then on, so its page is reported — as the EMPTY list once the mappings in it are
//! deleted again, with no `position` to carry on at and no page-size echo beside it, which is
//! the body every `position`/`limit` listing of this service answers an empty page with
//! (`crate::emptied_collection_page_member::empty_page_body`) — while a record NOTHING was
//! ever mapped to holds no mapping collection at all and is answered without the member
//! (`crate::emptied_collection_page_member::unmapped_domain_body`), so a client reads "this
//! domain name has never been mapped" off the absent member and "everything mapped to it has
//! been removed" off a list it can count.
//!
//! The rows differ along what the rule generalises over rather than repeating one call: whether
//! the record has ever held a mapping and HOW its page came to hold none (a record nothing was
//! ever mapped to, one a REFUSED create left untouched, one emptied of its only mapping and one
//! emptied of several), which identifier pair addresses the record (a name alone, and a private
//! record's name with its `domainNameId`), the spelling of the mappings that were created and
//! deleted again (a plain base path, one carrying a digit, and the documented `(none)` a request
//! spells by naming none at all), and the page size the read asks for (none, the smallest a page
//! may be, the documented default and the published maximum — "The maximum number of returned
//! results per page. The default value is 25 and the maximum value is 500",
//! `smithy_query(query="doc", shape="GetBasePathMappingsRequest", member="limit")`).
//!
//! Each row carries its own contrast: one mapping created on the very same record, read back
//! through the very same listing, is answered the member carrying it — so what the rows above
//! report is what the store held rather than an answer this listing always makes — and the
//! record then goes on holding its collection once that mapping is deleted again, so every row
//! ends on the empty list.
//!
//! [`Gateway`], `page_items` and `string_member` are this crate's one wire-test harness;
//! `created_domain` is the domain-name suite's spelling of that create, and
//! `created_private_domain`, `created_regional_domain`, `create_mapping`, `deployed_api` and
//! [`DomainRef`] are the private-record suite's — a mapping of either kind of record is
//! created and addressed through the one pair-aware spelling. `deleted` is the
//! emptied-collection suite's.

use serde_json::{json, Value};

use crate::base_path_mapping_private_domain::{
    create_mapping, created_private_domain, created_regional_domain, deployed_api, DomainRef,
};
use crate::emptied_collection_page_member::{deleted, empty_page_body, unmapped_domain_body};
use crate::rest_api_lifecycle::{create_api, page_items, string_member, Gateway};

/// The page sizes each read asks the collection for: none at all, the smallest a page may be,
/// the documented default and the published maximum.
const PAGE_SIZES: [&str; 4] = ["", "limit=1", "limit=25", "limit=500"];

/// The base paths a row maps before emptying the record again, in creation order: a plain one,
/// one carrying a digit, and the documented `(none)` a request spells by naming no `basePath`
/// at all.
const BASE_PATHS: [&str; 3] = ["orders", "v2", "(none)"];

/// An identifier of no stored REST API, in the width this service mints its ids at: what the
/// refused row's create names.
const UNMINTED_ID: &str = "zzzzzzzzzz";

/// How a row's collection came to hold nothing.
#[derive(Debug, Clone, Copy)]
enum Emptied {
    /// Nothing was ever mapped to the record.
    NeverMapped,
    /// That many mappings were created and every one of them deleted again.
    DeletedAll(usize),
    /// A create the service REFUSED left the record untouched.
    RefusedCreate,
}

/// One way a base path mapping listing comes to answer a page holding nothing.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// `true` for a PRIVATE record, which the listing addresses by its name AND its
    /// `domainNameId`; a record addressed by its name alone otherwise.
    private: bool,
    emptied: Emptied,
}

impl Emptied {
    /// Whether the record HOLDS a mapping collection by the time the row is read: a mapping
    /// was stored on it, however many were deleted again. A create the service refused stored
    /// none, so it leaves the record holding no collection, exactly as never calling it does.
    fn holds_the_collection(self) -> bool {
        matches!(self, Emptied::DeletedAll(_))
    }

    /// The whole body the listing answers for a record this row emptied.
    fn expected_body(self) -> Value {
        if self.holds_the_collection() {
            empty_page_body()
        } else {
            unmapped_domain_body()
        }
    }
}

/// The rows this suite drives.
const ROWS: &[Row] = &[
    Row {
        case: "a record nothing was ever mapped to",
        private: false,
        emptied: Emptied::NeverMapped,
    },
    Row {
        case: "a private record, addressed by its id, nothing was ever mapped to",
        private: true,
        emptied: Emptied::NeverMapped,
    },
    Row {
        case: "a record emptied of its only mapping",
        private: false,
        emptied: Emptied::DeletedAll(1),
    },
    Row {
        case: "a record emptied of every mapping it held",
        private: false,
        emptied: Emptied::DeletedAll(BASE_PATHS.len()),
    },
    Row {
        case: "a private record emptied of its only mapping",
        private: true,
        emptied: Emptied::DeletedAll(1),
    },
    Row {
        case: "a record a refused create left untouched",
        private: false,
        emptied: Emptied::RefusedCreate,
    },
];

/// The URI `domain`'s mappings are listed through, with `size` (a `limit=…` query, or nothing)
/// appended: the record is addressed by the identifier pair [`DomainRef::query`] spells, so a
/// private record's id and the page size travel in the one query string.
fn listing(domain: &DomainRef, size: &str) -> String {
    let pair = domain.query();
    let mut uri = format!("/domainnames/{}/basepathmappings{pair}", domain.name);
    if !size.is_empty() {
        uri.push(if pair.is_empty() { '?' } else { '&' });
        uri.push_str(size);
    }
    uri
}

/// The URI the mapping at `base_path` of the record `domain` addresses is deleted through.
fn mapping_uri(domain: &DomainRef, base_path: &str) -> String {
    format!(
        "/domainnames/{}/basepathmappings/{base_path}{}",
        domain.name,
        domain.query()
    )
}

/// `CreateBasePathMapping` of `base_path` on `domain`, for the mapping spellings a row creates:
/// the documented `(none)` is the one a request spells by naming no `basePath` at all.
fn create_body(base_path: &str, api: &str, stage: &str) -> Value {
    if base_path == "(none)" {
        json!({ "restApiId": api, "stage": stage })
    } else {
        json!({ "basePath": base_path, "restApiId": api, "stage": stage })
    }
}

/// Create `body` under `domain`, asserting `expected`, and answer what it reported.
async fn posted(
    gateway: &Gateway,
    domain: &DomainRef,
    body: Value,
    expected: u16,
    case: &str,
) -> Value {
    let answer = create_mapping(gateway, domain, body).await;
    assert_eq!(
        answer.status, expected,
        "case {case}: expected {expected} from CreateBasePathMapping, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// Read `domain`'s mappings at `size`, asserting the modelled 200, and answer the whole body.
async fn listed(gateway: &Gateway, domain: &DomainRef, size: &str, case: &str) -> Value {
    let answer = gateway.call("GET", &listing(domain, size), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from GetBasePathMappings, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// Stand `row` up on a fresh emulator: a custom domain name whose mapping collection holds
/// nothing, the way the row says it came to hold nothing, plus the API and stage a mapping of
/// it points at.
async fn stand_up(gateway: &Gateway, index: usize, row: &Row) -> (DomainRef, String, String) {
    let (api, stage) = deployed_api(gateway, &format!("empty-envelope-api-{index}"), "prod").await;
    let name = format!("empty-envelope-{index}.example.com");
    let domain = if row.private {
        created_private_domain(gateway, &name, row.case).await
    } else {
        created_regional_domain(gateway, &name).await
    };

    match row.emptied {
        Emptied::NeverMapped => {}
        Emptied::DeletedAll(count) => {
            let mut created: Vec<String> = Vec::new();
            for base_path in BASE_PATHS.iter().take(count) {
                let body = posted(
                    gateway,
                    &domain,
                    create_body(base_path, &api, &stage),
                    201,
                    row.case,
                )
                .await;
                created.push(string_member(&body, "basePath", row.case));
            }
            for base_path in &created {
                deleted(gateway, &mapping_uri(&domain, base_path), row.case).await;
            }
        }
        Emptied::RefusedCreate => {
            // A create naming no stored REST API is refused, so the record keeps holding
            // nothing — the state a client reaches by sending a write the service would not
            // serve.
            posted(
                gateway,
                &domain,
                create_body("v1", UNMINTED_ID, &stage),
                400,
                row.case,
            )
            .await;
        }
    }

    (domain, api, stage)
}

#[tokio::test]
async fn an_empty_page_of_a_domain_name_s_mappings_reports_the_collection_the_record_holds() {
    for (index, row) in ROWS.iter().enumerate() {
        // One emulator per row, so what the listing answers is this row's own doing.
        let gateway = Gateway::new();
        let (domain, api, stage) = stand_up(&gateway, index, row).await;
        let expected = row.emptied.expected_body();

        for size in PAGE_SIZES {
            let case = format!("{} read with {size:?}", row.case);
            let body = listed(&gateway, &domain, size, &case).await;
            assert_eq!(
                body.get("item"),
                row.emptied.holds_the_collection().then(|| json!([])).as_ref(),
                "case {case}: expected the page member of {expected:?}, got {body:?}"
            );
            assert!(
                body.get("position").is_none(),
                "case {case}: expected no cursor on an empty page, got {body:?}"
            );
            assert!(
                body.get("limit").is_none(),
                "case {case}: expected no echoed page size on an empty page, got {body:?}"
            );
            assert_eq!(
                body, expected,
                "case {case}: expected {expected:?}, got {body:?}"
            );
        }

        // The CONTRAST: one mapping on the same record, read through the same listing, is
        // answered the member carrying it — so the empty list above is what the store held.
        posted(
            &gateway,
            &domain,
            create_body("held", &api, &stage),
            201,
            row.case,
        )
        .await;
        for size in PAGE_SIZES {
            let case = format!("{} holding one mapping, read with {size:?}", row.case);
            let body = listed(&gateway, &domain, size, &case).await;
            assert!(
                body.get("item").is_some_and(Value::is_array),
                "case {case}: expected the page member present as a list, got {body:?}"
            );
            let paths: Vec<String> = page_items(&body, &case)
                .iter()
                .map(|item| string_member(item, "basePath", &case))
                .collect();
            assert_eq!(
                paths,
                vec!["held".to_string()],
                "case {case}: expected the stored mapping on the page, got {body:?}"
            );
        }

        // A read changes nothing a later caller sees: the mapping is deleted again and the
        // listing reports the collection the record now HOLDS, as the empty list — every row
        // alike, because the record held a mapping by this point whatever it held before.
        deleted(&gateway, &mapping_uri(&domain, "held"), row.case).await;
        let case = format!("{}, emptied again", row.case);
        let emptied = empty_page_body();
        let body = listed(&gateway, &domain, "", &case).await;
        assert_eq!(
            body, emptied,
            "case {case}: expected {emptied:?}, got {body:?}"
        );
    }
}

#[tokio::test]
async fn the_sibling_listings_of_the_same_emulator_still_report_their_empty_page_member() {
    // The envelope is the SERVICE's, not one listing's: on one emulator holding a custom
    // domain name nothing was ever mapped to — whose own listing therefore reports no
    // collection — the listings beside it that hold nothing are read through the same wire,
    // and each answers the page member present and empty, which is what every collection that
    // EXISTS and holds no element answers.
    let gateway = Gateway::new();
    let (api, _root) = create_api(&gateway, "sibling-listings-api").await;
    let domain = created_regional_domain(&gateway, "sibling-listings.example.com").await;

    let mappings = listed(&gateway, &domain, "", "GetBasePathMappings").await;
    let unmapped = unmapped_domain_body();
    assert_eq!(
        mappings, unmapped,
        "case GetBasePathMappings: expected {unmapped:?}, got {mappings:?}"
    );
    let empty = empty_page_body();

    // Rows: a collection of the ACCOUNT, one of an API's children, and a listing the same
    // custom domain name record is itself reported in.
    let rows: Vec<(&str, String)> = vec![
        ("GetApiKeys", "/apikeys".to_string()),
        ("GetVpcLinks", "/vpclinks".to_string()),
        ("GetDeployments", format!("/restapis/{api}/deployments")),
        ("GetAuthorizers", format!("/restapis/{api}/authorizers")),
    ];
    for (case, uri) in &rows {
        let answer = gateway.call("GET", uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body, empty,
            "case {case}: expected {empty:?}, got {:?}",
            answer.body
        );
    }
}
