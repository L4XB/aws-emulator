// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the organization's ACCOUNT ROSTER as `ListAccounts` and
//! `DescribeAccount` report it.
//!
//! RULE: both operations answer from the roster of the organization the CALLING account
//! belongs to, and that roster is the organization's management account's to read ("You can
//! only call this operation from the management account or a member account that is a
//! delegated administrator", both operations' own documentation). So the caller's
//! MEMBERSHIP decides what each one answers, exactly as it does for every other
//! organization-scoped read of this service: an account that belongs to NO organization is
//! refused the modelled HTTP 404 `AWSOrganizationsNotInUseException`, an account that
//! belongs to an organization it does NOT manage is refused the modelled HTTP 403
//! `AccessDeniedException`, and the management account is answered from the records the
//! organization holds — every account in it for the listing, and the one account the
//! request names for the read, whose absence from the roster is the modelled HTTP 404
//! `AccountNotFoundException`.
//!
//! Asserted over sets rather than over one call: both operations over every membership
//! topology, each read taken twice (a read must not change what the next caller sees), a
//! table of well-formed account ids the roster does not hold, and the listing walked over
//! every page size from one up to the modelled `MaxResults` bound over a roster of several
//! accounts.
//!
//! The members each record reports are checked against their modelled patterns
//! (`smithy_query(query="shape", shape="Account")`): `Id` `^\d{12}$`, `Arn`
//! `^arn:aws:organizations::\d{12}:account\/o-[a-z0-9]{10,32}\/\d{12}$`, `Email`
//! `^[^\s@]+@[^\s@]+\.[^\s@]+$`, and `Paths` entries
//! `^(o-[a-z0-9]{10,32}\/r-[0-9a-z]{4,32}(\/ou-[0-9a-z]{4,32}-[a-z0-9]{8,32})*(\/\d{12})*)\/$`.
//!
//! The wire harness is `organization_hierarchy_lifecycle`'s, so these assertions are about
//! the same deserialize → handle → serialize walk a client drives.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_organizations_awsorganizationsv20161128::state::{
    AccountRecord, ChildRef, ComAmazonawsOrganizationsAwsorganizationsv20161128State,
    ACCOUNT_JOINED_METHOD_CREATED, ACCOUNT_STATUS_ACTIVE, ARN_REGION, ARN_SERVICE,
    CHILD_TYPE_ACCOUNT, MAX_PAGE_SIZE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_hierarchy_lifecycle::{
    account_id, call, matches_id, member_router, standalone_router, Answer,
};

/// Account ids the roster holds no record of: well formed for `AccountId`'s modelled
/// `^\d{12}$`, so the read is refused for the ACCOUNT it names and not for its input. One
/// of them is a digit away from the caller's own id, because membership is decided by the
/// roster and not by how closely an id resembles one of its accounts.
fn ids_outside_the_roster() -> Vec<(&'static str, String)> {
    let own = account_id();
    let near = format!("{}{}", &own[..own.len() - 1], if own.ends_with('9') { '8' } else { '9' });
    vec![
        ("a plain twelve-digit id", "111122223333".to_string()),
        ("an all-nines id", "999999999999".to_string()),
        ("an id one digit from the caller's own", near),
    ]
}

