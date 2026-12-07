// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ONE cursor-scope contribution the `pillar` /
//! `awsService` / `source` filters make, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The three filters are modelled identically on the check catalog
//! (`ListChecks`), the account-level recommendation listing
//! (`ListRecommendations`) and the organization-level one
//! (`ListOrganizationRecommendations`)
//! (`smithy_query(query="operation",operation="ListChecks,ListRecommendations,ListOrganizationRecommendations",
//! model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`),
//! so the crate states what they contribute to a cursor's scope ONCE, beside
//! the predicate they select rows with. The rule this suite pins, over a TABLE
//! of filter sets rather than one call per operation: **for one classification
//! filter set, every read that models those three filters builds the same scope
//! out of them — the same pairs, under the same member names, in the same
//! order — so a cursor resumes exactly the reads whose classification filter
//! set it was issued under, and no other, identically at all three listings.**
//!
//! Rows differ along which of the three filters is in force, the value it
//! names, the number of filters combined, the ORDER the request carries them in
//! (a scope's order is the crate's, not the request's) and how many entries the
//! set keeps. A second test reads the three pairs' POSITION among the eight
//! filters a recommendation listing models, which is where a scope built in two
//! places could put them differently.
//!
//! Each read's scope is read off the cursor it hands out — a continuation token
//! is opaque, not confidential, so the stand-in the scope travels as is
//! readable there — and compared with the scope the crate's own document of a
//! list and its pairs (`list_scope`) comes to for the pairs the table expects.
//! So a pair entering a scope under another name, or in another position, is
//! caught even where no response would differ. The token's own encoding is
//! pinned in `tests/all/page_token_refusal_sentence.rs` and the injectivity of
//! a scope in `tests/all/cursor_scope_encoding.rs`.
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; the gate ahead of every handler is pinned in
//! `tests/all/support_level_gate.rs`.

use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{
    list_scope, scope_digest, SupportPlan,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::recommendation_loop::{call, emulator_on_plan, error_code, label};

/// How many bytes of authenticator a minted token carries ahead of its cursor
/// (`service_common::page_tokens::AUTHENTICATOR_BYTES`), so the scope behind it
/// can be read without restating the width.
const AUTHENTICATOR_BYTES: usize = ::service_common::page_tokens::AUTHENTICATOR_BYTES;

/// What separates a cursor's scope from the key it points at. Written out here
/// rather than shared with `src/state.rs`: this suite is a caller reading the
/// halves a token it was handed reveals, not a second copy of the encoding.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The three listings that model the shared classification filters, as the
/// operation name, its modelled URI and the name its handler pages the list
/// under (`src/ops/list_checks.rs`, `src/ops/list_recommendations.rs` and
/// `src/ops/list_organization_recommendations.rs`).
const LISTINGS: &[(&str, &str, &str)] = &[
    ("ListChecks", "/v1/checks", "checks"),
    (
        "ListRecommendations",
        "/v1/recommendations",
        "recommendations",
    ),
    (
        "ListOrganizationRecommendations",
        "/v1/organization-recommendations",
        "organizationRecommendations",
    ),
];

/// A mounted emulator on an entitled plan, reporting the seeded store.
fn emulator() -> MultiServiceRouter {
    emulator_on_plan(SupportPlan::Business).0
}

/// One filter set: the query string a read carries it as, and the pairs the
/// shared contribution puts in that read's cursor scope for it — the filters in
/// force, under their modelled member names, in the order the crate states
/// them.
///
/// The member names come from the three operations' models (the `smithy_query`
/// call in this module's docs); the values come from the `SEED` table in
/// `src/state.rs`, and include a `pillar` no seeded entry carries.
struct FilterSet {
    query: &'static str,
    pairs: &'static [(&'static str, &'static str)],
}

/// The filter table, spanning the class: no filter at all, each of the three
/// alone on several values, pairs and the full triple, and one request that
/// names two of them in the reverse order.
const FILTER_SETS: &[FilterSet] = &[
    FilterSet {
        query: "",
        pairs: &[],
    },
    FilterSet {
        query: "?pillar=cost_optimizing",
        pairs: &[("pillar", "cost_optimizing")],
    },
    FilterSet {
        query: "?pillar=fault_tolerance",
        pairs: &[("pillar", "fault_tolerance")],
    },
    FilterSet {
        query: "?pillar=operational_excellence",
        pairs: &[("pillar", "operational_excellence")],
    },
    FilterSet {
        query: "?awsService=ec2",
        pairs: &[("awsService", "ec2")],
    },
    FilterSet {
        query: "?awsService=rds",
        pairs: &[("awsService", "rds")],
    },
    FilterSet {
        query: "?source=ta_check",
        pairs: &[("source", "ta_check")],
    },
    FilterSet {
        query: "?source=rds",
        pairs: &[("source", "rds")],
    },
    FilterSet {
        query: "?pillar=cost_optimizing&source=ta_check",
        pairs: &[("pillar", "cost_optimizing"), ("source", "ta_check")],
    },
    // The same filter set as the row above, named the other way round by the
    // request: a scope's order is the one the crate states, so these two reads
    // are ONE sequence and either's cursor resumes the other.
    FilterSet {
        query: "?source=ta_check&pillar=cost_optimizing",
        pairs: &[("pillar", "cost_optimizing"), ("source", "ta_check")],
    },
    FilterSet {
        query: "?awsService=ec2&source=ta_check",
        pairs: &[("awsService", "ec2"), ("source", "ta_check")],
    },
    FilterSet {
        query: "?pillar=cost_optimizing&awsService=rds&source=rds",
        pairs: &[
            ("pillar", "cost_optimizing"),
            ("awsService", "rds"),
            ("source", "rds"),
        ],
    },
];

/// One read's path with `query` and a page size of one, so a read with more
/// than one matching entry hands back a cursor.
fn truncated(base: &str, query: &str) -> String {
    let separator = if query.is_empty() { '?' } else { '&' };
    format!("{base}{query}{separator}maxResults=1")
}

/// The cursor `path_and_query` hands out, or `None` when the read keeps fewer
/// than two entries and so names no next page. Asserts the read succeeded
/// first.
async fn issued_cursor(
    router: &MultiServiceRouter,
    case: &str,
    path_and_query: &str,
) -> Option<String> {
    let (status, page) = call(router, "GET", path_and_query, None).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from the issuing read, got {status} with {page}"
    );
    page["nextToken"].as_str().map(str::to_string)
}

