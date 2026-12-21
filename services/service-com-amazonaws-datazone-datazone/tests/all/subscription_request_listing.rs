// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListSubscriptionRequests`: the asks one domain holds, as the
//! listing reports them.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response body as evidence, so a handler that answered from
//! a hardcoded value instead of from the store would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A listing reports exactly the asks every named filter keeps: a request naming no
//!    `status` is answered with the PENDING asks alone, and each of `subscribedListingId`,
//!    the four `owning*` members, `approverProjectId` and `requesterId` narrows the result
//!    further, so two filters keep their intersection.
//! 2. A reported summary IS the stored ask: every member it shares with
//!    `GetSubscriptionRequestDetails` is that reader's own answer, and `metadataFormsSummary`
//!    is the projection of the ask's metadata forms onto their form-type bindings.
//! 3. The listing is one total order by the instant an ask last changed, `sortOrder` walks
//!    it either way, and a page resumes exactly after the ask the page before it ended on.
//! 4. The listing admits exactly the page sizes the model declares, refuses a token it never
//!    issued, denies an identifier this store serves no domain for, and reports an empty page
//!    for a domain holding no ask.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::{attribute_project_to, Answer, Emulator};
use crate::subscription_request_decisions::publish_asset_listing;
use serde_json::{json, Value};
// The messages and enum members as the service states them, so a drift between these and
// what goes on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    not_permitted_message, FIRST_REVISION, MALFORMED_PAGINATION_TOKEN_MESSAGE,
    SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_PENDING,
    SUBSCRIPTION_REQUEST_STATUS_REJECTED,
};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The DataZone user every call here is attributed to, and so the `requesterId` of every ask
/// it makes: the user this emulator authenticates every caller as, read from the service's
/// own constant so a drift between it and the value on the wire fails here.
const CALLER: &str = service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID;

/// The DataZone user the PRODUCING projects are handed to: a `UserProfileId` of the form the
/// model admits (hex groups 8-4-4-4-12, smithy_query shape="UserProfileId") and not the one
/// this emulator authenticates the caller as, so the caller owns no project that published a
/// listing here and every ask made below awaits a decision.
const ANOTHER_OWNER: &str = "b17c5a90-3d4e-4f21-9ab8-0c1d2e3f4a5b";

/// An IAM principal an ask can be made for: a role ARN of this account, which is what
/// `IamPrincipalArn`'s modelled pattern admits.
const CONSUMER_ROLE: &str = "arn:aws:iam::000000000000:role/datazone-consumer";

/// A `UserProfileId`-shaped identifier no principal in this fixture carries, so the
/// `owningUserId` and `requesterId` filters have a value that keeps nothing.
const UNHELD_USER_ID: &str = "4f1a2b3c-1111-2222-3333-444455556666";

/// A `GroupProfileId`-shaped identifier no principal here carries, for the same reason. A
/// group profile is created by `CreateGroupProfile`, which is still a scaffold, so no domain
/// holds one and only the negative direction of `owningGroupId` is reachable.
const UNHELD_GROUP_ID: &str = "5e2b3c4d-9999-8888-7777-666655554444";

/// `MaxResults`'s modelled range for this listing, 1..50 (smithy_query
/// operation="ListSubscriptionRequests").
const MAX_RESULTS_RANGE: std::ops::RangeInclusive<i64> = 1..=50;

/// A GENEROUS deadline for a condition a case polls for, so a loaded host takes longer to
/// pass rather than failing. A wait is for the CONDITION; this only bounds how long it is
/// looked for.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: std::time::Duration = std::time::Duration::from_millis(20);