/// Create the organization this account manages over the wire and answer its id, so the
/// roster below is the one that create established.
async fn create_organization(router: &MultiServiceRouter) -> String {
    let created = call(router, "CreateOrganization", &json!({})).await;
    assert_eq!(
        created.status, 200,
        "case CreateOrganization: expected 200, got {} with {:?}",
        created.status, created.body
    );
    created.body["Organization"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case CreateOrganization: expected an Id, got {:?}", created.body))
        .to_owned()
}

/// The accounts `ListAccounts` reports for `body`, asserted served.
async fn listed_accounts(router: &MultiServiceRouter, body: &Value, case: &str) -> Answer {
    let answer = call(router, "ListAccounts", body).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// Assert `account` is a well-formed `Account` of the organization `organization_id`,
/// member by member against the modelled patterns.
fn assert_account_of(case: &str, account: &Value, organization_id: &str, expected_id: &str) {
    assert_eq!(
        account["Id"].as_str(),
        Some(expected_id),
        "case {case}: expected the account the roster holds, got {account:?}"
    );
    assert_eq!(
        account["Arn"].as_str(),
        Some(
            format!("arn:aws:organizations::{expected_id}:account/{organization_id}/{expected_id}")
                .as_str()
        ),
        "case {case}: expected the account's modelled ARN, got {account:?}"
    );
    let email = account["Email"].as_str().unwrap_or_default();
    assert!(
        email.split('@').count() == 2
            && !email.starts_with('@')
            && email.rsplit('@').next().is_some_and(|domain| {
                domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
            })
            && !email.contains(char::is_whitespace),
        "case {case}: expected an address matching Email's ^[^\\s@]+@[^\\s@]+\\.[^\\s@]+$, \
         got {account:?}"
    );
    assert!(
        account["Name"].as_str().is_some_and(|name| !name.is_empty()),
        "case {case}: expected the account's friendly name, got {account:?}"
    );
    // `Status` and `State` are two spellings of one lifecycle value, so they must agree.
    assert_eq!(
        account["Status"].as_str(),
        Some(ACCOUNT_STATUS_ACTIVE),
        "case {case}: expected an account in the organization to be active, got {account:?}"
    );
    assert_eq!(
        account["State"], account["Status"],
        "case {case}: State and Status report one lifecycle value, got {account:?}"
    );
    assert_eq!(
        account["JoinedMethod"].as_str(),
        Some(ACCOUNT_JOINED_METHOD_CREATED),
        "case {case}: the account the organization was created from joined by creation, \
         got {account:?}"
    );
    assert!(
        account["JoinedTimestamp"].is_number(),
        "case {case}: expected the instant the account joined, got {account:?}"
    );
    let paths = account["Paths"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        paths.len(),
        1,
        "case {case}: the account sits at one place in the hierarchy, got {account:?}"
    );
    let path = paths[0].as_str().unwrap_or_default();
    let segments: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    assert!(
        path.ends_with('/')
            && segments.len() == 3
            && segments[0] == organization_id
            && matches_id(segments[1], "r-", 4, 32)
            && segments[2] == expected_id,
        "case {case}: expected a Path of this organization's root holding this account, \
         got {account:?}"
    );
}

/// The management account of an organization reads its roster back: the listing reports
/// every account the organization holds, the read reports the one it names, and both report
/// identically twice.
#[tokio::test]
async fn the_management_account_reads_the_roster_the_organization_holds() {
    let router = standalone_router();
    let organization_id = create_organization(&router).await;

    for round in 1..=2 {
        let case = format!("ListAccounts, read {round}");
        let answer = listed_accounts(&router, &json!({}), &case).await;
        let accounts = answer.body["Accounts"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            accounts.len(),
            1,
            "case {case}: the organization holds the account it was created from, got \
             {accounts:?}"
        );
        assert_account_of(&case, &accounts[0], &organization_id, account_id());
        assert!(
            answer.body["NextToken"].is_null(),
            "case {case}: a page that holds the whole roster carries no cursor, got {:?}",
            answer.body
        );

        let case = format!("DescribeAccount(own), read {round}");
        let described = call(&router, "DescribeAccount", &json!({ "AccountId": account_id() })).await;
        assert_eq!(
            described.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            described.status, described.body
        );
        assert_account_of(&case, &described.body["Account"], &organization_id, account_id());
        assert_eq!(
            described.body["Account"], accounts[0],
            "case {case}: both reads answer from one roster, got {:?} and {:?}",
            described.body["Account"], accounts[0]
        );
    }
}

/// An id the roster holds no account for is refused the modelled `AccountNotFoundException`,
/// whatever its digits, and the refusal leaves the roster as it was.
#[tokio::test]
async fn an_account_the_roster_does_not_hold_is_refused() {
    let router = standalone_router();
    let organization_id = create_organization(&router).await;

    for (case, outside) in ids_outside_the_roster() {
        for round in 1..=2 {
            let case = format!("DescribeAccount({case}), call {round}");
            let answer = call(&router, "DescribeAccount", &json!({ "AccountId": outside })).await;
            assert_eq!(
                answer.status, 404,
                "case {case}: expected 404, got {} with {:?}",
                answer.status, answer.body
            );
            assert!(
                answer.is("AccountNotFoundException"),
                "case {case}: expected AccountNotFoundException, got {:?} with {:?}",
                answer.error,
                answer.body
            );
        }
    }

    // The account that IS in the roster is still there to read.
    let described = call(&router, "DescribeAccount", &json!({ "AccountId": account_id() })).await;
    assert_eq!(
        described.status, 200,
        "case DescribeAccount(own) after the refusals: expected 200, got {} with {:?}",
        described.status, described.body
    );
    assert_account_of(
        "DescribeAccount(own) after the refusals",
        &described.body["Account"],
        &organization_id,
        account_id(),
    );
}

/// Neither roster read is served to a caller that does not manage the organization, and
/// each topology earns the refusal its own standing calls for: an account in no
/// organization the not-in-use failure, a member of an organization it does not manage the
/// access-denied one.
#[tokio::test]
async fn a_caller_that_does_not_manage_the_organization_is_refused_the_roster() {
    // (the topology, the router over its store, the status and code it earns)
    struct Row {
        topology: &'static str,
        build: fn() -> MultiServiceRouter,
        status: u16,
        code: &'static str,
    }
    let topologies: Vec<Row> = vec![
        Row {
            topology: "an account that belongs to no organization",
            build: standalone_router,
            status: 404,
            code: "AWSOrganizationsNotInUseException",
        },
        Row {
            topology: "a member of an organization another account manages",
            build: member_router,
            status: 403,
            code: "AccessDeniedException",
        },
    ];
    let reads: Vec<(&str, Value)> = vec![
        ("ListAccounts", json!({})),
        ("DescribeAccount", json!({ "AccountId": account_id() })),
    ];

    for Row {
        topology,
        build,
        status,
        code,
    } in topologies
    {
        let router = build();
        for (operation, body) in &reads {
            for round in 1..=2 {
                let case = format!("{operation} for {topology}, call {round}");
                let answer = call(&router, operation, body).await;
                assert_eq!(
                    answer.status, status,
                    "case {case}: expected {status}, got {} with {:?}",
                    answer.status, answer.body
                );
                assert!(
                    answer.is(code),
                    "case {case}: expected {code}, got {:?} with {:?}",
                    answer.error,
                    answer.body
                );
            }
        }
    }
}

/// The listing pages the whole roster exactly once for every page size: each account appears
/// on exactly one page, in the roster's own order, and the walk ends with no cursor.
#[tokio::test]
async fn the_listing_pages_the_whole_roster_exactly_once_for_every_page_size() {
    // More accounts than the smallest page sizes, so a walk takes several pages.
    const MEMBERS: [&str; 4] = [
        "111122223333",
        "222233334444",
        "333344445555",
        "444455556666",
    ];

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = crate::organization_hierarchy_lifecycle::router_over(Arc::clone(&engine));
    let organization_id = create_organization(&router).await;
    let root_id = {
        let roots = call(&router, "ListRoots", &json!({})).await;
        roots.body["Roots"][0]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case ListRoots: expected a root, got {:?}", roots.body))
            .to_owned()
    };

    // The member accounts of the organization, recorded where the control plane records
    // them. This suite uses fixed IDs to test ordering and pagination independently
    // of the request-generated IDs covered by the member_accounts suite.
    {
        let state = engine.state::<ComAmazonawsOrganizationsAwsorganizationsv20161128State>();
        let mut store = state.lock();
        for member in MEMBERS {
            store.accounts.insert(
                member.to_string(),
                AccountRecord {
                    arn: ::engine::emulator_arn(
                        ARN_SERVICE,
                        ARN_REGION,
                        &format!("account/{organization_id}/{member}"),
                    ),
                    id: member.to_string(),
                    email: format!("{member}@example.com"),
                    name: format!("Account {member}"),
                    status: ACCOUNT_STATUS_ACTIVE.to_string(),
                    joined_method: ACCOUNT_JOINED_METHOD_CREATED.to_string(),
                    joined_timestamp: ::aws_smithy_types::DateTime::from(
                        ::std::time::SystemTime::now(),
                    ),
                },
            );
            store.children.entry(root_id.clone()).or_default().push(ChildRef {
                id: member.to_string(),
                child_type: CHILD_TYPE_ACCOUNT.to_string(),
            });
        }
    }

    // The roster in its own order: the ids the store holds, which is what one page size
    // after another has to walk.
    let whole: Vec<String> = listed_accounts(&router, &json!({ "MaxResults": MAX_PAGE_SIZE }), "the whole roster")
        .await
        .body["Accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|account| account["Id"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        whole.len(),
        MEMBERS.len() + 1,
        "case the whole roster: expected the management account and every member, got {whole:?}"
    );

    for page_size in 1..=MAX_PAGE_SIZE {
        let case = format!("MaxResults={page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut cursor: Option<String> = None;
        // One more round than pages are needed, so a walk that never ends is caught.
        for _ in 0..=whole.len() {
            let body = match &cursor {
                Some(token) => json!({ "MaxResults": page_size, "NextToken": token }),
                None => json!({ "MaxResults": page_size }),
            };
            let answer = listed_accounts(&router, &body, &case).await;
            let page = answer.body["Accounts"].as_array().cloned().unwrap_or_default();
            assert!(
                page.len() <= page_size as usize,
                "case {case}: a page must hold at most the size asked for, got {page:?}"
            );
            walked.extend(
                page.iter()
                    .map(|account| account["Id"].as_str().unwrap_or_default().to_owned()),
            );
            cursor = answer.body["NextToken"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        assert!(
            cursor.is_none(),
            "case {case}: the walk must end without a cursor, got {cursor:?}"
        );
        assert_eq!(
            walked, whole,
            "case {case}: the walk must report the whole roster exactly once and in order, \
             got {walked:?}"
        );
    }
}
