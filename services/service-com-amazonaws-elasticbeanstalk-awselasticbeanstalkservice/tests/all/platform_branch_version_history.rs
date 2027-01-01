// SPDX-License-Identifier: CC0-1.0

//! A platform branch's VERSION HISTORY as a client reads it over the wire, driven
//! end to end over the service's awsQuery HTTP surface.
//!
//! The rule under test: a platform branch is listed at more than one platform
//! version. `PlatformSummary$PlatformLifecycleState` is documented "Possible
//! values: `recommended` | empty. If an empty value is returned, the platform
//! version is supported but isn't the recommended one for its branch", so a
//! listing serves, besides the one version its branch recommends, the
//! still-supported versions it superseded — each of them `Ready` and carrying no
//! life-cycle state. For a supported branch that therefore means TWO OR MORE
//! `Ready` rows: its newest release and at least one older sibling that sorts
//! below it, which is the upgrade path a client reads out of the catalog and the
//! version an environment runs when a platform update is available to it.
//!
//! Every row here is discovered over the WIRE — the branches from
//! `ListPlatformBranches`, the versions from `ListPlatformVersions` — so nothing
//! is asserted against the catalog's own constants, and the rule is asserted for
//! every supported branch rather than for the one an issue cited. The readings
//! span how a client asks: one branch's own listing, the `PlatformStatus =
//! Ready` listing grouped by branch, and a paged read that follows `NextToken`
//! to the end.
//!
//! The HTTP harness ([`crate::lifecycle::Emulator`]) and the branch reader
//! ([`crate::platform_branches`]) are the ones the other platform suites use, so
//! this suite adds no second copy of either.

use std::collections::BTreeMap;

use crate::lifecycle::{Answer, Emulator};
use crate::platform_branches::{branches, filter_params, list};

/// `PlatformStatus` of a platform version an environment can be launched on,
/// from `PlatformDescription$PlatformStatus` ("Possible values: `Creating` |
/// `Failed` | `Ready` | `Deleting` | `Deleted`").
const READY: &str = "Ready";

/// `PlatformLifecycleState` of the one version of a branch that is its
/// recommended one, in the spelling a response carries
/// (`PlatformDescription$PlatformLifecycleState`: "Possible values:
/// `Recommended` | `null`").
const RECOMMENDED: &str = "Recommended";

/// The `LifecycleState` a `ListPlatformBranches` term selects the branches
/// Elastic Beanstalk currently supports by, in the lower-case spelling
/// `ListPlatformBranchesRequest$Filters` documents.
const SUPPORTED: &str = "supported";

/// How many rows one page of the paged reading below carries: small enough that
/// a branch's versions fall across a page boundary, so following `NextToken` is
/// what assembles the history.
const PAGE_SIZE: &str = "3";

/// One platform version as a listing reported it.
#[derive(Debug, Clone)]
struct Listed {
    branch_name: String,
    version: String,
    status: String,
    /// `PlatformLifecycleState`, or the empty string when the summary carries no
    /// such element at all — "absent" and "present but empty" are one answer to a
    /// client picking the recommended version.
    lifecycle_state: String,
}

/// The `PlatformSummaryList` of one answer.
fn summaries(answer: &Answer) -> Vec<Listed> {
    answer
        .elements_at("PlatformSummaryList/member")
        .into_iter()
        .map(|member| Listed {
            branch_name: member
                .value("PlatformBranchName")
                .unwrap_or_default()
                .to_string(),
            version: member
                .value("PlatformVersion")
                .unwrap_or_default()
                .to_string(),
            status: member
                .value("PlatformStatus")
                .unwrap_or_default()
                .to_string(),
            lifecycle_state: member
                .value("PlatformLifecycleState")
                .unwrap_or_default()
                .to_string(),
        })
        .collect()
}

/// Every summary the request `params` serves, following `NextToken` to the end
/// when `page_size` bounds a page.
async fn served(
    emulator: &Emulator,
    case: &str,
    params: &[(&str, &str)],
    page_size: Option<&str>,
) -> Vec<Listed> {
    let mut collected: Vec<Listed> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut params: Vec<(&str, &str)> = params.to_vec();
        if let Some(page_size) = page_size {
            params.push(("MaxRecords", page_size));
        }
        if let Some(token) = next_token.as_deref() {
            params.push(("NextToken", token));
        }
        let answer = emulator.call("ListPlatformVersions", &params).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from ListPlatformVersions, got {} and body {}",
            answer.status, answer.body
        );
        collected.extend(summaries(&answer));
        next_token = answer.value("NextToken").map(str::to_string);
        if next_token.is_none() {
            break;
        }
        assert!(
            collected.len() <= 10_000,
            "case {case:?}: a paged listing must terminate, got {} rows",
            collected.len()
        );
    }
    collected
}

