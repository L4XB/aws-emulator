// SPDX-License-Identifier: CC0-1.0

//! RULE: the ceiling a list-shaped member of a request is held to is measured on
//! the number of entries THAT REQUEST NAMES, before any work is derived from the
//! list — never on the smaller set the entries collapse to once the ones an earlier
//! entry already names are dropped.
//!
//! So a request naming more entries than the ceiling is refused whatever its
//! entries' identities are, and one naming at most the ceiling is accepted and
//! stores the set its entries collapse to. Every write path of a bounded list of
//! this service follows it: `CreateMonitor`'s two resource lists and
//! `UpdateMonitor`'s four against `state::MAX_MONITOR_RESOURCES`, `CreateScope`'s
//! `targets` and `UpdateScope`'s two lists against `state::MAX_SCOPE_TARGETS`.
//!
//! The table below drives that rule through an operation of each of those four,
//! over rows differing along what it generalises over: which record is written,
//! which member is over the ceiling, how far past it the request reaches, and how
//! many DISTINCT identities its entries carry (from one repeated entry to a list
//! whose duplicates collapse to exactly the ceiling). Each row asserts the class,
//! the member named and the length measured — the length the request named, not the
//! deduped one — and the suite ends by reading every record back: a refused call
//! writes nothing, and an accepted one stores the deduped set.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares.

use serde_json::{json, Value};
use service_com_amazonaws_networkflowmonitor_networkflowmonitor::state::{
    too_many_resources, too_many_targets, MAX_MONITOR_RESOURCES, MAX_SCOPE_TARGETS,
};

use crate::harness::{count_of, extra_region, targets, Emulator, REGION};

/// `total` monitor resource entries of one type whose identifiers cycle over
/// `distinct` values, so the list names `total` entries that collapse to `distinct`
/// identities ((`type`, `identifier`) is an entry's identity). `distinct` is never
/// zero when `total` is not, so every entry carries an identifier.
fn repeated_resources(resource_type: &str, prefix: &str, distinct: usize, total: usize) -> Value {
    assert!(
        distinct > 0 && distinct <= total,
        "case the fixture: {distinct} distinct identities cannot fill {total} entries"
    );
    Value::Array(
        (0..total)
            .map(|index| {
                json!({
                    "type": resource_type,
                    "identifier": format!("{prefix}-{}", index % distinct),
                })
            })
            .collect(),
    )
}

/// The scope counterpart: `total` targets in `region` whose account ids cycle over
/// `distinct` values, numbered from `first` so two lists of one test name disjoint
/// accounts. A target's identity is its (Region, target type, account), so these
/// `total` entries collapse to `distinct` of them.
fn repeated_targets(distinct: usize, total: usize, first: usize, region: &str) -> Value {
    assert!(
        distinct > 0 && distinct <= total,
        "case the fixture: {distinct} distinct accounts cannot fill {total} targets"
    );
    let accounts: Vec<String> = (0..total)
        .map(|index| format!("{:012}", 100_000_000_000u64 + (first + index % distinct) as u64))
        .collect();
    let pairs: Vec<(&str, &str)> = accounts
        .iter()
        .map(|account| (account.as_str(), region))
        .collect();
    targets(&pairs)
}

/// The call one row makes, as the operation it is and the request it carries.
enum Request {
    /// `POST /monitors`, with the `monitorName` the row names.
    CreateMonitor(Value),
    /// `PATCH /monitors/{monitorName}`.
    UpdateMonitor(String, Value),
    /// `POST /scopes`, signed for the Region named.
    CreateScope(String, Value),
    /// `PATCH /scopes/{scopeId}`.
    UpdateScope(String, Value),
}

/// One row: the request, the member its refusal must name and the length that
/// refusal must report for it — the length the REQUEST named.
struct Row {
    case: &'static str,
    request: Request,
    member: &'static str,
    length: usize,
    /// The family's own renderer for "this many is more than one record holds".
    reason: fn(usize) -> String,
}

