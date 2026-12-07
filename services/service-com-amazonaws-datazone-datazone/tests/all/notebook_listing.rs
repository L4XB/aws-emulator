// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListNotebooks`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router, with only the response body as evidence — and reuses the `Emulator`
//! harness from [`crate::harness`], so nothing here reaches into `crate::state` and a
//! handler answering from a hardcoded value would fail.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. The listing reports one `NotebookSummary` per notebook the named project of the named
//!    domain HOLDS — and no other project's and no other domain's — each member agreeing
//!    with what `GetNotebook` reports for that same notebook.
//! 2. The `status` and `type` filters keep exactly the notebooks carrying the member named,
//!    and compose with each other and with paging.
//! 3. The listing runs in the order `sortBy`/`sortOrder` name: by creation instant unless
//!    `UPDATED_AT` asks for the last-change instant, reversed by `DESCENDING`, and a page
//!    walk visits every notebook exactly once in that order whatever `maxResults` is.
//! 4. A request naming what the store does not hold, a member outside a modelled enum, or a
//!    `nextToken` this service never issued is refused rather than served.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails
// here.
use service_com_amazonaws_datazone_datazone::state::{
    MALFORMED_PAGINATION_TOKEN_MESSAGE, NOTEBOOK_STATUS_ACTIVE,
};

/// The `NotebookStatus` members the model declares (smithy_query shape="NotebookStatus").
const NOTEBOOK_STATUSES: &[&str] = &["ACTIVE", "ARCHIVED", "SYNC_IN_PROGRESS", "SYNC_FAILED"];

/// The `NotebookType` members the model declares (smithy_query shape="NotebookType").
const NOTEBOOK_TYPES: &[&str] = &["DATA", "SQL"];

/// The `SortKey` members the model declares (smithy_query shape="SortKey").
const SORT_KEYS: &[&str] = &["CREATED_AT", "UPDATED_AT"];

/// The `SortOrder` members the model declares (smithy_query shape="SortOrder").
const SORT_ORDERS: &[&str] = &["ASCENDING", "DESCENDING"];

/// The members `NotebookSummary` declares (smithy_query shape="NotebookSummary"), each of
/// which must be the one the notebook's own read reports.
const SUMMARY_MEMBERS: &[&str] = &[
    "id",
    "name",
    "owningProjectId",
    "domainId",
    "status",
    "type",
    "description",
    "createdAt",
    "createdBy",
    "updatedAt",
    "updatedBy",
];

/// Members of the notebook that `NotebookSummary` does NOT declare, so no summary may
/// carry them.
const MEMBERS_NO_SUMMARY_DECLARES: &[&str] = &[
    "cellOrder",
    "metadata",
    "parameters",
    "environmentConfiguration",
    "lockedBy",
    "lockedAt",
    "lockExpiresAt",
    "computeId",
    "error",
    "gitMetadata",
];

/// One notebook the fixture creates: what the create carries and, when the row is one the
/// fixture then updates, the `status` that update moves it to.
struct NotebookRow {
    name: &'static str,
    /// The `NotebookType` the create names, or `None` for a notebook created without one —
    /// the member is optional, so a notebook that carries none is not of any named type.
    notebook_type: Option<&'static str>,
    description: Option<&'static str>,
    /// The `NotebookStatus` an `UpdateNotebook` moves this row to, or `None` to leave it in
    /// the status a create settles it in. An update is also what gives a notebook an
    /// `updatedAt`, so this is what makes the fixture span both kinds of row.
    update_to: Option<&'static str>,
}

