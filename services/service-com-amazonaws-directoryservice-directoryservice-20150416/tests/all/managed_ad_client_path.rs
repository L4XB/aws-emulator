// SPDX-License-Identifier: CC0-1.0

//! The client path AWS documents for provisioning a Managed Microsoft AD — create the
//! directory, poll the directory read until its stage settles, then configure the directory —
//! driven end to end over HTTP against a directory whose servers were really placed in the
//! caller's own network, with the owner of subnets mounted beside this service.
//!
//! RULE 1 (readiness is a polled read): `CreateMicrosoftAD` answers `DirectoryId` and nothing
//! else, so the only readiness signal a client has is `DescribeDirectories` ->
//! `DirectoryDescriptions[].Stage`. A client that does nothing but poll that read therefore
//! reaches the settled `Active` of the modelled `DirectoryStage` walk, having first read a
//! transient stage of it; every stage it reads belongs to that walk, the walk only moves
//! forwards, and `StageLastUpdatedDateTime` moves forwards with it. How that client RESOLVES
//! the record makes no difference to any of it: the id its own create answered and the
//! directory's NAME — which a client that adopts a directory rather than creating one can
//! resolve only by walking the unfiltered PAGINATED listing, a walk that has to END — reach the
//! one record and read the same walk off it.
//!
//! RULE 2 (the forwarder's representation round-trips): from that settled stage,
//! `CreateConditionalForwarder` answers HTTP 200 with an EMPTY result body and
//! `DescribeConditionalForwarders` gives back exactly one `ConditionalForwarder` for the
//! remote domain, whose `RemoteDomainName` is the submitted name and whose `DnsIpAddrs` holds
//! the submitted addresses element for element in the SUBMITTED order. `DnsIpAddrs` is a plain
//! `@list` with no `@uniqueItems` (`smithy_query(query="operation",
//! operation="CreateConditionalForwarder")`), so the ORDER and the REPETITIONS of the list the
//! caller sent are part of the stored representation and come back unchanged rather than
//! sorted, de-duplicated or re-ordered.
//!
//! The rows differ along what each rule generalises over: for RULE 1 the network the create
//! placed the directory's servers in — subnets a client minted with `ec2:CreateSubnet` and
//! subnets EC2 materialises for the account's default VPC, whose blocks this suite never
//! writes — and how the client resolves what it is waiting on (the id its create answered, or
//! the directory's name through the paginated listing); and for RULE 2 how many addresses the
//! list carries, the order they are in and whether one of them is repeated.
//!
//! A subnet is an Amazon EC2 resource, so EC2 is mounted beside this service on ONE engine
//! (`crate::directory_dns_addresses::network`, the account network this crate's placement
//! suites share) and every subnet a case names was MINTED by it: the create really makes the
//! hops into the owner of subnets, security groups and network interfaces that a create in the
//! assembled emulator makes. Nothing reaches into either store.
//!
//! Neighbours, so no rule is pinned twice: `directory_build_stages` owns the spans of the
//! chain and the refusals its transient stages gate, `conditional_forwarders` owns the
//! forwarder surface (duplicates, filters, guards) against a directory with no resolved
//! placement, and `directory_network_release` owns what the placement holds in the caller's
//! network until `DeleteDirectory` releases it. What is this suite's own is the JOIN: that the
//! documented client path settles and then round-trips a forwarder's representation for a
//! directory whose servers really sit in the caller's subnets.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_dns_addresses::{network, AccountSubnet};
use crate::directory_lifecycle::{ok, string, STAGE_ACTIVE, STAGE_CREATING, STAGE_REQUESTED};
use crate::microsoft_ad::minimal_microsoft_ad;

/// The stages the walk a create owes goes through, in the order it goes through them — all
/// values of the modelled `DirectoryStage` enum
/// (`smithy_query(query="shape",shape="DirectoryStage")`).
const CREATE_WALK: [&str; 3] = [STAGE_REQUESTED, STAGE_CREATING, STAGE_ACTIVE];

/// How long a polled read may take to report the settled stage before a case fails: far
/// longer than every span this service publishes for the walk, so a loaded or a faster host
/// changes nothing about the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often the poll asks again: short against the spans the walk publishes, so each stage of
/// it is looked for several times inside the window it lasts.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// What one poll of the directory read observed: the stage it reported and the instant that
/// stage was last updated.
#[derive(Debug, Clone, PartialEq)]
struct Observed {
    stage: String,
    stage_last_updated: f64,
}

