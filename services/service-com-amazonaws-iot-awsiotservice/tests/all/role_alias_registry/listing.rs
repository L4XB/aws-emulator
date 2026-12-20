// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of `ListRoleAliases`: the paginated reader over the account's
//! role-alias store, driven against the `CreateRoleAlias` / `DescribeRoleAlias` helpers of
//! the parent suite, so a listing is compared with what the single-alias reader reports
//! for the same name.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! `GET /role-aliases` request signed for the `iot` signing name — so what is asserted is
//! what an AWS SDK client would see, not an internal function's return value.
//!
//! The rules under test:
//!
//! * the listing reports ONE PAGE of the records the store holds, each projected as the
//!   `RoleAlias` NAME the record is stored under — `RoleAliases` is a list of that member
//!   and of nothing else (`smithy_query(query="shape",shape="RoleAliases")`) — and an
//!   account holding none is answered an empty list rather than an absent one;
//! * the order is the role alias NAME, ascending when `ascendingOrder` asks for it and
//!   descending otherwise — "Return the list of role aliases in ascending alphabetical
//!   order", with the modelled `default false`
//!   (`smithy_query(query="operation",operation="ListRoleAliases")`);
//! * `pageSize` bounds one page and `nextMarker` resumes the SAME listing exactly where
//!   the page stopped, so walking the marker chain visits every alias once and the last
//!   page carries no marker; a marker this listing did not issue — one of the other
//!   direction, or of another resource's listing — is refused the modelled
//!   `InvalidRequestException` (HTTP 400) and lists nothing;
//! * the listing projects the store as it IS and changes nothing a later caller sees: a
//!   deleted alias is listed no more, and two identical reads answer identically.
//!
//! The tables span what the rules generalise over rather than one recorded request: the
//! forms `ascendingOrder` takes on the wire (absent, false, true), names whose order is
//! not their creation order and where one name is another's prefix, every page size from
//! one to past the number of aliases held plus the modelled maximum, and the number of
//! aliases the store holds from none upward.

use super::*;

use service_com_amazonaws_iot_awsiotservice::state::MAX_LIST_PAGE_SIZE;

/// The role aliases each table below creates, in the order they are created — which is
/// NEITHER the ascending nor the descending name order, so an order that holds by
/// accident is caught. The names span what the ordering generalises over: a name that is
/// another name's prefix, the character classes `RoleAlias` admits (modelled
/// `^[\w=,@-]+$`), upper and lower case, and a leading digit.
const NAMES: [&str; 6] = ["beta", "alpha-2", "Alpha", "gamma=9,x", "alpha", "0_zero"];

/// The role ARN every alias under test points at: the member is modelled `length
/// 20..2048` (`smithy_query(query="operation",operation="CreateRoleAlias")`), and what it
/// points at is beside the point of a listing ordered by name.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:role/device")
}

/// The three forms `ascendingOrder` takes on the wire, and the order each one asks for.
#[derive(Debug, Clone, Copy)]
enum Order {
    /// The member is absent: the modelled `default false`, so descending.
    Absent,
    /// `isAscendingOrder=false`.
    Descending,
    /// `isAscendingOrder=true`.
    Ascending,
}

impl Order {
    fn wire_value(self) -> Option<bool> {
        match self {
            Self::Absent => None,
            Self::Descending => Some(false),
            Self::Ascending => Some(true),
        }
    }

    fn is_ascending(self) -> bool {
        matches!(self, Self::Ascending)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Absent => "no isAscendingOrder",
            Self::Descending => "isAscendingOrder=false",
            Self::Ascending => "isAscendingOrder=true",
        }
    }
}

/// Every form of the order member, which each table below spans.
const ORDERS: [Order; 3] = [Order::Absent, Order::Descending, Order::Ascending];

/// The names `held` must be reported in, in `order`: the name decides the order and
/// `ascendingOrder` its direction.
fn expected_names(held: &[&str], order: Order) -> Vec<String> {
    let mut sorted: Vec<String> = held.iter().map(|name| (*name).to_string()).collect();
    sorted.sort();
    if !order.is_ascending() {
        sorted.reverse();
    }
    sorted
}