/// Whether `left` orders BELOW `right` as a platform version does: component by
/// component, numerically, so `4.0.9` is below `4.0.11` where a byte comparison
/// would put it above. Stated here rather than taken from the service, so the
/// ordering the rule rests on is this suite's own.
fn orders_below(left: &str, right: &str) -> bool {
    let components = |version: &str| {
        version
            .split('.')
            .map(|component| component.parse::<u64>().ok())
            .collect::<Option<Vec<u64>>>()
    };
    match (components(left), components(right)) {
        (Some(left), Some(right)) => left < right,
        _ => left < right,
    }
}

/// The rows of `versions` grouped by the branch each one belongs to.
fn by_branch(versions: Vec<Listed>) -> BTreeMap<String, Vec<Listed>> {
    let mut grouped: BTreeMap<String, Vec<Listed>> = BTreeMap::new();
    for version in versions {
        grouped
            .entry(version.branch_name.clone())
            .or_default()
            .push(version);
    }
    grouped
}

/// Assert the rule over one branch's rows: two or more `Ready` versions, exactly
/// one of them the branch's recommended one, and every other one ordering below
/// it.
fn holds_for_branch(case: &str, branch_name: &str, versions: &[Listed]) {
    let row = &format!("{case}: {branch_name}");
    let ready: Vec<&Listed> = versions
        .iter()
        .filter(|version| version.status == READY)
        .collect();
    assert!(
        ready.len() >= 2,
        "case {row:?}: a branch is listed at its recommended version and the ones it superseded, \
         so it must serve two or more {READY} versions, got {versions:?}"
    );
    let recommended: Vec<&&Listed> = ready
        .iter()
        .filter(|version| version.lifecycle_state == RECOMMENDED)
        .collect();
    assert_eq!(
        recommended.len(),
        1,
        "case {row:?}: a branch has a single recommended platform version, got {versions:?}"
    );
    let recommended = recommended[0];
    for version in ready.iter().filter(|version| {
        version.version != recommended.version
    }) {
        assert_eq!(
            version.lifecycle_state, "",
            "case {row:?}: version {:?} is not the recommended one, so it carries no \
             PlatformLifecycleState, got {:?}",
            version.version, version.lifecycle_state
        );
        assert!(
            orders_below(&version.version, &recommended.version),
            "case {row:?}: the older sibling {:?} must order below the recommended {:?}",
            version.version,
            recommended.version
        );
    }
}

#[tokio::test]
async fn every_supported_branch_serves_its_version_history() {
    let emulator = Emulator::new();

    // The branches a client picking a platform reads, and the readings it reads
    // their versions through.
    let supported = {
        let params = filter_params(0, "LifecycleState", "=", &[SUPPORTED.to_string()]);
        let answer = list(&emulator, &params).await;
        let names: Vec<String> = branches(&answer, SUPPORTED)
            .into_iter()
            .map(|branch| branch.branch_name)
            .collect();
        assert!(
            names.len() > 1,
            "case \"supported branches\": expected several supported branches, got {names:?}"
        );
        names
    };

    // Reading 1: one branch's own listing, for every supported branch there is.
    let mut with_versions = 0usize;
    for branch_name in &supported {
        let case = "PlatformBranchName = the branch";
        let versions = served(
            &emulator,
            case,
            &[
                ("Filters.member.1.Type", "PlatformBranchName"),
                ("Filters.member.1.Operator", "="),
                ("Filters.member.1.Values.member.1", branch_name.as_str()),
            ],
            None,
        )
        .await;
        // A branch that is no runtime an application is deployed on at all (the
        // custom-platform builder) publishes no version; every branch that
        // publishes one is a row of the rule.
        if versions.is_empty() {
            continue;
        }
        with_versions += 1;
        holds_for_branch(case, branch_name, &versions);
    }
    assert!(
        with_versions > 1,
        "case \"catalog spread\": expected several supported branches to publish versions, got \
         {with_versions}"
    );

    // Reading 2: the `Ready` listing grouped by branch — how a client looks for
    // the branch it can upgrade within — and reading 3: the same, assembled page
    // by page, so the history survives pagination.
    for (case, page_size) in [
        ("PlatformStatus = Ready", None),
        ("PlatformStatus = Ready, read page by page", Some(PAGE_SIZE)),
    ] {
        let grouped = by_branch(
            served(
                &emulator,
                case,
                &[
                    ("Filters.member.1.Type", "PlatformStatus"),
                    ("Filters.member.1.Operator", "="),
                    ("Filters.member.1.Values.member.1", READY),
                ],
                page_size,
            )
            .await,
        );
        let mut asserted = 0usize;
        for branch_name in &supported {
            let Some(versions) = grouped.get(branch_name) else {
                continue;
            };
            asserted += 1;
            holds_for_branch(case, branch_name, versions);
        }
        assert_eq!(
            asserted, with_versions,
            "case {case:?}: expected this reading to serve every supported branch that publishes \
             versions, got {asserted} of {with_versions}"
        );
    }
}