/// A domain holding two producing projects with a listing each, the principals that ask for
/// access to them, and six asks: four awaiting a decision, one accepted and one rejected.
struct Asks {
    domain: String,
    producer_a: String,
    producer_b: String,
    consumer: String,
    listing_a: String,
    listing_b: String,
    /// The `UserProfileId` of a user profile this domain holds, which one ask was made for.
    user: String,
    /// The consuming PROJECT's ask against producer A's listing.
    project_on_a: String,
    /// An IAM principal's ask against the same listing.
    iam_on_a: String,
    /// The consuming project's ask against producer B's listing.
    project_on_b: String,
    /// That user profile's ask against producer B's listing.
    user_on_b: String,
    /// An ask an accept resolved, so it is the one `ACCEPTED` record.
    accepted: String,
    /// An ask a reject turned down, so it is the one `REJECTED` record.
    rejected: String,
}

impl Asks {
    /// The asks that await a decision, which is what a listing naming no `status` reports.
    fn pending(&self) -> Vec<String> {
        vec![
            self.project_on_a.clone(),
            self.iam_on_a.clone(),
            self.project_on_b.clone(),
            self.user_on_b.clone(),
        ]
    }
}

/// `ListSubscriptionRequests` with the query string `query` (empty for none).
async fn list(dz: &Emulator, domain: &str, query: &str) -> Answer {
    let uri = if query.is_empty() {
        format!("/v2/domains/{domain}/subscription-requests")
    } else {
        format!("/v2/domains/{domain}/subscription-requests?{query}")
    };
    dz.call("GET", &uri, None).await
}

/// The `items` of a listing answer.
fn items(body: &Value) -> Vec<Value> {
    body.get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `id` of every item of a listing answer, in the order they were reported.
fn item_ids(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| member(item, "id"))
        .collect()
}

/// Ids as a SET: the filter rows are about WHICH asks a filter keeps, not about their
/// order, which has its own case.
fn id_set(ids: &[String]) -> BTreeSet<String> {
    ids.iter().cloned().collect()
}

/// A member of a response body as a string, or `"<absent>"` so a message says which member
/// was missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// The `updatedAt` of one reported ask, as the epoch-seconds number `restJson1` puts a
/// timestamp on the wire as.
fn updated_at(item: &Value) -> f64 {
    item.get("updatedAt")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("a reported ask carries updatedAt, got {item:?}"))
}

/// Ask for access to `listing` of `domain` for `principal`, answering the ask's id.
async fn ask(
    dz: &Emulator,
    domain: &str,
    listing: &str,
    principal: Value,
    reason: &str,
    metadata_forms: Option<Value>,
) -> String {
    let mut body = json!({
        "subscribedPrincipals": [principal],
        "subscribedListings": [{ "identifier": listing }],
        "requestReason": reason,
    });
    if let Some(forms) = metadata_forms {
        body["metadataForms"] = forms;
    }
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/subscription-requests"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "asking for access ({reason:?}): expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Take the decision `decision` (`accept` or `reject`) on the ask `request`.
async fn decide(dz: &Emulator, domain: &str, request: &str, decision: &str, body: Option<Value>) {
    let decided = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/subscription-requests/{request}/{decision}"),
            body,
        )
        .await;
    assert_eq!(
        decided.status, 200,
        "{decision} on ask {request}: expected 200, got {} {:?}",
        decided.status, decided.body
    );
}

