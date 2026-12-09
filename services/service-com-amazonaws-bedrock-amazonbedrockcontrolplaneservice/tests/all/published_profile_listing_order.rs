// SPDX-License-Identifier: CC0-1.0

//! The ORDER `ListInferenceProfiles` reports the `SYSTEM_DEFINED` cross-region inference
//! profiles in, read end to end over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rules under test
//!
//! 1. **A listing of inference profiles reports them in the order they came into being**:
//!    `createdAt` ascending, then the name the profile is published under, then its own
//!    `inferenceProfileId` — unique within a region — so the order is TOTAL. That is the one
//!    order the operation reports: the profiles a caller created are reported in the order
//!    the calls that minted them ran, and a profile Amazon Bedrock publishes has a creation
//!    instant of its own — the day it was published — so it takes its place in that same
//!    order rather than being sorted by the name it is published under. A published profile
//!    came into being before any profile this account can create, so the published ones
//!    lead the listing.
//! 2. **That order is the one the PAGES walk**: paging the listing with `maxResults` and
//!    the `nextToken` each page hands back yields exactly the sequence one unpaged read
//!    reports, whatever page size the caller asks for, so a page boundary falls at one row.
//! 3. **The order is published data**: two reads report it identically, because nothing a
//!    reader does changes what a later reader sees.
//!
//! # What the tables below generalise over
//!
//! The region rows span the three geographies the catalogue publishes (of three different
//! sizes), a second region of one of them, and a region belonging to none. The page sizes
//! span one row per page, a size that divides the catalogue unevenly, and the largest the
//! member admits — bigger than the catalogue, so it is one page. The pinned pairs name
//! profiles the issue did not cite, over models published by AWS itself and by three third
//! parties, a model offered no longer beside models still offered, and the three classes of
//! publication day the catalogue carries: the day cross-region profiles began being
//! published, the day the profile's own model launched, and a day later than either.

use serde_json::{json, Value};

use crate::support::{emulator, epoch_millis, label, Emulator, Reply, REGION};

/// The two values `InferenceProfileType` admits
/// (`smithy_query(query="shape",shape="InferenceProfileType")`).
const SYSTEM_DEFINED: &str = "SYSTEM_DEFINED";
const APPLICATION: &str = "APPLICATION";

/// `(case, region)` rows: one region of each geography the catalogue publishes, a second
/// region of one of them, and a region belonging to none.
const REGIONS: &[(&str, &str)] = &[
    ("a region of the us geography", REGION),
    ("another region of the us geography", "us-east-1"),
    ("a region of the eu geography", "eu-west-3"),
    ("a region of the apac geography", "ap-southeast-1"),
    ("a region of no geography", "sa-east-1"),
];

/// The page sizes rule 2 is asserted at. `MaxResults` is `@range(min: 1, max: 1000)`
/// (`smithy_query(query="shape",shape="MaxResults")`), so each is a size the member admits:
/// the smallest the range allows, a size that divides the catalogue unevenly, and the
/// largest it admits.
const PAGE_SIZES: &[(&str, i64)] = &[
    ("one row per page", 1),
    ("a page size that divides the catalogue unevenly", 7),
    ("the largest page the range admits", 1000),
];

/// Two profiles of the US geography whose publication days differ, so the earlier one is
/// reported ahead of the later one: `(case, the earlier profile's modelId, the later
/// profile's modelId)`.
struct PublishedBefore {
    case: &'static str,
    earlier: &'static str,
    later: &'static str,
}

const PUBLISHED_BEFORE: &[PublishedBefore] = &[
    PublishedBefore {
        case: "a profile published with the capability, before one published with its model",
        earlier: "anthropic.claude-3-sonnet-20240229-v1:0",
        later: "amazon.nova-micro-v1:0",
    },
    PublishedBefore {
        case: "a profile of a model offered no longer, before one of a model still offered",
        earlier: "meta.llama3-2-3b-instruct-v1:0",
        later: "deepseek.r1-v1:0",
    },
    PublishedBefore {
        case: "a profile published with its model, before one published later still",
        earlier: "meta.llama3-1-8b-instruct-v1:0",
        later: "meta.llama3-3-70b-instruct-v1:0",
    },
];

/// A base model id of the published catalogue, which a create may copy a profile from.
const CATALOG_MODEL: &str = "amazon.nova-lite-v1:0";

/// How many profiles of its own the account-created row of rule 1 mints.
const PROBE_PROFILES: usize = 2;