/// The notebooks every case here is asserted over.
///
/// The rows span what the rules generalise over: every `NotebookType` member and a notebook
/// carrying none, every `NotebookStatus` member (the three an update reaches as well as the
/// one a create settles in), notebooks with and without a description, and notebooks that
/// have been updated beside ones nothing has touched. They are NOT created in name order,
/// so an ordering assertion cannot pass by accident.
fn notebook_rows() -> Vec<NotebookRow> {
    vec![
        NotebookRow {
            name: "zeta exploration",
            notebook_type: Some("DATA"),
            description: Some("the first notebook created"),
            update_to: None,
        },
        NotebookRow {
            name: "alpha report",
            notebook_type: Some("SQL"),
            description: None,
            update_to: None,
        },
        NotebookRow {
            name: "untyped scratchpad",
            notebook_type: None,
            description: Some("a notebook of no declared type"),
            update_to: None,
        },
        NotebookRow {
            name: "archived data notebook",
            notebook_type: Some("DATA"),
            description: None,
            update_to: Some("ARCHIVED"),
        },
        NotebookRow {
            name: "syncing sql notebook",
            notebook_type: Some("SQL"),
            description: Some("a notebook mid-sync"),
            update_to: Some("SYNC_IN_PROGRESS"),
        },
        NotebookRow {
            name: "failed sync notebook",
            notebook_type: None,
            description: None,
            update_to: Some("SYNC_FAILED"),
        },
        NotebookRow {
            name: "middle notebook",
            notebook_type: Some("DATA"),
            description: None,
            update_to: Some("ACTIVE"),
        },
    ]
}

/// One notebook as it was stored: the id the service minted and the members the filters and
/// the orders are judged on.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stored {
    id: String,
    name: String,
    notebook_type: Option<String>,
    status: String,
    /// Whether an `UpdateNotebook` has touched this notebook, so it carries an `updatedAt`
    /// of its own.
    updated: bool,
}

/// Create every row of [`notebook_rows`] in `project` of `domain`, applying each row's
/// update, and answer what was stored in CREATION order.
async fn create_notebooks(dz: &Emulator, domain: &str, project: &str) -> Vec<Stored> {
    let mut stored = Vec::new();
    for row in notebook_rows() {
        let mut body = json!({ "name": row.name, "owningProjectIdentifier": project });
        let object = body.as_object_mut().expect("a create body is an object");
        if let Some(notebook_type) = row.notebook_type {
            object.insert("type".to_string(), json!(notebook_type));
        }
        if let Some(description) = row.description {
            object.insert("description".to_string(), json!(description));
        }
        let created = dz
            .call("POST", &format!("/v2/domains/{domain}/notebooks"), Some(body))
            .await;
        assert_eq!(
            created.status, 201,
            "creating notebook {:?}: expected 201, got {} {:?}",
            row.name, created.status, created.body
        );
        let id = created.s("id");
        let mut status = created.s("status");
        if let Some(target) = row.update_to {
            let updated = dz
                .call(
                    "PATCH",
                    &format!("/v2/domains/{domain}/notebooks/{id}"),
                    Some(json!({ "status": target })),
                )
                .await;
            assert_eq!(
                (updated.status, updated.s("status").as_str()),
                (200, target),
                "updating notebook {:?} to {target}: got {} {:?}",
                row.name,
                updated.status,
                updated.body
            );
            status = updated.s("status");
        }
        stored.push(Stored {
            id,
            name: row.name.to_string(),
            notebook_type: row.notebook_type.map(str::to_string),
            status,
            updated: row.update_to.is_some(),
        });
    }
    stored
}

/// The notebooks one listing answer reports, in the order it reported them.
fn reported(answer: &Answer) -> Vec<Stored> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| Stored {
            id: member(item, "id").unwrap_or_else(|| "<absent>".to_string()),
            name: member(item, "name").unwrap_or_else(|| "<absent>".to_string()),
            notebook_type: member(item, "type"),
            status: member(item, "status").unwrap_or_else(|| "<absent>".to_string()),
            updated: item.get("updatedAt").is_some(),
        })
        .collect()
}

/// One string member of a reported summary, or `None` when the summary does not carry it.
fn member(item: &Value, name: &str) -> Option<String> {
    item.get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The instant a reported summary says the notebook last became what it is: its `updatedAt`
/// when something has updated it, and its `createdAt` otherwise — which is the instant an
/// `UPDATED_AT` order places it by.
fn last_change_instant(item: &Value) -> f64 {
    item.get("updatedAt")
        .or_else(|| item.get("createdAt"))
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("a summary reports when the notebook was created: {item:?}"))
}