/// Build the fixture: a settled domain, two producing projects whose listings belong to
/// somebody else, a consuming project, a user profile, and the six asks above.
async fn asks(dz: &Emulator, engine: &Arc<engine::InMemoryEngine>, name: &str) -> Asks {
    let domain = dz.available_domain(name).await;
    let producer_a = dz.project(&domain, "producer-a").await;
    let producer_b = dz.project(&domain, "producer-b").await;
    let consumer = dz.project(&domain, "consumer").await;
    let (_, listing_a) = publish_asset_listing(dz, &domain, &producer_a, "ListedTypeA").await;
    let (_, listing_b) = publish_asset_listing(dz, &domain, &producer_b, "ListedTypeB").await;
    attribute_project_to(engine, &domain, &producer_a, ANOTHER_OWNER);
    attribute_project_to(engine, &domain, &producer_b, ANOTHER_OWNER);

    let profile = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({ "userIdentifier": "listing.consumer", "userType": "IAM_USER" })),
        )
        .await;
    assert_eq!(
        profile.status, 201,
        "creating the consuming user profile: expected 201, got {} {:?}",
        profile.status, profile.body
    );
    let user = profile.s("id");

    let as_project = json!({ "project": { "identifier": consumer } });
    // The ask that carries metadata forms: one bound to a type AND a revision, one bound to
    // a type alone, and one bound to no type at all.
    let project_on_a = ask(
        dz,
        &domain,
        &listing_a,
        as_project.clone(),
        "the project on A",
        Some(json!([
            {
                "formName": "Justification",
                "typeIdentifier": "amazon.datazone.JustificationFormType",
                "typeRevision": "3",
                "content": "{\"ticket\":\"DZ-42\"}",
            },
            { "formName": "ReviewNote", "typeIdentifier": "CustomNoteFormType" },
            { "formName": "Untyped", "content": "no type at all" },
        ])),
    )
    .await;
    let iam_on_a = ask(
        dz,
        &domain,
        &listing_a,
        json!({ "iam": { "identifier": CONSUMER_ROLE } }),
        "the role on A",
        None,
    )
    .await;
    let project_on_b = ask(
        dz,
        &domain,
        &listing_b,
        as_project.clone(),
        "the project on B",
        None,
    )
    .await;
    let user_on_b = ask(
        dz,
        &domain,
        &listing_b,
        json!({ "user": { "identifier": user } }),
        "the user on B",
        None,
    )
    .await;
    let accepted = ask(
        dz,
        &domain,
        &listing_a,
        as_project.clone(),
        "the ask that is accepted",
        None,
    )
    .await;
    decide(dz, &domain, &accepted, "accept", None).await;
    let rejected = ask(
        dz,
        &domain,
        &listing_b,
        as_project,
        "the ask that is turned down",
        None,
    )
    .await;
    decide(
        dz,
        &domain,
        &rejected,
        "reject",
        Some(json!({ "decisionComment": "another quarter" })),
    )
    .await;

    Asks {
        domain,
        producer_a,
        producer_b,
        consumer,
        listing_a,
        listing_b,
        user,
        project_on_a,
        iam_on_a,
        project_on_b,
        user_on_b,
        accepted,
        rejected,
    }
}