// ---------------------------------------------------------------------------------------
// Request helpers.
// ---------------------------------------------------------------------------------------

/// `GET /inference-profiles` with `query` as its query string, in `region`.
async fn list_in_region(emu: &Emulator, region: &str, query: &str) -> Reply {
    let path = if query.is_empty() {
        "/inference-profiles".to_string()
    } else {
        format!("/inference-profiles?{query}")
    };
    emu.call_in_region(region, "GET", &path, None).await
}

fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListInferenceProfiles must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("inferenceProfileSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: inferenceProfileSummaries must be a present array, got {:?}",
                reply.body
            )
        })
}

fn text(row: &Value, member: &str) -> String {
    row.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One listed profile, as the order rule reads it: the instant it came into being, its id,
/// and the name it is reported under.
///
/// The instant is read off the summary itself, so the order a listing reports and the
/// `createdAt` it reports cannot disagree. `createdAt` is modelled
/// `@timestampFormat("date-time")`, so it is RFC 3339 text on the wire and the instant it
/// denotes is what may be compared.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    created_at: i64,
    id: String,
    name: String,
}

fn listed(case: &str, row: &Value) -> Listed {
    let id = text(row, "inferenceProfileId");
    let created = text(row, "createdAt");
    assert!(
        !created.is_empty(),
        "case {case:?}: the profile {id:?} must report the instant it came into being, got \
         {row:?}"
    );
    Listed {
        created_at: epoch_millis(case, &created),
        id,
        name: text(row, "inferenceProfileName"),
    }
}

/// The key rule 1 sorts a listing by.
fn order_key(row: &Listed) -> (i64, &str, &str) {
    (row.created_at, row.name.as_str(), row.id.as_str())
}

/// Every published profile of `region`, in the order the listing reported them.
async fn published_order(emu: &Emulator, region: &str) -> Vec<Listed> {
    let listing = list_in_region(emu, region, &format!("type={SYSTEM_DEFINED}")).await;
    summaries(region, &listing)
        .iter()
        .map(|row| listed(region, row))
        .collect()
}

/// The ids the published listing of `region` reports, paged at `page_size` through the
/// `nextToken` each page hands back.
async fn paged_ids(emu: &Emulator, case: &str, region: &str, page_size: i64) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // The catalogue is finite and every page but the last carries `page_size` rows, so this
    // walk terminates; the bound is generous and only keeps a broken token from looping.
    for _ in 0..2_000 {
        let query = match token.as_deref() {
            Some(token) => format!(
                "type={SYSTEM_DEFINED}&maxResults={page_size}&nextToken={}",
                label(token)
            ),
            None => format!("type={SYSTEM_DEFINED}&maxResults={page_size}"),
        };
        let page = list_in_region(emu, region, &query).await;
        let rows = summaries(case, &page);
        assert!(
            i64::try_from(rows.len()).unwrap_or(i64::MAX) <= page_size,
            "case {case:?}: a page carries at most the {page_size} rows maxResults asked for, \
             got {}",
            rows.len()
        );
        ids.extend(rows.iter().map(|row| text(row, "inferenceProfileId")));
        match page.get("nextToken").as_str().map(str::to_string) {
            Some(next) => token = Some(next),
            None => return ids,
        }
    }
    panic!("case {case:?}: paging {region} at {page_size} rows a page did not terminate");
}

// ---------------------------------------------------------------------------------------
// 1. The listing reports the profiles in the order they came into being.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_published_profiles_are_reported_in_the_order_they_came_into_being() {
    let emu = emulator();

    for (case, region) in REGIONS {
        let order = published_order(&emu, region).await;
        let keys: Vec<(i64, &str, &str)> = order.iter().map(order_key).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(
            keys, sorted,
            "case {case:?}: the published profiles must be reported by the instant each came \
             into being, then by the name each is published under, then by the profile id, \
             got {order:?}"
        );
        let mut ids: Vec<&str> = order.iter().map(|row| row.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(
            ids.len(),
            order.len(),
            "case {case:?}: each published profile is reported once, got {order:?}"
        );
    }
}