#[tokio::test]
async fn a_list_past_the_ceiling_is_refused_on_the_length_the_request_names() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // The monitor every update row addresses, created well inside the ceiling.
    let anchor = emulator
        .create_monitor(json!({
            "monitorName": "anchor",
            "scopeArn": scope_arn,
            "localResources": repeated_resources("AWS::EC2::Subnet", "anchor-subnet", 1, 1),
        }))
        .await;
    assert_eq!(
        anchor.status, 200,
        "case the anchor monitor: the create is accepted, got {} with body {}",
        anchor.status, anchor.body
    );

    let own_scope_id = emulator
        .list_scopes("")
        .await
        .member("scopes")
        .get(0)
        .and_then(|scope| scope.get("scopeId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !own_scope_id.is_empty(),
        "case the parent scope: ListScopes reports the scope the monitors hang off"
    );

    let rows = vec![
        Row {
            case: "CreateMonitor, 50 past the ceiling but collapsing to exactly the ceiling",
            request: Request::CreateMonitor(json!({
                "monitorName": "collapses-to-the-ceiling",
                "scopeArn": scope_arn,
                "localResources": repeated_resources(
                    "AWS::EC2::Subnet",
                    "collapsing-subnet",
                    MAX_MONITOR_RESOURCES,
                    MAX_MONITOR_RESOURCES + 50,
                ),
            })),
            member: "localResources",
            length: MAX_MONITOR_RESOURCES + 50,
            reason: too_many_resources,
        },
        Row {
            case: "CreateMonitor, one entry repeated one past the ceiling",
            request: Request::CreateMonitor(json!({
                "monitorName": "one-entry-repeated",
                "scopeArn": scope_arn,
                "localResources": repeated_resources(
                    "AWS::EC2::Subnet",
                    "repeated-subnet",
                    1,
                    MAX_MONITOR_RESOURCES + 1,
                ),
            })),
            member: "localResources",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "CreateMonitor, one entry repeated ten times the ceiling: the bound bounds the \
                   work, so the length is refused before the list is walked",
            request: Request::CreateMonitor(json!({
                "monitorName": "repeated-far-past",
                "scopeArn": scope_arn,
                "localResources": repeated_resources(
                    "AWS::EC2::Subnet",
                    "far-past-subnet",
                    1,
                    MAX_MONITOR_RESOURCES * 10,
                ),
            })),
            member: "localResources",
            length: MAX_MONITOR_RESOURCES * 10,
            reason: too_many_resources,
        },
        Row {
            case: "CreateMonitor, a short localResources and a remoteResources whose duplicates \
                   collapse under the ceiling",
            request: Request::CreateMonitor(json!({
                "monitorName": "collapsing-remote",
                "scopeArn": scope_arn,
                "localResources": repeated_resources("AWS::EC2::Subnet", "short-subnet", 1, 1),
                "remoteResources": repeated_resources(
                    "AWS::AWSService",
                    "collapsing-svc",
                    3,
                    MAX_MONITOR_RESOURCES + 7,
                ),
            })),
            member: "remoteResources",
            length: MAX_MONITOR_RESOURCES + 7,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, localResourcesToAdd collapsing to exactly the ceiling",
            request: Request::UpdateMonitor(
                "anchor".to_string(),
                json!({
                    "localResourcesToAdd": repeated_resources(
                        "AWS::EC2::Subnet",
                        "added-subnet",
                        MAX_MONITOR_RESOURCES,
                        MAX_MONITOR_RESOURCES + 50,
                    ),
                }),
            ),
            member: "localResourcesToAdd",
            length: MAX_MONITOR_RESOURCES + 50,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, remoteResourcesToRemove repeating two entries past the ceiling",
            request: Request::UpdateMonitor(
                "anchor".to_string(),
                json!({
                    "remoteResourcesToRemove": repeated_resources(
                        "AWS::AWSService",
                        "dropped-svc",
                        2,
                        MAX_MONITOR_RESOURCES + 2,
                    ),
                }),
            ),
            member: "remoteResourcesToRemove",
            length: MAX_MONITOR_RESOURCES + 2,
            reason: too_many_resources,
        },
        Row {
            case: "CreateScope, targets collapsing to exactly the ceiling",
            request: Request::CreateScope(
                extra_region(1).to_string(),
                json!({
                    "targets": repeated_targets(
                        MAX_SCOPE_TARGETS,
                        MAX_SCOPE_TARGETS + 50,
                        1_000,
                        extra_region(1),
                    ),
                }),
            ),
            member: "targets",
            length: MAX_SCOPE_TARGETS + 50,
            reason: too_many_targets,
        },
        Row {
            case: "CreateScope, one target repeated up to the model's own list maximum",
            request: Request::CreateScope(
                extra_region(2).to_string(),
                json!({
                    "targets": repeated_targets(1, 1_000, 2_000, extra_region(2)),
                }),
            ),
            member: "targets",
            length: 1_000,
            reason: too_many_targets,
        },
        Row {
            case: "UpdateScope, resourcesToAdd repeating three accounts past the ceiling",
            request: Request::UpdateScope(
                own_scope_id.clone(),
                json!({
                    "resourcesToAdd": repeated_targets(
                        3,
                        MAX_SCOPE_TARGETS + 9,
                        3_000,
                        REGION,
                    ),
                }),
            ),
            member: "resourcesToAdd",
            length: MAX_SCOPE_TARGETS + 9,
            reason: too_many_targets,
        },
    ];

    for row in &rows {
        let answer = match &row.request {
            Request::CreateMonitor(body) => emulator.create_monitor(body.clone()).await,
            Request::UpdateMonitor(name, body) => {
                emulator.update_monitor(name, body.clone()).await
            }
            Request::CreateScope(region, body) => {
                emulator.create_scope_in(region, body.clone()).await
            }
            Request::UpdateScope(scope_id, body) => {
                emulator.update_scope(scope_id, body.clone()).await
            }
        };
        let case = row.case;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected status 400, got {} with body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.class(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?} with body {}",
            answer.class(),
            answer.body
        );
        let expected = format!("{}: {}", row.member, (row.reason)(row.length));
        assert_eq!(
            answer.sentence(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.sentence()
        );
    }

    // Nothing a refused call named was written: no monitor was minted, the anchor
    // is as it was, and the store still holds the one scope it started with.
    for name in [
        "collapses-to-the-ceiling",
        "one-entry-repeated",
        "repeated-far-past",
        "collapsing-remote",
    ] {
        let absent = emulator.get_monitor(name).await;
        assert_eq!(
            absent.status, 404,
            "case {name:?}: no monitor is stored for a refused create, got {} with body {}",
            absent.status, absent.body
        );
    }
    let read_anchor = emulator.get_monitor("anchor").await;
    assert_eq!(
        count_of(read_anchor.member("localResources")),
        1,
        "case the anchor monitor after the refusals: localResources is as it was, got {}",
        count_of(read_anchor.member("localResources"))
    );
    assert_eq!(
        count_of(read_anchor.member("remoteResources")),
        0,
        "case the anchor monitor after the refusals: remoteResources is as it was, got {}",
        count_of(read_anchor.member("remoteResources"))
    );
    let held_scopes = emulator.list_scopes("").await;
    assert_eq!(
        count_of(held_scopes.member("scopes")),
        1,
        "case the scopes after the refusals: no scope is stored for a refused create, got {} \
         with body {}",
        count_of(held_scopes.member("scopes")),
        held_scopes.body
    );
}