/// How a client RESOLVES the directory it is waiting on.
///
/// Both are paths a client really takes, and a client that does nothing but poll the directory
/// read has to reach the same record either way: the id its own create answered, or a NAME it
/// was given — the directory it is to adopt rather than create — which it can resolve only by
/// walking the unfiltered listing.
#[derive(Debug, Clone, Copy)]
enum Resolution {
    /// Filter the read by the id the create answered.
    ByIdFilter,
    /// Walk the unfiltered PAGINATED listing and match on the `Name` each page reports.
    ByNameThroughPages,
}

/// The most pages a walk of the account's directories may read before the listing counts as one
/// that never ENDS.
///
/// Deliberately far above the directories an account's own Region quotas admit at all
/// (`crate::state::MAX_DIRECTORIES`, 40), and the walk below asks for pages of ONE entry, so a
/// walk that reaches this bound is a listing whose `NextToken` never runs out rather than a long
/// one.
const MAX_PAGES: usize = 500;

/// The `DirectoryDescriptions` of one answered page.
fn page_entries(page: &Value, case: &str) -> Vec<Value> {
    page["DirectoryDescriptions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected DirectoryDescriptions, got {page}"))
        .clone()
}

/// The description the account holds under `name`, found the way a client that was given a NAME
/// finds it: page by page through the unfiltered listing, following the `NextToken` each page
/// hands back, matching on the `Name` the page reports.
///
/// Pages of ONE entry, so the walk really is paginated — a client that cannot get past the first
/// page of this listing cannot adopt a directory it did not create — and it must END, which is
/// what [`MAX_PAGES`] is here to catch.
async fn adopted_by_name(router: &MultiServiceRouter, name: &str, case: &str) -> Option<Value> {
    let mut next_token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut request = json!({ "Limit": 1 });
        if let Some(token) = next_token.as_deref() {
            request["NextToken"] = json!(token);
        }
        let page = ok(router, "DescribeDirectories", request, case).await;
        if let Some(found) = page_entries(&page, case)
            .into_iter()
            .find(|described| described["Name"] == json!(name))
        {
            return Some(found);
        }
        // The final page of a listing carries no token, and a client that has read it has read
        // every directory the account holds: the name is not one of them.
        next_token = Some(page["NextToken"].as_str()?.to_string());
    }
    panic!(
        "case {case:?}: expected the walk of the account's directories to END, got a listing \
         still handing out a NextToken after {MAX_PAGES} pages"
    )
}

/// The one description of the directory, read the way `how` resolves it.
async fn described(
    router: &MultiServiceRouter,
    how: Resolution,
    directory_id: &str,
    name: &str,
    case: &str,
) -> Value {
    match how {
        Resolution::ByIdFilter => {
            let answer = ok(
                router,
                "DescribeDirectories",
                json!({ "DirectoryIds": [directory_id] }),
                case,
            )
            .await;
            answer["DirectoryDescriptions"]
                .as_array()
                .and_then(|page| page.first().cloned())
                .unwrap_or_else(|| panic!("case {case:?}: expected one description, got {answer}"))
        }
        Resolution::ByNameThroughPages => adopted_by_name(router, name, case)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the listing to hold a directory named {name:?}")
            }),
    }
}