impl Emulator {
    /// `ListRoleAliases`: `GET /role-aliases`, with every input member bound as an
    /// `@httpQuery` parameter (`ascendingOrder` under the wire name `isAscendingOrder`).
    async fn list_role_aliases(
        &self,
        order: Order,
        page_size: Option<i32>,
        marker: Option<&str>,
    ) -> Reply {
        let mut query: Vec<String> = Vec::new();
        if let Some(ascending) = order.wire_value() {
            query.push(format!("isAscendingOrder={ascending}"));
        }
        if let Some(page_size) = page_size {
            query.push(format!("pageSize={page_size}"));
        }
        if let Some(marker) = marker {
            query.push(format!("marker={marker}"));
        }
        let path = if query.is_empty() {
            "/role-aliases".to_string()
        } else {
            format!("/role-aliases?{}", query.join("&"))
        };
        self.call("GET", &path, None, REGION).await
    }

    /// `DeleteRoleAlias`, bound to `DELETE /role-aliases/{roleAlias}`.
    async fn delete_role_alias(&self, name: &str) -> Reply {
        self.call("DELETE", &format!("/role-aliases/{name}"), None, REGION)
            .await
    }

    /// The role aliases one listing reports, walked to exhaustion: the names in the order
    /// they were reported, and the length of each page. The deadline is the number of
    /// pages, not a clock: a listing of `held` aliases cannot take more than `held + 1`
    /// pages, so a pager that fails to advance is caught instead of looping.
    async fn walk_role_aliases(
        &self,
        order: Order,
        page_size: Option<i32>,
        held: usize,
    ) -> (Vec<String>, Vec<usize>) {
        let label = order.label();
        let mut names: Vec<String> = Vec::new();
        let mut page_lengths: Vec<usize> = Vec::new();
        let mut marker: Option<String> = None;
        for page_number in 0..=held.saturating_add(1) {
            let page = self
                .list_role_aliases(order, page_size, marker.as_deref())
                .await;
            assert_eq!(
                page.status, 200,
                "case {label:?} pageSize={page_size:?} page {page_number}: the listing must \
                 succeed, got {page:?}"
            );
            let reported = page.listed_names();
            page_lengths.push(reported.len());
            names.extend(reported);
            marker = page.next_marker();
            if marker.is_none() {
                return (names, page_lengths);
            }
        }
        panic!(
            "case {label:?} pageSize={page_size:?}: the listing never ran out of pages over \
             {held} role aliases, reported {names:?}"
        );
    }
}

impl Reply {
    /// The reported `roleAliases` list, or `None` when the body carries no list.
    fn listed(&self) -> Option<&Vec<Value>> {
        self.body.get("roleAliases").and_then(Value::as_array)
    }