#[tokio::test]
async fn a_listing_reports_the_asks_every_named_filter_keeps() {
    let (dz, engine) = Emulator::with_engine();
    let held = asks(&dz, &engine, "ask-listing-filters").await;
    let pending = held.pending();

    // The rows differ along which filter the request names, which arm of the principal
    // union it addresses, which status it asks for, whether it names one filter or two at
    // once, and whether what it names resolves to an ask at all.
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "no filter at all, so the default status",
            String::new(),
            pending.clone(),
        ),
        (
            "the status a created ask carries",
            format!("status={SUBSCRIPTION_REQUEST_STATUS_PENDING}"),
            pending.clone(),
        ),
        (
            "the status an accept leaves",
            format!("status={SUBSCRIPTION_REQUEST_STATUS_ACCEPTED}"),
            vec![held.accepted.clone()],
        ),
        (
            "the status a reject leaves",
            format!("status={SUBSCRIPTION_REQUEST_STATUS_REJECTED}"),
            vec![held.rejected.clone()],
        ),
        (
            "the listing two pending asks are against",
            format!("subscribedListingId={}", held.listing_a),
            vec![held.project_on_a.clone(), held.iam_on_a.clone()],
        ),
        (
            "the other producer's listing",
            format!("subscribedListingId={}", held.listing_b),
            vec![held.project_on_b.clone(), held.user_on_b.clone()],
        ),
        (
            "a listing id no ask is against",
            "subscribedListingId=no-such-listing".to_string(),
            Vec::new(),
        ),
        (
            "the project two pending asks were made for",
            format!("owningProjectId={}", held.consumer),
            vec![held.project_on_a.clone(), held.project_on_b.clone()],
        ),
        (
            "a project no ask was made for",
            format!("owningProjectId={}", held.producer_a),
            Vec::new(),
        ),
        (
            "the IAM principal one ask was made for",
            format!("owningIamPrincipalArn={}", urlencode(CONSUMER_ROLE)),
            vec![held.iam_on_a.clone()],
        ),
        (
            "the user profile one ask was made for",
            format!("owningUserId={}", urlencode(&held.user)),
            vec![held.user_on_b.clone()],
        ),
        (
            "a user profile arm no ask names",
            format!("owningUserId={UNHELD_USER_ID}"),
            Vec::new(),
        ),
        (
            "a group profile arm no ask names",
            format!("owningGroupId={UNHELD_GROUP_ID}"),
            Vec::new(),
        ),
        (
            "the project that published the listing two pending asks are against",
            format!("approverProjectId={}", held.producer_a),
            vec![held.project_on_a.clone(), held.iam_on_a.clone()],
        ),
        (
            "the project that published the other listing",
            format!("approverProjectId={}", held.producer_b),
            vec![held.project_on_b.clone(), held.user_on_b.clone()],
        ),
        (
            "a project that published nothing asked about",
            format!("approverProjectId={}", held.consumer),
            Vec::new(),
        ),
        (
            "the user that submitted every ask",
            format!("requesterId={CALLER}"),
            pending.clone(),
        ),
        (
            "a user that submitted none of them",
            format!("requesterId={UNHELD_USER_ID}"),
            Vec::new(),
        ),
        (
            "two filters at once, which keeps their intersection",
            format!(
                "owningProjectId={}&subscribedListingId={}",
                held.consumer, held.listing_a
            ),
            vec![held.project_on_a.clone()],
        ),
        (
            "two filters at once whose intersection is empty",
            format!(
                "owningProjectId={}&subscribedListingId={}",
                held.producer_a, held.listing_a
            ),
            Vec::new(),
        ),
        (
            "a status and an approver at once",
            format!(
                "status={SUBSCRIPTION_REQUEST_STATUS_ACCEPTED}&approverProjectId={}",
                held.producer_a
            ),
            vec![held.accepted.clone()],
        ),
        (
            "a status the asks it would keep do not carry",
            format!(
                "status={SUBSCRIPTION_REQUEST_STATUS_ACCEPTED}&subscribedListingId={}",
                held.listing_b
            ),
            Vec::new(),
        ),
    ];

    for (label, query, expected) in rows {
        let listed = list(&dz, &held.domain, &query).await;
        assert_eq!(
            listed.status, 200,
            "case {label:?}: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            id_set(&item_ids(&listed.body)),
            id_set(&expected),
            "case {label:?}: expected {expected:?}, got {:?}",
            listed.body
        );
        assert_eq!(
            listed.body.get("nextToken"),
            None,
            "case {label:?}: one page holds every kept ask, got {:?}",
            listed.body
        );
    }
}