/// The scope the cursor inside an issued `nextToken` was minted under, as the
/// fixed-width stand-in it travels as: the token is the authenticator followed
/// by that digest, the separator and the key the page ended on.
fn scope_of(case: &str, token: &str) -> String {
    let bytes = aws_smithy_types::base64::decode(token)
        .unwrap_or_else(|_| panic!("case {case}: expected an issued cursor to be base64"));
    assert!(
        bytes.len() > AUTHENTICATOR_BYTES,
        "case {case}: expected a cursor behind an authenticator of {AUTHENTICATOR_BYTES} bytes, \
         got {} bytes",
        bytes.len()
    );
    let cursor = String::from_utf8(bytes[AUTHENTICATOR_BYTES..].to_vec())
        .unwrap_or_else(|_| panic!("case {case}: the cursor behind the authenticator is not text"));
    let (scope, _key) = cursor
        .split_once(CURSOR_SEPARATOR)
        .unwrap_or_else(|| panic!("case {case}: expected a scope and a key, got {cursor:?}"));
    scope.to_string()
}

/// The scope a read of `list` under `pairs` is expected to page under: the
/// crate's own scope document over the pairs in force, as the stand-in a token
/// carries it as.
fn expected_scope<Name: AsRef<str>, Value: AsRef<str>>(
    list: &str,
    pairs: &[(Name, Value)],
) -> String {
    let in_force: Vec<(&str, Option<&str>)> = pairs
        .iter()
        .map(|(name, value)| (name.as_ref(), Some(value.as_ref())))
        .collect();
    scope_digest(&list_scope(list, &in_force))
}

#[tokio::test]
async fn one_classification_filter_set_builds_one_cursor_scope_at_every_listing() {
    let router = emulator();

    // Which filter sets each listing paged under, so the sets every one of the
    // three reached — where the catalog's contribution and the recommendation
    // listings' are checked against the same pairs — can be counted.
    let mut covered: Vec<(&str, usize)> = Vec::new();

    for (operation, base, list) in LISTINGS {
        // Every filter set this listing keeps more than one entry under, and
        // the cursor it handed out for it.
        let mut cursors: Vec<(usize, String)> = Vec::new();
        for (index, set) in FILTER_SETS.iter().enumerate() {
            let case = format!("{operation} under {:?}", set.query);
            let Some(token) = issued_cursor(&router, &case, &truncated(base, set.query)).await
            else {
                continue;
            };
            let scope = scope_of(&case, &token);
            let expected = expected_scope(list, set.pairs);
            assert_eq!(
                scope, expected,
                "case {case}: expected the cursor to page under the scope of {list:?} and \
                 {:?}, got the scope {scope}",
                set.pairs
            );
            covered.push((operation, index));
            cursors.push((index, token));
        }
        assert!(
            !cursors.is_empty(),
            "case {operation}: expected the seeded store to truncate at least one filtered page, \
             got no cursor at all"
        );

        // What the shared scope decides: a cursor resumes every read whose
        // classification filter set equals the issuing read's — however the
        // request spells it — and is refused by every read whose set differs in
        // `pillar`, `awsService` or `source`.
        for (index, token) in &cursors {
            for set in FILTER_SETS {
                let case = format!(
                    "{operation}: a cursor issued under {:?} replayed under {:?}",
                    FILTER_SETS[*index].query, set.query
                );
                let path = format!("{}&nextToken={}", truncated(base, set.query), label(token));
                let (status, body) = call(&router, "GET", &path, None).await;
                if FILTER_SETS[*index].pairs == set.pairs {
                    assert_eq!(
                        status, 200,
                        "case {case}: expected the same filter set to resume the read, got \
                         {status} with {body}"
                    );
                } else {
                    assert_eq!(
                        status, 400,
                        "case {case}: expected a differently filtered read to refuse the cursor, \
                         got {status} with {body}"
                    );
                    assert_eq!(
                        error_code(&body),
                        "ValidationException",
                        "case {case}: expected ValidationException, got {body}"
                    );
                }
            }
        }
    }

    // Every listing is held to the SAME pairs table above, so a filter set all
    // three paged under is where the catalog's contribution and the
    // recommendation listings' are read off one home: the three scopes differ
    // in the list they name and in nothing else.
    let shared: Vec<usize> = (0..FILTER_SETS.len())
        .filter(|index| {
            LISTINGS.iter().all(|(operation, _, _)| {
                covered
                    .iter()
                    .any(|(covered_operation, covered_index)| {
                        covered_operation == operation && covered_index == index
                    })
            })
        })
        .collect();
    assert!(
        !shared.is_empty(),
        "expected at least one filter set every listing pages under, got the coverage \
         {covered:?}"
    );
}