    /// The role alias names the page reports, in the order it reports them.
    fn listed_names(&self) -> Vec<String> {
        self.listed()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `nextMarker` the page carries, when it carries one.
    fn next_marker(&self) -> Option<String> {
        self.text("nextMarker")
    }
}

/// Create every role alias of `names`, and prove each one is readable before any listing
/// is asserted on.
async fn create_role_aliases(emulator: &Emulator, names: &[&str]) {
    for name in names {
        let created = emulator
            .create(name, &json!({ "roleArn": role_arn() }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreateRoleAlias must succeed, got {created:?}"
        );
    }
}

#[tokio::test]
async fn list_role_aliases_reports_every_alias_in_name_order() {
    let emulator = Emulator::new();
    create_role_aliases(&emulator, &NAMES).await;

    for order in ORDERS {
        let label = order.label();
        let page = emulator.list_role_aliases(order, None, None).await;
        assert_eq!(
            page.status, 200,
            "case {label:?}: the listing must succeed, got {page:?}"
        );
        assert_eq!(
            page.listed_names(),
            expected_names(&NAMES, order),
            "case {label:?}: expected the role aliases in alphabetical name order, got {page:?}"
        );
        // The store holds fewer aliases than one page admits, so nothing remains.
        assert!(
            page.next_marker().is_none(),
            "case {label:?}: a listing that returned every role alias carries no nextMarker, \
             got {page:?}"
        );
    }
}

#[tokio::test]
async fn an_account_holding_no_role_alias_lists_none_and_no_marker() {
    let emulator = Emulator::new();

    for order in ORDERS {
        let label = order.label();
        let page = emulator.list_role_aliases(order, None, None).await;
        assert_eq!(
            page.status, 200,
            "case {label:?}: listing an empty store must succeed, got {page:?}"
        );
        assert_eq!(
            page.listed_names(),
            Vec::<String>::new(),
            "case {label:?}: an account holding no role alias reports none, got {page:?}"
        );
        assert!(
            page.listed().is_some(),
            "case {label:?}: the empty listing carries a roleAliases list, got {page:?}"
        );
        assert!(
            page.next_marker().is_none(),
            "case {label:?}: nothing remains after an empty page, got {page:?}"
        );
    }
}

#[tokio::test]
async fn every_listed_name_is_a_record_describe_role_alias_reports() {
    let emulator = Emulator::new();
    create_role_aliases(&emulator, &NAMES).await;

    let page = emulator
        .list_role_aliases(Order::Ascending, None, None)
        .await;
    let entries = page
        .listed()
        .unwrap_or_else(|| panic!("the listing must report a roleAliases list, got {page:?}"))
        .clone();
    assert_eq!(
        entries.len(),
        NAMES.len(),
        "expected {} entries, got {page:?}",
        NAMES.len()
    );

    for (name, entry) in page.listed_names().iter().zip(entries.iter()) {
        // `RoleAliases` is a list of the `RoleAlias` member, so an entry is the NAME
        // itself rather than a structure carrying it.
        assert!(
            entry.is_string(),
            "case {name:?}: a listing entry is the role alias name, got {entry:?}"
        );
        let described = emulator.describe(name).await;
        assert_eq!(
            described.status, 200,
            "case {name:?}: every listed role alias reads back, got {described:?}"
        );
        assert_eq!(
            described.member_str("roleAlias"),
            Some(name.as_str()),
            "case {name:?}: expected DescribeRoleAlias to report the listed name, got \
             {described:?}"
        );
        assert_eq!(
            described.member_str("roleAliasArn"),
            Some(expected_arn(REGION, name).as_str()),
            "case {name:?}: expected the role alias's ARN, got {described:?}"
        );
        assert_eq!(
            described.member_str("roleArn"),
            Some(role_arn().as_str()),
            "case {name:?}: expected the role ARN the create named, got {described:?}"
        );
    }

    // A role alias the account does not hold is in no listing, whatever it is named.
    let absent = "never_created_role_alias";
    assert!(
        !page.listed_names().contains(&absent.to_string()),
        "case {absent:?}: a name nothing was created under is listed no more than it is \
         described, got {page:?}"
    );
    let described = emulator.describe(absent).await;
    assert_eq!(
        described.status, 404,
        "case {absent:?}: expected the reader to refuse it, got {described:?}"
    );
}

#[tokio::test]
async fn every_page_size_walks_every_role_alias_exactly_once() {
    let emulator = Emulator::new();
    create_role_aliases(&emulator, &NAMES).await;

    // Every page size from one to past the number of aliases held, plus the modelled
    // maximum `PageSize` (`range 1..250`) and the absent member.
    let page_sizes: Vec<Option<i32>> = vec![
        Some(1),
        Some(2),
        Some(3),
        Some(NAMES.len() as i32),
        Some(NAMES.len() as i32 + 1),
        Some(MAX_LIST_PAGE_SIZE),
        None,
    ];
    for order in ORDERS {
        for page_size in &page_sizes {
            let label = order.label();
            let (names, page_lengths) = emulator
                .walk_role_aliases(order, *page_size, NAMES.len())
                .await;
            assert_eq!(
                names,
                expected_names(&NAMES, order),
                "case {label:?} pageSize={page_size:?}: paging must walk the listing's order \
                 exactly once, got pages of {page_lengths:?}"
            );
            // An absent `pageSize` bounds the page at the listing's own maximum, which is
            // above the number of role aliases an account can hold.
            let bound = page_size.unwrap_or(MAX_LIST_PAGE_SIZE) as usize;
            for (page_number, length) in page_lengths.iter().enumerate() {
                assert!(
                    *length <= bound,
                    "case {label:?} pageSize={page_size:?}: page {page_number} holds {length} \
                     entries, more than the page bound {bound}"
                );
            }
            // Only the last page of a listing may be short: a `nextMarker` is returned
            // while aliases remain, not instead of filling a page.
            for (page_number, length) in page_lengths
                .iter()
                .enumerate()
                .take(page_lengths.len().saturating_sub(1))
            {
                assert_eq!(
                    *length, bound,
                    "case {label:?} pageSize={page_size:?}: page {page_number} is short at \
                     {length} entries while the listing continues"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_marker_this_listing_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    create_role_aliases(&emulator, &NAMES).await;

    // A marker issued by the ASCENDING listing names a position in that listing's order,
    // which means something else in the descending one, so each direction refuses the
    // other's marker.
    let ascending = emulator
        .list_role_aliases(Order::Ascending, Some(1), None)
        .await;
    let ascending_marker = ascending.next_marker().unwrap_or_else(|| {
        panic!("the first page of one leaves a nextMarker, got {ascending:?}")
    });
    let descending = emulator
        .list_role_aliases(Order::Descending, Some(1), None)
        .await;
    let descending_marker = descending.next_marker().unwrap_or_else(|| {
        panic!("the first page of one leaves a nextMarker, got {descending:?}")
    });

    // Every marker below satisfies the modelled `Marker` (`length 0..1024, pattern
    // ^[A-Za-z0-9+/]+={0,2}$`), so each one reaches the handler and is refused for what it
    // NAMES rather than for its shape.
    let cases: Vec<(&str, Order, String)> = vec![
        (
            "an ascending marker on the descending listing",
            Order::Descending,
            ascending_marker.clone(),
        ),
        (
            "an ascending marker on the defaulted listing",
            Order::Absent,
            ascending_marker.clone(),
        ),
        (
            "a descending marker on the ascending listing",
            Order::Ascending,
            descending_marker,
        ),
        ("not hex at all", Order::Ascending, "zzzz".to_string()),
        (
            "hex of nothing this listing issued",
            Order::Ascending,
            "deadbeef".to_string(),
        ),
        (
            "a marker of another resource's listing",
            Order::Ascending,
            hex::encode("authorizers/a\u{1f}0000"),
        ),
    ];
    for (label, order, marker) in cases {
        let refused = emulator
            .list_role_aliases(order, Some(1), Some(&marker))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: expected the marker to be refused 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/"),
            "case {label:?}: expected InvalidRequestException, got {refused:?}"
        );
        assert_eq!(
            refused.text("message").as_deref(),
            Some("Invalid/Malformed marker passed for listRoleAliases"),
            "case {label:?}: expected this family's own sentence for a marker the service \
             never issued, got {refused:?}"
        );
        assert!(
            refused.listed().is_none(),
            "case {label:?}: a refusal carries no roleAliases, got {refused:?}"
        );
    }

    // The refusals wrote nothing: every role alias is still listed, in order.
    let page = emulator
        .list_role_aliases(Order::Ascending, None, None)
        .await;
    assert_eq!(
        page.listed_names(),
        expected_names(&NAMES, Order::Ascending),
        "the refused markers must leave the store untouched, got {page:?}"
    );
}

#[tokio::test]
async fn listing_role_aliases_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    create_role_aliases(&emulator, &NAMES).await;

    // `ListRoleAliases` reports the store; it must not re-time, re-mint or re-order it,
    // so two identical listings are byte-identical.
    for order in ORDERS {
        for page_size in [None, Some(1), Some(2)] {
            let label = order.label();
            let first = emulator.list_role_aliases(order, page_size, None).await;
            let second = emulator.list_role_aliases(order, page_size, None).await;
            assert_eq!(
                first.body, second.body,
                "case {label:?} pageSize={page_size:?}: a listing must not change what the next \
                 one sees, got {first:?} then {second:?}"
            );
        }
    }

    for name in NAMES {
        let read = emulator.describe(name).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: every listed role alias still reads back, got {read:?}"
        );
        assert_eq!(
            read.member_i64("credentialDurationSeconds"),
            Some(i64::from(DEFAULT_CREDENTIAL_DURATION_SECONDS)),
            "case {name:?}: a listing must not move the credential duration, got {read:?}"
        );
        assert_eq!(
            read.member_epoch("creationDate"),
            read.member_epoch("lastModifiedDate"),
            "case {name:?}: a listing must not re-time the role alias, got {read:?}"
        );
    }

    // A record the store no longer holds is listed no more, and the rest keep their order.
    let removed = NAMES[1];
    let deleted = emulator.delete_role_alias(removed).await;
    assert_eq!(
        deleted.status, 200,
        "case {removed:?}: DeleteRoleAlias must succeed, got {deleted:?}"
    );
    let remaining: Vec<&str> = NAMES.iter().copied().filter(|n| *n != removed).collect();
    for order in ORDERS {
        let label = order.label();
        let page = emulator.list_role_aliases(order, None, None).await;
        assert_eq!(
            page.listed_names(),
            expected_names(&remaining, order),
            "case {label:?}: a deleted role alias is listed no more, got {page:?}"
        );
    }
}