/// Every member a reported summary carries is the stored ask's own, as the reader that
/// wrote none of it answers for the same ask.
#[tokio::test]
async fn a_reported_summary_is_the_stored_ask() {
    let (dz, engine) = Emulator::with_engine();
    let held = asks(&dz, &engine, "ask-listing-members").await;

    /// The members `SubscriptionRequestSummary` and `GetSubscriptionRequestDetailsOutput`
    /// both declare (smithy_query shape="SubscriptionRequestSummary",
    /// operation="GetSubscriptionRequestDetails"): all of them but the metadata forms,
    /// which the summary reports as its own projection.
    const SHARED_MEMBERS: &[&str] = &[
        "id",
        "createdBy",
        "updatedBy",
        "domainId",
        "status",
        "createdAt",
        "updatedAt",
        "requestReason",
        "subscribedPrincipals",
        "subscribedListings",
        "reviewerId",
        "decisionComment",
        "existingSubscriptionId",
        "defaultSubscribedLocation",
    ];

    // The rows differ along the status the ask carries, whether a decision was taken on it
    // and carried a comment, which principal arm it was made for, and whether it carries
    // metadata forms — and, where it does, whether each form names a type, a revision or
    // neither.
    let rows: Vec<(&str, String, &str, Option<Value>)> = vec![
        (
            "a pending ask carrying three metadata forms",
            held.project_on_a.clone(),
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
            // A form bound to a type reports that binding; the one bound to a type alone
            // is bound to that type's first revision, and the one naming no type has no
            // binding to summarise at all.
            Some(json!([
                {
                    "formName": "Justification",
                    "typeName": "amazon.datazone.JustificationFormType",
                    "typeRevision": "3",
                },
                {
                    "formName": "ReviewNote",
                    "typeName": "CustomNoteFormType",
                    "typeRevision": FIRST_REVISION,
                },
            ])),
        ),
        (
            "a pending ask made for an IAM principal, carrying no form",
            held.iam_on_a.clone(),
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
            None,
        ),
        (
            "a pending ask made for a user profile",
            held.user_on_b.clone(),
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
            None,
        ),
        (
            "the ask an accept resolved",
            held.accepted.clone(),
            SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            None,
        ),
        (
            "the ask a reject turned down, with the comment it carried",
            held.rejected.clone(),
            SUBSCRIPTION_REQUEST_STATUS_REJECTED,
            None,
        ),
    ];

    for (label, id, status, expect_forms) in rows {
        let listed = list(&dz, &held.domain, &format!("status={status}")).await;
        assert_eq!(
            listed.status, 200,
            "case {label:?}: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        let item = items(&listed.body)
            .into_iter()
            .find(|item| member(item, "id") == id)
            .unwrap_or_else(|| {
                panic!(
                    "case {label:?}: the listing reports {id}, got {:?}",
                    listed.body
                )
            });

        let detail = dz
            .call(
                "GET",
                &format!("/v2/domains/{}/subscription-requests/{id}", held.domain),
                None,
            )
            .await;
        assert_eq!(
            detail.status, 200,
            "case {label:?}: reading ask {id}: expected 200, got {} {:?}",
            detail.status, detail.body
        );
        for name in SHARED_MEMBERS {
            assert_eq!(
                item.get(name),
                detail.body.get(name),
                "case {label:?}: the summary's {name} is the stored ask's, got {:?} against \
                 {:?}",
                item.get(name),
                detail.body.get(name)
            );
        }
        assert_eq!(
            item.get("metadataFormsSummary").cloned(),
            expect_forms,
            "case {label:?}: expected the metadata form summary {expect_forms:?}, got {:?}",
            item.get("metadataFormsSummary")
        );
        assert_eq!(
            item.get("metadataForms"),
            None,
            "case {label:?}: a summary reports the form BINDINGS, not the forms, got {item:?}"
        );
    }
}

/// `UpdateSubscriptionRequest` on `request` until the ask it answers carries an `updatedAt`
/// strictly later than `floor`.
///
/// Waits for the CONDITION the clock owes rather than for a fixed time: an ask revised in
/// the same millisecond as the asks before it shares their instant, and the revision is a
/// replacement of the reason alone, so asking again is what moves it on. Bounded by a
/// generous deadline, never by how fast the host runs.
async fn revise_until_after(dz: &Emulator, domain: &str, request: &str, floor: f64) -> f64 {
    let started = std::time::Instant::now();
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        let revised = dz
            .call(
                "PATCH",
                &format!("/v2/domains/{domain}/subscription-requests/{request}"),
                Some(json!({ "requestReason": format!("revised {attempt} times") })),
            )
            .await;
        assert_eq!(
            revised.status, 200,
            "revising ask {request}: expected 200, got {} {:?}",
            revised.status, revised.body
        );
        let moved = updated_at(&revised.body);
        if moved > floor {
            return moved;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "ask {request} never moved past {floor}: last answer {:?}",
            revised.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Walk every page of the listing `query` at the page size `page_size`, answering the ids in
/// the order they were reported.
async fn walked(dz: &Emulator, domain: &str, query: &str, page_size: usize) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = format!("maxResults={page_size}");
        if !query.is_empty() {
            request = format!("{query}&{request}");
        }
        if let Some(next) = &token {
            request = format!("{request}&nextToken={}", urlencode(next));
        }
        let page = list(dz, domain, &request).await;
        assert_eq!(
            page.status, 200,
            "paging at {page_size}: expected 200, got {} {:?}",
            page.status, page.body
        );
        let ids = item_ids(&page.body);
        assert!(
            ids.len() <= page_size,
            "paging at {page_size}: a page holds at most that many asks, got {ids:?}"
        );
        seen.extend(ids);
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => return seen,
        }
        assert!(
            seen.len() <= 64,
            "paging at {page_size}: the walk terminates, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_pages_over_one_order_by_the_instant_an_ask_last_changed() {
    let (dz, engine) = Emulator::with_engine();
    let held = asks(&dz, &engine, "ask-listing-order").await;

    let ascending = list(&dz, &held.domain, "sortOrder=ASCENDING").await;
    assert_eq!(
        ascending.status, 200,
        "listing in ascending order: expected 200, got {} {:?}",
        ascending.status, ascending.body
    );
    let ordered = items(&ascending.body);
    assert_eq!(
        id_set(&item_ids(&ascending.body)),
        id_set(&held.pending()),
        "the order holds every pending ask, got {:?}",
        ascending.body
    );
    for pair in ordered.windows(2) {
        let (earlier, later) = (&pair[0], &pair[1]);
        assert!(
            (updated_at(earlier), member(earlier, "id"))
                <= (updated_at(later), member(later, "id")),
            "case {:?}: the order runs by the instant an ask last changed, got {:?} before {:?}",
            "ascending",
            earlier,
            later
        );
    }

    let descending = list(&dz, &held.domain, "sortOrder=DESCENDING").await;
    let mut reversed = item_ids(&ascending.body);
    reversed.reverse();
    assert_eq!(
        item_ids(&descending.body),
        reversed,
        "DESCENDING walks the same sequence backwards, got {:?}",
        descending.body
    );

    // The field is not the caller's to pick: `sortBy` is `@deprecated` with "Results are
    // always sorted by updatedAt" (smithy_query operation="ListSubscriptionRequests"), so
    // every member of `SortKey` answers the one order and only `sortOrder` turns it round.
    let sorted: Vec<(&str, &str, Vec<String>)> = vec![
        ("no sort key at all", "", item_ids(&ascending.body)),
        (
            "the sort key naming the instant of creation",
            "sortBy=CREATED_AT",
            item_ids(&ascending.body),
        ),
        (
            "the sort key naming the instant of the last change",
            "sortBy=UPDATED_AT",
            item_ids(&ascending.body),
        ),
        (
            "a sort key with the descending order named beside it",
            "sortBy=CREATED_AT&sortOrder=DESCENDING",
            reversed.clone(),
        ),
    ];
    for (label, query, expected) in sorted {
        let listed = list(&dz, &held.domain, query).await;
        assert_eq!(
            listed.status, 200,
            "case {label:?}: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            item_ids(&listed.body),
            expected,
            "case {label:?}: expected {expected:?}, got {:?}",
            listed.body
        );
    }

    // A REVISED ask is the one that last changed, so the order it is reported in follows
    // its new instant rather than when it was created.
    let newest = ordered
        .iter()
        .map(updated_at)
        .fold(f64::NEG_INFINITY, f64::max);
    let first = member(&ordered[0], "id");
    revise_until_after(&dz, &held.domain, &first, newest).await;
    let after = list(&dz, &held.domain, "").await;
    assert_eq!(
        item_ids(&after.body).last().map(String::as_str),
        Some(first.as_str()),
        "the revised ask is reported last, got {:?}",
        after.body
    );
    let after_descending = list(&dz, &held.domain, "sortOrder=DESCENDING").await;
    assert_eq!(
        item_ids(&after_descending.body).first().map(String::as_str),
        Some(first.as_str()),
        "and first when the order is walked backwards, got {:?}",
        after_descending.body
    );

    // The rows differ along the page size against the number of asks the listing keeps: one
    // at a time, two at a time, exactly as many as there are, and more than there are.
    let whole = item_ids(&after.body);
    for page_size in 1..=(whole.len() + 1) {
        assert_eq!(
            walked(&dz, &held.domain, "", page_size).await,
            whole,
            "case {page_size:?}: paging reports the one order exactly once over, got the \
             whole order {whole:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_admits_the_modelled_page_sizes_and_refuses_what_it_cannot_serve() {
    let dz = Emulator::new();
    let domain = dz.available_domain("ask-listing-bounds").await;

    let empty = list(&dz, &domain, "").await;
    assert_eq!(
        empty.status, 200,
        "a domain holding no ask: expected 200, got {} {:?}",
        empty.status, empty.body
    );
    assert_eq!(
        item_ids(&empty.body),
        Vec::<String>::new(),
        "a domain holding no ask reports an empty page, got {:?}",
        empty.body
    );
    assert_eq!(
        empty.body.get("nextToken"),
        None,
        "an empty page resumes nothing, got {:?}",
        empty.body
    );

    // Each published bound of `maxResults` and one past it, plus a token this service never
    // issued and an identifier this store serves no domain for.
    let rows: Vec<(&str, String, u16, &str)> = vec![
        (
            "the smallest page the model admits",
            format!("maxResults={}", MAX_RESULTS_RANGE.start()),
            200,
            "",
        ),
        (
            "the largest page the model admits",
            format!("maxResults={}", MAX_RESULTS_RANGE.end()),
            200,
            "",
        ),
        (
            "one page smaller than the model admits",
            format!("maxResults={}", MAX_RESULTS_RANGE.start() - 1),
            400,
            "ValidationException",
        ),
        (
            "one page larger than the model admits",
            format!("maxResults={}", MAX_RESULTS_RANGE.end() + 1),
            400,
            "ValidationException",
        ),
        (
            "a status no member of the modelled enum names",
            "status=WITHDRAWN".to_string(),
            400,
            "ValidationException",
        ),
        (
            "a token this service never issued",
            "nextToken=not-a-token-this-service-issued".to_string(),
            400,
            "ValidationException",
        ),
    ];

    for (label, query, status, code) in rows {
        let answer = list(&dz, &domain, &query).await;
        assert_eq!(
            answer.status, status,
            "case {label:?}: expected {status}, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {label:?}: expected the error code {code:?}, got {:?}",
            answer.error_code
        );
    }

    let malformed = list(&dz, &domain, "nextToken=not-a-token-this-service-issued").await;
    assert_eq!(
        malformed.s("message"),
        MALFORMED_PAGINATION_TOKEN_MESSAGE,
        "a token this service never issued is refused in the service's own wording, got {:?}",
        malformed.body
    );

    let unserved = list(&dz, "dzd-no-such-domain", "").await;
    assert_eq!(
        (unserved.status, unserved.error_code.as_str()),
        (403, "AccessDeniedException"),
        "an identifier this store serves no domain for is denied, got {} {:?}",
        unserved.status,
        unserved.body
    );
    assert_eq!(
        unserved.s("message"),
        not_permitted_message("ListSubscriptionRequests"),
        "the denial is the one wording every domain-scoped operation answers, got {:?}",
        unserved.body
    );
}