/// A timestamp bound as the scope reports it: the millisecond scale the stored
/// `lastUpdatedAt` is held on.
fn millis_of(timestamp: &str) -> String {
    aws_smithy_types::DateTime::from_str(timestamp, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("a timestamp the model admits: {timestamp:?} ({error})"))
        .to_millis()
        .unwrap_or_else(|error| panic!("a timestamp in milliseconds: {timestamp:?} ({error})"))
        .to_string()
}

/// One read whose scope carries a filter from outside the shared
/// classification block: the read, the list its handler pages, and the whole
/// scope it is expected to build, in order.
struct ScopeCase {
    case: &'static str,
    list: &'static str,
    path: String,
    pairs: Vec<(String, String)>,
}

/// One expected pair, written with owned values so a computed one (a timestamp
/// bound on the scale the predicate compares it on) sits beside a literal.
fn pair(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

#[tokio::test]
async fn the_classification_pairs_keep_their_place_among_a_recommendation_listings_filters() {
    let router = emulator();

    // A recommendation listing models eight filters, of which the three shared
    // ones occupy one block: after `type` and `status`, before
    // `checkIdentifier` and the two `lastUpdatedAt` bounds. Each row names a
    // filter from outside that block on either side of it, and the whole scope
    // the read builds. Values: the `SEED` table in `src/state.rs`, and bounds
    // wide enough to keep every seeded entry.
    let epoch = "1970-01-01T00:00:00Z";
    let far_future = "2100-01-01T00:00:00Z";
    let rows: Vec<ScopeCase> = vec![
        ScopeCase {
            case: "a type and a status ahead of the block",
            list: "recommendations",
            path: "/v1/recommendations?type=priority&status=warning&pillar=cost_optimizing\
                   &maxResults=1"
                .to_string(),
            pairs: vec![
                pair("type", "priority"),
                pair("status", "warning"),
                pair("pillar", "cost_optimizing"),
            ],
        },
        ScopeCase {
            case: "a lower timestamp bound behind the block",
            list: "recommendations",
            path: format!(
                "/v1/recommendations?afterLastUpdatedAt={epoch}&source=ta_check&maxResults=1"
            ),
            pairs: vec![
                pair("source", "ta_check"),
                pair("afterLastUpdatedAt", &millis_of(epoch)),
            ],
        },
        ScopeCase {
            case: "an upper timestamp bound behind the block",
            list: "recommendations",
            path: format!(
                "/v1/recommendations?beforeLastUpdatedAt={far_future}\
                 &pillar=cost_optimizing&maxResults=1"
            ),
            pairs: vec![
                pair("pillar", "cost_optimizing"),
                pair("beforeLastUpdatedAt", &millis_of(far_future)),
            ],
        },
        ScopeCase {
            case: "the organization-level listing, a filter on either side of the block",
            list: "organizationRecommendations",
            path: format!(
                "/v1/organization-recommendations?type=priority&pillar=cost_optimizing\
                 &beforeLastUpdatedAt={far_future}&maxResults=1"
            ),
            pairs: vec![
                pair("type", "priority"),
                pair("pillar", "cost_optimizing"),
                pair("beforeLastUpdatedAt", &millis_of(far_future)),
            ],
        },
    ];

    for row in rows {
        let ScopeCase {
            case,
            list,
            path,
            pairs,
        } = row;
        let Some(token) = issued_cursor(&router, case, &path).await else {
            // Every row is written to keep more than one entry, so a read that
            // names no next page is a defect in the row or in the filters.
            panic!("case {case}: expected the read to truncate and hand back a cursor");
        };
        let scope = scope_of(case, &token);
        let expected = expected_scope(list, &pairs);
        assert_eq!(
            scope, expected,
            "case {case}: expected the cursor to page under the scope of {list:?} and \
             {pairs:?}, got the scope {scope}"
        );
    }
}
