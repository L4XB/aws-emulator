// SPDX-License-Identifier: CC0-1.0

//! The page size `ListProjects` serves a request that names no `maxResults` at.
//!
//! # The rule
//!
//! Where a paginated listing's page-size member documents a DEFAULT, a request that names no
//! page size is served exactly that many rows — not the largest page the member admits — and
//! hands back the cursor the following page resumes at, so a caller that never names a page
//! size still walks the whole listing one documented page at a time. A request that DOES
//! name a page size is served that many rows, up to what the listing holds.
//!
//! `ListProjectsRequest$maxResults` is the member that documents one: "The maximum number of
//! projects to return in one response, from 1 to 100. The default is 20."
//! (`smithy_query(query="doc",shape="ListProjectsRequest",member="maxResults")`), while
//! `ProjectMaxResults` is `@range(1..100)`
//! (`smithy_query(query="operation",operation="ListProjects")`) — the bound, which is NOT the
//! default.
//!
//! # What the table generalises over
//!
//! [`a_listing_pages_at_the_documented_default_when_the_request_names_no_page_size`] holds a
//! store of MORE projects than that default — so the default and the bound are
//! distinguishable — and drives one row per page size a request can carry: none at all, the
//! documented default itself, the smallest page the member admits, a size between the default
//! and the bound, a size that exactly exhausts the store, and the largest page the member
//! admits. Each row asserts how many summaries came back and whether a `nextToken` did.
//!
//! [`the_default_page_and_the_pages_after_it_partition_the_listing`] then walks the listing
//! from the default page, naming no page size on any request, and asserts the walk reports
//! every stored project exactly once, in the order a single full page reports them.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// The URI `ListProjects` is bound to
/// (`smithy_query(query="operation",operation="ListProjects")`).
const PROJECTS_URI: &str = "/projects";

/// The page size a request naming no `maxResults` is served at, as
/// `ListProjectsRequest$maxResults` documents it ("The default is 20").
const DOCUMENTED_DEFAULT: usize = 20;

/// The largest page `ProjectMaxResults`'s own `@range(1..100)` admits.
const PUBLISHED_MAX: usize = 100;

/// How many projects the store holds: more than the documented default, so a page served at
/// the default and a page served at the bound differ, and few enough that the whole listing
/// is one page at the bound.
const STORED: usize = DOCUMENTED_DEFAULT + 3;

/// `GET /projects` with `query` appended (empty for no query at all).
async fn list(emulator: &Emulator, query: &str) -> Reply {
    emulator
        .call("GET", &format!("{PROJECTS_URI}{query}"), None)
        .await
}

/// The summaries a listing reported, in the order it reported them.
fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListProjects must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("projectSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: projectSummaries is @required and admits zero entries, so it is \
                 a present array, got {:?}",
                reply.body
            )
        })
        .clone()
}

/// A store holding [`STORED`] projects of this account and region, each under its own name.
async fn with_projects(emulator: &Emulator) {
    for index in 0..STORED {
        let created = emulator
            .call(
                "POST",
                PROJECTS_URI,
                Some(json!({ "name": format!("paged project {index:02}") })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case setup {index}: CreateProject must answer 200, got {} {:?}",
            created.status, created.body
        );
    }
}

/// One row of the page-size table.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The query the request carries, empty when it names no `maxResults`.
    query: String,
    /// How many summaries the page must carry.
    reported: usize,
}

#[tokio::test]
async fn a_listing_pages_at_the_documented_default_when_the_request_names_no_page_size() {
    let emulator = emulator();
    with_projects(&emulator).await;

    let rows = vec![
        Row {
            case: "no maxResults at all",
            query: String::new(),
            reported: DOCUMENTED_DEFAULT,
        },
        Row {
            case: "maxResults naming the documented default itself",
            query: format!("?maxResults={DOCUMENTED_DEFAULT}"),
            reported: DOCUMENTED_DEFAULT,
        },
        Row {
            case: "the smallest page the member admits",
            query: "?maxResults=1".to_string(),
            reported: 1,
        },
        Row {
            case: "a page size between the default and the bound",
            query: format!("?maxResults={}", DOCUMENTED_DEFAULT + 1),
            reported: DOCUMENTED_DEFAULT + 1,
        },
        Row {
            case: "a page size that exactly exhausts the store",
            query: format!("?maxResults={STORED}"),
            reported: STORED,
        },
        Row {
            case: "the largest page the member admits",
            query: format!("?maxResults={PUBLISHED_MAX}"),
            reported: STORED,
        },
    ];

    for row in &rows {
        let reply = list(&emulator, &row.query).await;
        let reported = summaries(row.case, &reply);
        assert_eq!(
            reported.len(),
            row.reported,
            "case {:?}: expected {} summaries out of the {STORED} stored projects, got {}",
            row.case,
            row.reported,
            reported.len()
        );
        // A page that reported everything the store holds pages no further; one that stopped
        // short of it hands back the cursor the next page resumes at.
        let token = reply.get("nextToken");
        assert_eq!(
            token != Value::Null,
            row.reported < STORED,
            "case {:?}: a page of {} of {STORED} projects {} a nextToken, got {token:?}",
            row.case,
            row.reported,
            if row.reported < STORED {
                "hands back"
            } else {
                "hands back no"
            }
        );
    }
}

#[tokio::test]
async fn the_default_page_and_the_pages_after_it_partition_the_listing() {
    let emulator = emulator();
    with_projects(&emulator).await;

    // The whole listing, read as one page at the published bound: the order every page of it
    // must agree with.
    let whole = summaries(
        "the whole listing",
        &list(&emulator, &format!("?maxResults={PUBLISHED_MAX}")).await,
    );
    assert_eq!(
        whole.len(),
        STORED,
        "case the whole listing: expected {STORED} summaries, got {}",
        whole.len()
    );

    // Walked without ever naming a page size, the default-sized pages partition it: every
    // project once, in that order, and the walk ends.
    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..=STORED {
        let query = match token.as_deref() {
            Some(cursor) => format!("?nextToken={}", label(cursor)),
            None => String::new(),
        };
        let reply = list(&emulator, &query).await;
        let rows = summaries(&format!("page {page}"), &reply);
        assert!(
            rows.len() <= DOCUMENTED_DEFAULT,
            "case page {page}: a page served at the documented default carries at most \
             {DOCUMENTED_DEFAULT} summaries, got {}",
            rows.len()
        );
        walked.extend(rows);
        token = reply.get("nextToken").as_str().map(ToString::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        walked, whole,
        "case the default-paged walk: expected the pages to partition the listing of {STORED} \
         projects, got {} summaries",
        walked.len()
    );
}