/// Poll the directory read the way a client's waiter does — its only call is that read — until
/// the stage it reports is the settled one, and answer every CHANGE of stage it observed.
///
/// The CONDITION is what is waited for rather than a span of time, so no case depends on how
/// fast the host runs.
async fn polled_until_settled(
    router: &MultiServiceRouter,
    how: Resolution,
    directory_id: &str,
    name: &str,
    case: &str,
) -> Vec<Observed> {
    let mut observed: Vec<Observed> = Vec::new();
    let started = Instant::now();
    loop {
        let description = described(router, how, directory_id, name, case).await;
        let stage = string(&description, "Stage", case);
        let stage_last_updated = description["StageLastUpdatedDateTime"]
            .as_f64()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a StageLastUpdatedDateTime, got {description}")
            });
        if observed.last().map(|last| last.stage.as_str()) != Some(stage.as_str()) {
            observed.push(Observed {
                stage: stage.clone(),
                stage_last_updated,
            });
        }
        if stage == STAGE_ACTIVE {
            return observed;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: expected a client that only polls the directory read to reach \
             {STAGE_ACTIVE} within {SETTLE_DEADLINE:?}, observed {observed:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// `CreateMicrosoftAD` placing a directory's servers in `subnets`, returning the id it minted.
async fn created_in(
    router: &MultiServiceRouter,
    name: &str,
    subnets: &[AccountSubnet],
    case: &str,
) -> String {
    let mut body = minimal_microsoft_ad(name);
    body["VpcSettings"] = json!({
        "VpcId": subnets[0].vpc,
        "SubnetIds": subnets.iter().map(|subnet| subnet.id.clone()).collect::<Vec<String>>(),
    });
    let answer = ok(router, "CreateMicrosoftAD", body, case).await;
    string(&answer, "DirectoryId", case)
}

/// RULE 1: a create answers before the directory is in service, so a client whose only call is
/// the directory read walks the modelled stage chain to its settled value — reading a
/// transient stage first, never a stage outside the chain, never backwards, with
/// `StageLastUpdatedDateTime` moving forwards — however the create placed its servers.
#[tokio::test]
async fn a_polling_client_reaches_the_settled_stage_whatever_network_holds_the_servers() {
    let account = network().await;

    // The rows differ along the network the directory's servers were really placed in — two
    // subnets a client minted in a VPC of its own, and two the account's default VPC carries,
    // whose blocks and zones this suite never writes — and along how the client RESOLVES what it
    // is waiting on: the id its create answered, or the directory's NAME through the paginated
    // listing, which is the path a client that adopts a directory rather than creating one takes.
    let rows: [(&str, Vec<AccountSubnet>, Resolution); 3] = [
        (
            "the client's own subnets",
            vec![account.client[0].clone(), account.client[1].clone()],
            Resolution::ByIdFilter,
        ),
        (
            "the account's default subnets",
            vec![account.default[0].clone(), account.default[1].clone()],
            Resolution::ByIdFilter,
        ),
        (
            "a directory resolved by NAME through the paginated listing",
            vec![account.client[2].clone(), account.client[1].clone()],
            Resolution::ByNameThroughPages,
        ),
    ];

    for (case, subnets, how) in rows {
        let name = format!("polled.{}.example.com", subnets[0].id);
        let directory_id = created_in(&account.router, &name, &subnets, case).await;

        let observed = polled_until_settled(&account.router, how, &directory_id, &name, case).await;

        let first = observed
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the poll to observe a stage"));
        assert_ne!(
            first.stage, STAGE_ACTIVE,
            "case {case:?}: expected the create to be answered before the directory is in \
             service, observed {observed:?}"
        );
        let mut reached = 0usize;
        for look in &observed {
            let position = CREATE_WALK
                .iter()
                .position(|stage| *stage == look.stage)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected every stage a poll reads to belong to the walk \
                         {CREATE_WALK:?}, observed {observed:?}"
                    )
                });
            assert!(
                position >= reached,
                "case {case:?}: expected the walk to move forwards through {CREATE_WALK:?}, \
                 observed {observed:?}"
            );
            reached = position;
        }
        assert_eq!(
            observed.last().map(|look| look.stage.as_str()),
            Some(STAGE_ACTIVE),
            "case {case:?}: expected the walk to settle on {STAGE_ACTIVE}, observed {observed:?}"
        );
        for pair in observed.windows(2) {
            assert!(
                pair[1].stage_last_updated >= pair[0].stage_last_updated,
                "case {case:?}: expected StageLastUpdatedDateTime to move forwards with the \
                 walk, observed {observed:?}"
            );
        }
    }
}

/// One row of the address table: what the forwarder's list was submitted as.
struct AddressCase {
    case: &'static str,
    addrs: Vec<&'static str>,
}