/// The raw `items` array of one listing answer.
fn items(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Percent-encode a query value, so a value carrying a byte outside the unreserved set
/// survives the URI.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// One listing of `project` in `domain`, with `query` appended as further query members.
async fn list(dz: &Emulator, domain: &str, project: &str, query: &str) -> Answer {
    dz.call(
        "GET",
        &format!(
            "/v2/domains/{domain}/notebooks?owningProjectIdentifier={}{query}",
            encode(project)
        ),
        None,
    )
    .await
}

/// One listing that must succeed and fit a single page: the modelled `maxResults` ceiling is
/// 50, which is more than any case here stores.
async fn list_all(dz: &Emulator, domain: &str, project: &str, query: &str) -> Answer {
    let answer = list(dz, domain, project, query).await;
    assert_eq!(
        answer.status, 200,
        "listing {query:?}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.body.get("nextToken").is_none(),
        "listing {query:?}: every notebook fits one page, so no token is owed, got {:?}",
        answer.body
    );
    answer
}

/// Walk every page of one listing query, asserting no page exceeds `page_size`, that a page
/// carrying a token is full, and that the walk terminates; answer the notebooks it visited
/// in order.
async fn page_walk(
    dz: &Emulator,
    domain: &str,
    project: &str,
    query: &str,
    page_size: usize,
    expected_len: usize,
) -> Vec<Stored> {
    let mut seen: Vec<Stored> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut query_members = format!("&maxResults={page_size}{query}");
        if let Some(ref next) = token {
            query_members.push_str(&format!("&nextToken={}", encode(next)));
        }
        let answer = list(dz, domain, project, &query_members).await;
        assert_eq!(
            answer.status, 200,
            "case {query:?}/{page_size}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        let page = reported(&answer);
        assert!(
            page.len() <= page_size,
            "case {query:?}/{page_size}: a page must not exceed maxResults, got {page:?}"
        );
        let next = answer
            .body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert!(
            next.is_none() || page.len() == page_size,
            "case {query:?}/{page_size}: a page carrying a token must be full, got {page:?}"
        );
        seen.extend(page);
        pages += 1;
        assert!(
            pages <= expected_len + 1,
            "case {query:?}/{page_size}: the page walk does not terminate, saw {seen:?}"
        );
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    seen
}

/// RULE 1: the listing reports the notebooks the named project holds, as the modelled
/// summary, and agrees with each notebook's own read.
#[tokio::test]
async fn the_listing_reports_the_notebooks_of_the_named_project_as_the_modelled_summary() {
    let dz = Emulator::new();
    let domain = dz.available_domain("notebook-listing-domain").await;
    let project = dz.project(&domain, "notebook listing").await;
    let sibling = dz.project(&domain, "notebook listing sibling").await;
    let elsewhere = dz.available_domain("notebook-listing-elsewhere").await;
    let elsewhere_project = dz.project(&elsewhere, "notebook listing").await;

    // A project that owns no notebook reports an empty listing, not a refusal.
    for (label, where_domain, where_project) in [
        ("the project under test", &domain, &project),
        ("its sibling project", &domain, &sibling),
        ("a project of another domain", &elsewhere, &elsewhere_project),
    ] {
        assert_eq!(
            reported(&list_all(&dz, where_domain, where_project, "").await),
            Vec::new(),
            "case {label:?}: a project that owns no notebook must report an empty listing"
        );
    }

    let stored = create_notebooks(&dz, &domain, &project).await;
    // The SAME notebooks owned by the sibling project and by a project of another domain:
    // a notebook belongs to ONE project of ONE domain, so no listing may report another's.
    let stored_sibling = create_notebooks(&dz, &domain, &sibling).await;
    let stored_elsewhere = create_notebooks(&dz, &elsewhere, &elsewhere_project).await;

    for (label, where_domain, where_project, expected) in [
        ("the project under test", &domain, &project, &stored),
        ("its sibling project", &domain, &sibling, &stored_sibling),
        (
            "a project of another domain",
            &elsewhere,
            &elsewhere_project,
            &stored_elsewhere,
        ),
    ] {
        assert_eq!(
            &reported(&list_all(&dz, where_domain, where_project, "").await),
            expected,
            "case {label:?}: the listing must report exactly the notebooks that project owns"
        );
    }

    // Each summary is the stored notebook: every member `NotebookSummary` declares is the
    // one `GetNotebook` reports, and no member it does not declare is invented for it.
    for item in items(&list_all(&dz, &domain, &project, "").await) {
        let id = member(&item, "id").unwrap_or_else(|| "<absent>".to_string());
        let read = dz
            .call("GET", &format!("/v2/domains/{domain}/notebooks/{id}"), None)
            .await;
        assert_eq!(
            read.status, 200,
            "notebook {id:?}: expected 200 from GetNotebook, got {} {:?}",
            read.status, read.body
        );
        for name in SUMMARY_MEMBERS {
            assert_eq!(
                item.get(*name),
                read.body.get(*name),
                "notebook {id:?}: the summary's {name} must be the stored one GetNotebook reports, got {:?}",
                item.get(*name)
            );
        }
        assert_eq!(
            (
                member(&item, "domainId").as_deref(),
                member(&item, "owningProjectId").as_deref()
            ),
            (Some(domain.as_str()), Some(project.as_str())),
            "notebook {id:?}: the summary must report its own domain and owning project, got {item:?}"
        );
        for absent in MEMBERS_NO_SUMMARY_DECLARES {
            assert!(
                item.get(*absent).is_none(),
                "notebook {id:?}: NotebookSummary declares no {absent}, got {item:?}"
            );
        }
    }

    // The listing reads the store: a notebook created after it is reported by the next one.
    let extra = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/notebooks"),
            Some(json!({
                "name": "added after the listing",
                "owningProjectIdentifier": project,
            })),
        )
        .await;
    assert_eq!(
        extra.status, 201,
        "creating one more notebook: expected 201, got {} {:?}",
        extra.status, extra.body
    );
    let mut with_extra = stored.clone();
    with_extra.push(Stored {
        id: extra.s("id"),
        name: "added after the listing".to_string(),
        notebook_type: None,
        status: NOTEBOOK_STATUS_ACTIVE.to_string(),
        updated: false,
    });
    assert_eq!(
        reported(&list_all(&dz, &domain, &project, "").await),
        with_extra,
        "a notebook created after a listing must be reported by the next one"
    );
}

/// RULE 2: the `status` and `type` filters keep exactly the notebooks carrying the member
/// named, compose with each other, and compose with paging.
#[tokio::test]
async fn the_status_and_type_filters_keep_the_notebooks_carrying_that_member() {
    let dz = Emulator::new();
    let domain = dz.available_domain("notebook-filter-domain").await;
    let project = dz.project(&domain, "notebook filters").await;
    let stored = create_notebooks(&dz, &domain, &project).await;

    // Every member of each filter's enum, each filter alone and the two together, plus the
    // unfiltered listing: no member of either enum is left untested.
    let mut cases: Vec<(String, Option<&str>, Option<&str>)> =
        vec![("no filter".to_string(), None, None)];
    for status in NOTEBOOK_STATUSES {
        cases.push((format!("status={status}"), Some(status), None));
    }
    for notebook_type in NOTEBOOK_TYPES {
        cases.push((format!("type={notebook_type}"), None, Some(notebook_type)));
    }
    for status in NOTEBOOK_STATUSES {
        for notebook_type in NOTEBOOK_TYPES {
            cases.push((
                format!("status={status} and type={notebook_type}"),
                Some(status),
                Some(notebook_type),
            ));
        }
    }

    for (label, status, notebook_type) in cases {
        let expected: Vec<Stored> = stored
            .iter()
            .filter(|row| status.is_none_or(|named| row.status == named))
            .filter(|row| notebook_type.is_none_or(|named| row.notebook_type.as_deref() == Some(named)))
            .cloned()
            .collect();
        let mut query = String::new();
        if let Some(status) = status {
            query.push_str(&format!("&status={status}"));
        }
        if let Some(notebook_type) = notebook_type {
            query.push_str(&format!("&type={notebook_type}"));
        }

        let answered = reported(&list_all(&dz, &domain, &project, &query).await);
        assert_eq!(
            answered, expected,
            "case {label:?}: the filter must report exactly the notebooks carrying it, got {answered:?}"
        );
        // The same filter, one notebook per page: filtering and paging compose.
        let walked = page_walk(&dz, &domain, &project, &query, 1, expected.len()).await;
        assert_eq!(
            walked, expected,
            "case {label:?}, one notebook per page: the walk must visit the same notebooks, in order"
        );
    }
}

/// RULE 3: the listing runs in the order the sort members name, and a page walk visits every
/// notebook exactly once in that order whatever `maxResults` is.
#[tokio::test]
async fn a_page_walk_visits_every_notebook_exactly_once_in_the_requested_order() {
    let dz = Emulator::new();
    let domain = dz.available_domain("notebook-order-domain").await;
    let project = dz.project(&domain, "notebook order").await;
    let stored = create_notebooks(&dz, &domain, &project).await;
    let descending: Vec<Stored> = stored.iter().rev().cloned().collect();

    // A notebook's id is minted in creation order, so the creation order the fixture
    // recorded IS the CREATED_AT order, and a request naming no `sortBy` is answered in it.
    let created_order: Vec<(&str, &Vec<Stored>)> = vec![
        ("", &stored),
        ("&sortOrder=ASCENDING", &stored),
        ("&sortOrder=DESCENDING", &descending),
        ("&sortBy=CREATED_AT", &stored),
        ("&sortBy=CREATED_AT&sortOrder=ASCENDING", &stored),
        ("&sortBy=CREATED_AT&sortOrder=DESCENDING", &descending),
    ];
    for (query, expected) in &created_order {
        let answered = reported(&list_all(&dz, &domain, &project, query).await);
        assert_eq!(
            &answered,
            *expected,
            "case {query:?}: expected the creation order, got {answered:?}"
        );
    }

    // `UPDATED_AT` orders by the instant each notebook last became what it is — its
    // `updatedAt` where something has updated it and its `createdAt` otherwise — so the
    // assertion is the INVARIANT the order has: every row stands at an instant no earlier
    // than the row before it, nothing is dropped or repeated, and `DESCENDING` is exactly
    // that sequence reversed.
    let ascending = list_all(&dz, &domain, &project, "&sortBy=UPDATED_AT").await;
    let instants: Vec<f64> = items(&ascending).iter().map(last_change_instant).collect();
    for pair in instants.windows(2) {
        assert!(
            pair[0] <= pair[1],
            "case sortBy=UPDATED_AT: expected a non-decreasing sequence of instants, got {instants:?}"
        );
    }
    let by_updated = reported(&ascending);
    let mut sorted_ids: Vec<String> = by_updated.iter().map(|row| row.id.clone()).collect();
    sorted_ids.sort();
    let mut all_ids: Vec<String> = stored.iter().map(|row| row.id.clone()).collect();
    all_ids.sort();
    assert_eq!(
        sorted_ids, all_ids,
        "case sortBy=UPDATED_AT: expected every notebook exactly once, got {by_updated:?}"
    );
    let by_updated_descending =
        reported(&list_all(&dz, &domain, &project, "&sortBy=UPDATED_AT&sortOrder=DESCENDING").await);
    let reversed: Vec<Stored> = by_updated.iter().rev().cloned().collect();
    assert_eq!(
        by_updated_descending, reversed,
        "case sortBy=UPDATED_AT&sortOrder=DESCENDING: expected the ascending order reversed, got {by_updated_descending:?}"
    );

    // Every page size inside the modelled `MaxResults` range (`@range` min 1, max 50 —
    // smithy_query shape="MaxResults"), both published bounds included, walks the very
    // sequence the single-page listing reports, for every order the two sort members span.
    let mut orders: Vec<(String, Vec<Stored>)> = created_order
        .iter()
        .map(|(query, expected)| ((*query).to_string(), (*expected).clone()))
        .collect();
    orders.push(("&sortBy=UPDATED_AT".to_string(), by_updated.clone()));
    orders.push((
        "&sortBy=UPDATED_AT&sortOrder=DESCENDING".to_string(),
        by_updated_descending.clone(),
    ));
    for page_size in [1_usize, 2, 3, stored.len(), 50] {
        for (query, expected) in &orders {
            let seen = page_walk(&dz, &domain, &project, query, page_size, expected.len()).await;
            assert_eq!(
                &seen, expected,
                "case {query:?}/{page_size}: the page walk must visit every notebook exactly once, in order"
            );
        }
    }

    // One past each published `maxResults` bound is refused by the modelled range.
    for out_of_range in ["0", "51"] {
        let answer = list(
            &dz,
            &domain,
            &project,
            &format!("&maxResults={out_of_range}"),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case maxResults={out_of_range}: expected the modelled range to refuse it, got {} {:?}",
            answer.status,
            answer.body
        );
    }
}

/// RULE 4: a request naming what the store does not hold, a member outside a modelled enum,
/// or a token this service never issued is refused rather than served.
#[tokio::test]
async fn a_listing_naming_what_the_store_or_the_model_does_not_hold_is_refused() {
    let dz = Emulator::new();
    let domain = dz.available_domain("notebook-listing-refusals").await;
    let project = dz.project(&domain, "notebook listing refusals").await;
    create_notebooks(&dz, &domain, &project).await;

    // A permission is held ON a domain, so a caller holds none on an identifier this store
    // serves no domain for: authorization decides the listing before any lookup.
    let denied = list(&dz, "dzd_nosuchdomain000", &project, "").await;
    assert_eq!(
        (denied.status, denied.error_code.as_str(), denied.s("message")),
        (
            403,
            "AccessDeniedException",
            "User is not permitted to perform operation: ListNotebooks".to_string()
        ),
        "a listing scoped to a domain nothing created must be denied, got {} {:?}",
        denied.status,
        denied.body
    );

    // Inside a domain it may list, everything else the request can get wrong is invalid
    // input: this operation models no `ResourceNotFoundException` (smithy_query
    // query="operation" operation="ListNotebooks").
    let not_a_project = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/notebooks?owningProjectIdentifier=notaproject"),
            None,
        )
        .await;
    assert_eq!(
        (
            not_a_project.status,
            not_a_project.error_code.as_str(),
            not_a_project.s("message")
        ),
        (
            400,
            "ValidationException",
            "owningProjectIdentifier notaproject does not identify a project".to_string()
        ),
        "a listing naming a project this domain has no record of must be refused, got {} {:?}",
        not_a_project.status,
        not_a_project.body
    );

    let mut cases: Vec<(String, String, Option<String>)> = vec![
        (
            "a token this service never issued".to_string(),
            "&nextToken=notatoken".to_string(),
            Some(MALFORMED_PAGINATION_TOKEN_MESSAGE.to_string()),
        ),
        (
            "a token that is not even hex".to_string(),
            "&nextToken=zzzz".to_string(),
            Some(MALFORMED_PAGINATION_TOKEN_MESSAGE.to_string()),
        ),
    ];
    // One value outside each enum the request carries: every one of them is bound to the
    // query and targets a modelled enum, so the request boundary refuses it naming the
    // member and the member set that enum declares — a set that drifts from the model fails
    // here.
    for (name, values) in [
        ("status", NOTEBOOK_STATUSES),
        ("type", NOTEBOOK_TYPES),
        ("sortBy", SORT_KEYS),
        ("sortOrder", SORT_ORDERS),
    ] {
        cases.push((
            format!("a {name} outside the modelled enum"),
            format!("&{name}=NOT_A_MEMBER"),
            Some(format!(
                "1 validation error detected: Value 'NOT_A_MEMBER' at '{name}' failed to \
                 satisfy constraint: Member must satisfy enum value set: [{}]",
                values.join(", ")
            )),
        ));
    }
    for (label, query, message) in &cases {
        let answer = list(&dz, &domain, &project, query).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
        if let Some(message) = message {
            assert_eq!(
                &answer.s("message"),
                message,
                "case {label:?}: expected the message {message:?}, got {:?}",
                answer.body
            );
        }
    }

    // A domain on its way out holds no notebooks a caller may list: while it is still
    // stored the listing refuses it as input naming no domain, and once the clock has taken
    // it away the identifier names no domain at all, so authorization denies the call.
    let deleted = dz
        .call("DELETE", &format!("/v2/domains/{domain}"), None)
        .await;
    assert_eq!(
        deleted.status, 202,
        "deleting the domain: expected 202, got {} {:?}",
        deleted.status, deleted.body
    );
    let deleting = list(&dz, &domain, &project, "").await;
    assert_eq!(
        (deleting.status, deleting.error_code.as_str()),
        (400, "ValidationException"),
        "a listing in a domain being deleted must be refused, got {} {:?}",
        deleting.status,
        deleting.body
    );
    // Wait for the CONDITION the clock owes — the domain gone — never for a fixed time.
    dz.await_domain_gone(&domain).await;
    let gone = list(&dz, &domain, &project, "").await;
    assert_eq!(
        (gone.status, gone.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a listing in a domain the clock has removed must be denied, got {} {:?}",
        gone.status,
        gone.body
    );
}
