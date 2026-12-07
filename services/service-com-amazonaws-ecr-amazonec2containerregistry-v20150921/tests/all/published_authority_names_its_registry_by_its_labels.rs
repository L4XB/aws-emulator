// SPDX-License-Identifier: CC0-1.0

//! Whether a published repository address names its registry BY ITS LABELS: it does, and this
//! suite is what holds that line.
//!
//! The rule under test: **the authority of `Repository$repositoryUri` carries the registry's own
//! documented labels — the owning account's registry id, the fixed labels `dkr` and `ecr` and
//! the registry's Region — so a client reads WHICH account's and WHICH Region's registry holds
//! the repository off the value itself, while the zone and the port those labels are written
//! over lead back to THIS process.**
//! `AuthorizationData$proxyEndpoint` writes down that layout — "The Amazon ECR registry URL
//! format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`" — and a client joining a
//! container reference to a registry, deciding whether an image belongs to its own account, or
//! composing a push target reads exactly those labels back. The ZONE is this emulator's rather
//! than AWS's: a name in the zone AWS serves resolves at genuine Amazon ECR, so announcing one
//! would send the next push out of the emulated environment carrying the credential its `docker
//! login` was issued with.
//!
//! The one value that is NOT such a name is the URL a `docker login` is pointed at: it is
//! DIALLED as it was handed over by a client that has read no repository yet, so it carries the
//! endpoint this emulator answered that caller at, port included
//! (`crate::announced_address_is_an_endpoint_this_emulator_is_reached_at`).
//!
//! What this suite checks, over every operation that reports a repository, is that the labels
//! are there and that they name the registry HOLDING the repository — never another Region's,
//! never another account's — while the sibling
//! `crate::published_authority_resolves_to_the_registry_serving_it` reaches the registry at the
//! published value.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, and the form of the repository's own name.

use serde_json::{json, Value};

use crate::wire::{assert_published_registry_authority, at, emulator, ok_in_region, REGISTRY_ID};

/// The two fixed labels every Amazon ECR registry host carries between the owning account's id
/// and the Region, as the registry URL format `AuthorizationData$proxyEndpoint` documents it
/// (`https://aws_account_id.dkr.ecr.region.amazonaws.com`). Spelled out here rather than
/// imported, so a published value that drops them fails these rows.
const REGISTRY_LABEL_RUN: &str = ".dkr.ecr.";

/// One repository: the Region whose registry holds it and the repository's own name.
struct Row {
    case: &'static str,
    region: &'static str,
    repository: &'static str,
}

/// The rows the test drives.
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name the pattern admits, in a commercial Region",
        region: "us-west-2",
        repository: "ab",
    },
    Row {
        case: "a namespaced name, in a partition with a DNS suffix of its own",
        region: "cn-north-1",
        repository: "team/app",
    },
    Row {
        case: "a name carrying the punctuation the pattern allows, in a GovCloud Region",
        region: "us-gov-east-1",
        repository: "a.b_c--d",
    },
];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert that `published` — a `Repository$repositoryUri` — names the registry this account owns
/// in `region` by its labels, and carries the repository `name` as its path.
fn assert_names_its_registry(
    case: &str,
    member: &str,
    published: &str,
    region: &str,
    name: &str,
) {
    let (authority, path) = published
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {member} carries no repository path: {published:?}"));
    assert_eq!(
        path, name,
        "case {case:?}: expected the path of {member} to be the repository's own name {name:?}, \
         got {path:?}"
    );
    let lowered = authority.to_ascii_lowercase();
    assert!(
        lowered.contains(REGISTRY_LABEL_RUN),
        "case {case:?}: expected {member} to carry a registry name of the documented layout \
         ({REGISTRY_LABEL_RUN:?}), got {published:?}"
    );
    let labels = format!("{REGISTRY_ID}.dkr.ecr.{region}.");
    assert!(
        lowered.starts_with(&labels),
        "case {case:?}: expected {member} to name this account's registry in {region:?} by its \
         labels ({labels:?}), got {published:?}"
    );
    // And the zone and the port those labels are written over: an address this emulator answers
    // that registry at, which is the shared harness's one reading of a published authority.
    assert_published_registry_authority(case, authority);
}

// ---------------------------------------------------------------------------
// RULE: every value this registry publishes for a repository names the registry holding it the
// way Amazon ECR names one — the account, the fixed labels, the Region and that Region's
// partition suffix — so a client reads the holder off the value it was handed.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_published_value_names_the_registry_holding_the_repository() {
    for row in ROWS {
        let case = format!("{} ({}, {})", row.case, row.region, row.repository);
        let router = emulator();

        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.repository}),
        )
        .await;
        assert_names_its_registry(
            &case,
            "the URI the create published",
            &text(&case, &created, "/repository/repositoryUri"),
            row.region,
            row.repository,
        );

        // Every other operation that reports the repository, and the delete that echoes the
        // record it removed.
        for (operation, body, pointer) in [
            (
                "DescribeRepositories",
                json!({"repositoryNames": [row.repository]}),
                "/repositories/0/repositoryUri",
            ),
            (
                "DeleteRepository",
                json!({"repositoryName": row.repository}),
                "/repository/repositoryUri",
            ),
        ] {
            let answered = ok_in_region(&router, &case, row.region, operation, &body).await;
            assert_names_its_registry(
                &case,
                &format!("the URI {operation} published"),
                &text(&case, &answered, pointer),
                row.region,
                row.repository,
            );
        }

        // And the one value that is NOT such a name: the URL a `docker login` is pointed at is
        // dialled as it was handed over, so it is the endpoint this emulator answered this
        // caller at rather than a registry's name.
        let issued = ok_in_region(
            &router,
            &case,
            row.region,
            "GetAuthorizationToken",
            &json!({}),
        )
        .await;
        let login = text(&case, &issued, "/authorizationData/0/proxyEndpoint");
        assert!(
            !login.to_ascii_lowercase().contains(REGISTRY_LABEL_RUN),
            "case {case:?}: expected the registry URL a docker login is pointed at to be the \
             endpoint this emulator answered this caller at rather than a registry name, got \
             {login:?}"
        );
    }
}