/// The `ConditionalForwarder`s `DescribeConditionalForwarders` reports for `body`.
async fn forwarders(router: &MultiServiceRouter, body: Value, case: &str) -> Vec<Value> {
    let answer = ok(router, "DescribeConditionalForwarders", body, case).await;
    answer["ConditionalForwarders"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected ConditionalForwarders, got {answer}"))
        .clone()
}

/// RULE 2: the conditional forwarder a settled directory is given reports back the
/// representation that was submitted — exactly one forwarder for the remote domain, its own
/// name, and its `DnsIpAddrs` element for element in the submitted ORDER, repetitions included.
#[tokio::test]
async fn a_forwarders_dns_addresses_round_trip_in_the_submitted_order() {
    let account = network().await;
    let subnets = vec![account.client[0].clone(), account.client[1].clone()];
    let case = "a settled directory's forwarders";
    let name = "forwarders.placed.example.com";
    let directory_id = created_in(&account.router, name, &subnets, case).await;
    // Nothing but the documented client path reaches the write below: the stage is polled for,
    // not slept through.
    polled_until_settled(
        &account.router,
        Resolution::ByIdFilter,
        &directory_id,
        name,
        case,
    )
    .await;

    // The rows differ along what the ordering rule generalises over: how many addresses the
    // list carries (one, three, six), the order they are in (out of sorted order, descending,
    // shuffled) and whether one of them is repeated — which `DnsIpAddrs` admits, carrying no
    // `@uniqueItems`.
    let rows: [AddressCase; 5] = [
        AddressCase {
            case: "three addresses out of sorted order",
            addrs: vec!["198.51.100.11", "198.51.100.5", "198.51.100.200"],
        },
        AddressCase {
            case: "a single address",
            addrs: vec!["203.0.113.7"],
        },
        AddressCase {
            case: "three addresses in descending order",
            addrs: vec!["10.0.0.9", "10.0.0.8", "10.0.0.7"],
        },
        AddressCase {
            case: "a list that repeats one of its addresses",
            addrs: vec!["192.0.2.5", "192.0.2.1", "192.0.2.5"],
        },
        AddressCase {
            case: "six addresses, shuffled",
            addrs: vec![
                "172.16.3.9",
                "172.16.0.4",
                "172.16.9.1",
                "172.16.0.40",
                "172.16.3.1",
                "172.16.0.5",
            ],
        },
    ];

    // Every row's own remote domain, so the forwarders coexist on the one directory and the
    // read of each is answered from its own record.
    let domains: Vec<String> = (0..rows.len())
        .map(|index| format!("remote{index}.example.com"))
        .collect();

    for (row, domain) in rows.iter().zip(&domains) {
        let case = row.case;
        let created = ok(
            &account.router,
            "CreateConditionalForwarder",
            json!({
                "DirectoryId": &directory_id,
                "RemoteDomainName": domain,
                "DnsIpAddrs": row.addrs,
            }),
            case,
        )
        .await;
        assert_eq!(
            created,
            json!({}),
            "case {case:?}: expected an empty result body, got {created}"
        );

        let reported = forwarders(
            &account.router,
            json!({ "DirectoryId": &directory_id, "RemoteDomainNames": [domain] }),
            case,
        )
        .await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected exactly one forwarder for {domain}, got {reported:?}"
        );
        assert_eq!(
            reported[0]["RemoteDomainName"],
            json!(domain),
            "case {case:?}: expected the submitted remote domain, got {:?}",
            reported[0]
        );
        assert_eq!(
            reported[0]["DnsIpAddrs"],
            json!(row.addrs),
            "case {case:?}: expected {:?} element for element in the submitted order, got {:?}",
            row.addrs,
            reported[0]["DnsIpAddrs"]
        );
    }

    // Read together, every forwarder still reports its OWN list in its own order: one row's
    // representation is not the one another row submitted.
    let all = forwarders(
        &account.router,
        json!({ "DirectoryId": &directory_id }),
        case,
    )
    .await;
    for (row, domain) in rows.iter().zip(&domains) {
        let case = row.case;
        let found = all
            .iter()
            .find(|forwarder| forwarder["RemoteDomainName"] == json!(domain))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {domain} among the directory's forwarders {all:?}")
            });
        assert_eq!(
            found["DnsIpAddrs"],
            json!(row.addrs),
            "case {case:?}: expected the unfiltered read to report {:?} in the submitted order, \
             got {:?}",
            row.addrs,
            found["DnsIpAddrs"]
        );
    }

    // And the forwarder a client takes away is gone from that same read, while the others stay
    // exactly as they were submitted.
    let removed = &domains[0];
    ok(
        &account.router,
        "DeleteConditionalForwarder",
        json!({ "DirectoryId": &directory_id, "RemoteDomainName": removed }),
        case,
    )
    .await;
    let left = forwarders(
        &account.router,
        json!({ "DirectoryId": &directory_id }),
        case,
    )
    .await;
    assert!(
        !left
            .iter()
            .any(|forwarder| forwarder["RemoteDomainName"] == json!(removed)),
        "case {case:?}: expected {removed} to be gone, got {left:?}"
    );
    for (row, domain) in rows.iter().zip(&domains).skip(1) {
        let case = row.case;
        let found = left
            .iter()
            .find(|forwarder| forwarder["RemoteDomainName"] == json!(domain))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {domain} to be kept, got {left:?}")
            });
        assert_eq!(
            found["DnsIpAddrs"],
            json!(row.addrs),
            "case {case:?}: expected the kept forwarder to report {:?} unchanged, got {:?}",
            row.addrs,
            found["DnsIpAddrs"]
        );
    }
}