#[tokio::test]
async fn a_list_within_the_ceiling_is_accepted_and_stores_the_set_it_collapses_to() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // AT the ceiling on the length the request names, with duplicates among those
    // entries: accepted, and what is stored is the set they collapse to.
    let created = emulator
        .create_monitor(json!({
            "monitorName": "deduped-at-the-ceiling",
            "scopeArn": scope_arn,
            "localResources": repeated_resources(
                "AWS::EC2::Subnet",
                "deduped-subnet",
                40,
                MAX_MONITOR_RESOURCES,
            ),
            "remoteResources": repeated_resources(
                "AWS::AWSService",
                "deduped-svc",
                1,
                MAX_MONITOR_RESOURCES,
            ),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case {MAX_MONITOR_RESOURCES} entries with duplicates: the create is accepted, got {} \
         with body {}",
        created.status, created.body
    );
    assert_eq!(
        count_of(created.member("localResources")),
        40,
        "case {MAX_MONITOR_RESOURCES} entries over 40 identities: the create answers the deduped \
         list, got {}",
        count_of(created.member("localResources"))
    );
    let read = emulator.get_monitor("deduped-at-the-ceiling").await;
    assert_eq!(
        count_of(read.member("localResources")),
        40,
        "case the stored monitor: localResources holds the 40 identities named, got {}",
        count_of(read.member("localResources"))
    );
    assert_eq!(
        count_of(read.member("remoteResources")),
        1,
        "case the stored monitor: remoteResources holds the one identity named, got {}",
        count_of(read.member("remoteResources"))
    );

    // The scope side of the same row, in its own Region (a scope is one per
    // account and Region).
    let region = extra_region(0);
    let scope = emulator
        .create_scope_in(
            region,
            json!({ "targets": repeated_targets(7, MAX_SCOPE_TARGETS, 5_000, region) }),
        )
        .await;
    assert_eq!(
        scope.status, 200,
        "case {MAX_SCOPE_TARGETS} targets over 7 accounts: the create is accepted, got {} with \
         body {}",
        scope.status, scope.body
    );
    let stored = emulator.get_scope(&scope.text("scopeId")).await;
    assert_eq!(
        count_of(stored.member("targets")),
        7,
        "case the stored scope: targets holds the 7 accounts named, got {}",
        count_of(stored.member("targets"))
    );
}