#[tokio::test]
async fn a_profile_published_earlier_is_reported_ahead_of_one_published_later() {
    let emu = emulator();
    let order = published_order(&emu, REGION).await;
    let position = |model_id: &str| {
        let profile_id = format!("us.{model_id}");
        order
            .iter()
            .position(|row| row.id == profile_id)
            .unwrap_or_else(|| {
                panic!(
                    "the published listing of {REGION} must carry {profile_id:?}, got {:?}",
                    order.iter().map(|row| &row.id).collect::<Vec<_>>()
                )
            })
    };

    // How many pinned pairs NAME order would have reported the other way round: a listing
    // sorted by the published name, rather than by the instant each profile came into
    // being, gets at least one of these pairs backwards — which is what makes these rows
    // say something about the order and not about the names.
    let mut name_order_disagrees = 0_usize;
    for pinned in PUBLISHED_BEFORE {
        let case = pinned.case;
        let (earlier, later) = (&order[position(pinned.earlier)], &order[position(pinned.later)]);
        assert!(
            earlier.created_at < later.created_at,
            "case {case:?}: {:?} came into being before {:?}, got {earlier:?} and {later:?}",
            pinned.earlier,
            pinned.later
        );
        assert!(
            position(pinned.earlier) < position(pinned.later),
            "case {case:?}: the profile published earlier is reported ahead of the one \
             published later, got positions {} and {} in {order:?}",
            position(pinned.earlier),
            position(pinned.later)
        );
        if earlier.name > later.name {
            name_order_disagrees += 1;
        }
    }
    assert!(
        name_order_disagrees > 0,
        "case \"the pinned pairs\": at least one pair must be one name order would report the \
         other way round, or these rows do not tell the two orders apart"
    );
}

#[tokio::test]
async fn the_profiles_a_caller_creates_follow_the_published_ones_in_one_order() {
    let emu = emulator();

    // Two profiles of this account, minted one after the other, so the whole listing holds
    // both kinds of row.
    for index in 0..PROBE_PROFILES {
        let reply = emu
            .call_in_region(
                REGION,
                "POST",
                "/inference-profiles",
                Some(json!({
                    "inferenceProfileName": format!("order probe {index}"),
                    "modelSource": {
                        "copyFrom":
                            format!("arn:aws:bedrock:{REGION}::foundation-model/{CATALOG_MODEL}"),
                    },
                })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "case setup {index}: CreateInferenceProfile must answer 201, got {} {:?}",
            reply.status, reply.body
        );
    }

    let listing = list_in_region(&emu, REGION, "").await;
    let rows = summaries("the whole listing", &listing);
    let order: Vec<Listed> = rows
        .iter()
        .map(|row| listed("the whole listing", row))
        .collect();
    let keys: Vec<(i64, &str, &str)> = order.iter().map(order_key).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(
        keys, sorted,
        "case \"the whole listing\": ONE order spans the published profiles and the account's \
         own — the instant each came into being — got {order:?}"
    );

    // The published ones came into being long before any call of this account could, so
    // they are the leading run of the listing.
    let types: Vec<String> = rows.iter().map(|row| text(row, "type")).collect();
    let published = types.iter().filter(|kind| *kind == SYSTEM_DEFINED).count();
    assert!(
        published > 0,
        "case \"the whole listing\": this region publishes cross-region profiles, got {types:?}"
    );
    assert_eq!(
        types.len() - published,
        PROBE_PROFILES,
        "case \"the whole listing\": the listing must carry the {PROBE_PROFILES} profiles this \
         account created, got {types:?}"
    );
    assert!(
        types[..published].iter().all(|kind| kind == SYSTEM_DEFINED)
            && types[published..].iter().all(|kind| kind == APPLICATION),
        "case \"the whole listing\": every published profile predates every profile this \
         account created, so the published ones lead the listing, got {types:?}"
    );
}

// ---------------------------------------------------------------------------------------
// 2. The pages walk that same order.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_pages_walk_the_publication_order() {
    let emu = emulator();

    for (region_case, region) in REGIONS {
        let whole: Vec<String> = published_order(&emu, region)
            .await
            .into_iter()
            .map(|row| row.id)
            .collect();
        for (size_case, page_size) in PAGE_SIZES {
            let case = format!("{region_case} / {size_case}");
            let paged = paged_ids(&emu, &case, region, *page_size).await;
            assert_eq!(
                paged, whole,
                "case {case:?}: paging the listing must walk the order one unpaged read \
                 reports, with neither a gap nor a repeat"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// 3. The order is published data.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn two_reads_report_the_same_order() {
    let emu = emulator();

    for (case, region) in REGIONS {
        let first = published_order(&emu, region).await;
        let again = published_order(&emu, region).await;
        assert_eq!(
            first, again,
            "case {case:?}: the published order is data no read changes"
        );
    }
}
