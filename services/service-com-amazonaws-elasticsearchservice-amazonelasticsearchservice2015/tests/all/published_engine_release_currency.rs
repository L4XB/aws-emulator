// SPDX-License-Identifier: CC0-1.0

//! The published upgrade matrix is CURRENT: it is stated over the releases the
//! service runs NOW.
//!
//! The rule under test: the upgrade matrix
//! `GetCompatibleElasticsearchVersions` publishes is projected from the one set
//! of engine releases the service runs, so every release the service publishes
//! from the floor it offers an upgrade from onwards has a row of its own, the
//! newest release it publishes is a target of every release behind it in its
//! line (and of the end of the line before it), and the newest release is the
//! only one with no row at all — there is nowhere to go from it. A release the
//! service runs but the matrix stops short of reads to every client as a release
//! no domain can be upgraded onto, and `UpgradeElasticsearchDomain` — which
//! checks a requested target against this same matrix — then refuses an upgrade
//! the service accepts.
//!
//! A domain is ONE resource published through two API versions, so which
//! releases the service runs is one statement, and the two surfaces project it:
//! the cases below check this surface's matrix against that statement as well as
//! against the current line written out by hand, so neither the derivation nor
//! the content can go stale unnoticed.
//!
//! The rows span the whole distance from the current line: the newest release
//! itself, each earlier release of its line, the end of the line before it, the
//! middle of that line, the line before that, and a legacy Elasticsearch release
//! — so the rule is stated over the span rather than over one cited entry. The
//! modelled FORM of a version string, which every case's spelling satisfies, is
//! this service's own model:
//!
//! ```text
//! smithy_query(query="shape",shape="ElasticsearchVersionString",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state as published;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// How long a case waits for a started upgrade to land before giving up. Generous
/// on purpose: it bounds a loop that polls for a CONDITION, and no case asserts
/// on how long anything took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The releases of the engine line the service currently runs — the OpenSearch 3
/// line — oldest first, the newest release the service publishes last.
///
/// Source: the service's own published engine-release catalog, the one statement
/// of which releases it runs (the 2021-01-01 surface's
/// `state::SUPPORTED_ENGINE_VERSIONS`, which this surface projects into the
/// matrix below). The Smithy model constrains only the SPELLING of a version
/// (`ElasticsearchVersionString`'s pattern) and carries no list of releases, so
/// the catalog's CONTENT is the service's own statement. It is written out here
/// rather than imported, so a catalog that stops a release short fails this suite
/// instead of being asserted against itself.
const CURRENT_LINE: [&str; 5] = [
    "OpenSearch_3.1",
    "OpenSearch_3.3",
    "OpenSearch_3.5",
    "OpenSearch_3.7",
    "OpenSearch_3.9",
];

/// The newest release the service publishes: the last entry of [`CURRENT_LINE`].
const NEWEST: &str = "OpenSearch_3.9";

/// The last release of the line BEFORE the current one — the release an upgrade
/// crosses into the current line from, so its targets are that whole line.
const PRECEDING_LINE_END: &str = "OpenSearch_2.19";

async fn create(router: &MultiServiceRouter, name: &str, version: &str) -> Answer {
    let body = json!({
        "DomainName": name,
        "ElasticsearchVersion": version,
        "ElasticsearchClusterConfig": {"InstanceType": "t2.small.elasticsearch", "InstanceCount": 1}
    });
    call_in(router, REGION, "POST", "/2015-01-01/es/domain", Some(&body)).await
}

async fn describe(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{name}"),
        None,
    )
    .await
}

async fn upgrade(router: &MultiServiceRouter, name: &str, target: &str) -> Answer {
    let body = json!({"DomainName": name, "TargetVersion": target});
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/upgradeDomain",
        Some(&body),
    )
    .await
}

/// The whole published matrix — the read that names no domain — as
/// `SourceVersion` to `TargetVersions` pairs, in the order it was served in.
async fn matrix(router: &MultiServiceRouter, case: &str) -> Vec<(String, Vec<String>)> {
    let answer = call_in(
        router,
        REGION,
        "GET",
        "/2015-01-01/es/compatibleVersions",
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the matrix must be served with 200, got {} {}",
        answer.status, answer.body
    );
    answer
        .at(case, "/CompatibleElasticsearchVersions")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: CompatibleElasticsearchVersions must be a list, got {}",
                answer.body
            )
        })
        .iter()
        .map(|entry| {
            let source = entry
                .get("SourceVersion")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an entry must carry a SourceVersion, got {entry}")
                })
                .to_string();
            let targets = entry
                .get("TargetVersions")
                .and_then(Value::as_array)
                .map(|targets| {
                    targets
                        .iter()
                        .map(|target| {
                            target
                                .as_str()
                                .unwrap_or_else(|| {
                                    panic!(
                                        "case {case:?}: a target version must be a string, \
                                         got {target}"
                                    )
                                })
                                .to_string()
                        })
                        .collect()
                })
                .unwrap_or_default();
            (source, targets)
        })
        .collect()
}

/// The matrix row for `source`, or `None` when the matrix carries none.
fn row(matrix: &[(String, Vec<String>)], source: &str) -> Option<Vec<String>> {
    matrix
        .iter()
        .find(|(candidate, _)| candidate == source)
        .map(|(_, targets)| targets.clone())
}

/// The entries of [`CURRENT_LINE`] after `source`, which are the targets the
/// matrix states for a source inside that line.
fn later_in_current_line(source: &str) -> Vec<String> {
    let at = CURRENT_LINE
        .iter()
        .position(|release| *release == source)
        .unwrap_or_else(|| panic!("case {source:?}: not a release of the current line"));
    CURRENT_LINE[at + 1..]
        .iter()
        .map(|release| (*release).to_string())
        .collect()
}

/// Poll the domain until it reports `version`, or until [`SETTLE_DEADLINE`]
/// passes. The wait is for the CONDITION: nothing here asserts on elapsed time.
async fn settles_on(router: &MultiServiceRouter, name: &str, version: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = describe(router, name).await;
        let reported = read
            .body
            .pointer("/DomainStatus/ElasticsearchVersion")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if reported == version || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every release the service publishes from the floor it offers an upgrade from
/// onwards has a row of the matrix, and the newest one has none: the two API
/// surfaces of this service project ONE set of engine releases, so a release
/// published by the service is a release this matrix answers for.
#[tokio::test]
async fn every_published_release_from_the_upgrade_floor_has_a_row() {
    let case = "the published matrix";
    let router = router();
    let served = matrix(&router, case).await;

    // The releases the service publishes, in this surface's spelling of a release
    // (a bare `X.Y` for the Elasticsearch line), from the floor it offers an
    // upgrade from onwards — a release older than that floor is one a domain can
    // still be RUNNING, but the service publishes no upgrade path out of it.
    let floor = published::upgrade_rank(published::UPGRADE_OFFERED_FROM);
    let expected: Vec<&str> = published::SUPPORTED_ENGINE_VERSIONS
        .iter()
        .copied()
        .filter(|version| published::upgrade_rank(version) >= floor)
        .map(published::legacy_engine_version)
        .collect();

    for release in &expected {
        let listed = row(&served, release);
        if *release == NEWEST {
            assert!(
                listed.is_none(),
                "case {release:?}: the newest release the service publishes is the source of \
                 no upgrade and must have no row, got {listed:?}"
            );
            continue;
        }
        let targets = listed.unwrap_or_else(|| {
            panic!(
                "case {release:?}: the matrix must carry a row for every release the service \
                 publishes from its upgrade floor on, got rows for {:?}",
                served.iter().map(|(source, _)| source).collect::<Vec<_>>()
            )
        });
        assert!(
            !targets.is_empty(),
            "case {release:?}: a row of the matrix must reach at least one release, got \
             {targets:?}"
        );
    }

    // And nothing else: a source the service does not publish from its floor on
    // would be a release this matrix invented.
    for (source, _) in &served {
        assert!(
            expected.contains(&source.as_str()),
            "case {source:?}: the matrix must carry only releases the service publishes, got \
             rows for {:?} against published {expected:?}",
            served.iter().map(|(source, _)| source).collect::<Vec<_>>()
        );
    }
}

/// The newest release the service publishes is reachable: every earlier release
/// of its own line reaches it, the end of the line before it crosses onto the
/// whole line, and a source further back reaches the end of the line ahead of it
/// and stops there.
#[tokio::test]
async fn the_matrix_reaches_the_newest_release_from_the_releases_behind_it() {
    let case = "the published matrix";
    let router = router();
    let served = matrix(&router, case).await;

    // Rows inside the current line: each earlier release reaches exactly the
    // releases of that line ahead of it, so the newest is among them.
    for release in CURRENT_LINE.iter().filter(|release| **release != NEWEST) {
        let targets = row(&served, release).unwrap_or_else(|| {
            panic!("case {release:?}: the matrix must carry a row for it, got {served:?}")
        });
        assert_eq!(
            targets,
            later_in_current_line(release),
            "case {release:?}: expected the releases of its own line ahead of it, got {targets:?}"
        );
        assert!(
            targets.contains(&NEWEST.to_string()),
            "case {release:?}: expected the newest published release among its targets, got \
             {targets:?}"
        );
    }

    // The end of the line before it crosses onto the whole current line.
    let crossing = row(&served, PRECEDING_LINE_END).unwrap_or_else(|| {
        panic!("case {PRECEDING_LINE_END:?}: the matrix must carry a row for it, got {served:?}")
    });
    assert_eq!(
        crossing,
        CURRENT_LINE
            .iter()
            .map(|release| (*release).to_string())
            .collect::<Vec<_>>(),
        "case {PRECEDING_LINE_END:?}: expected the whole of the line it crosses onto, got \
         {crossing:?}"
    );

    // Further back, an upgrade reaches the end of the line ahead of it and stops
    // there, which is what makes the crossing above a crossing and not a blanket
    // answer: one row per step back, spanning the middle of the preceding line,
    // the line before that, and the legacy Elasticsearch line.
    for (source, reaches) in [
        ("OpenSearch_2.17", PRECEDING_LINE_END),
        ("OpenSearch_1.3", PRECEDING_LINE_END),
        ("7.10", "OpenSearch_1.3"),
        ("6.8", "OpenSearch_1.3"),
    ] {
        let targets = row(&served, source).unwrap_or_else(|| {
            panic!("case {source:?}: the matrix must carry a row for it, got {served:?}")
        });
        assert_eq!(
            targets.last().map(String::as_str),
            Some(reaches),
            "case {source:?}: expected its targets to end on {reaches:?}, got {targets:?}"
        );
        assert!(
            !targets.contains(&NEWEST.to_string()),
            "case {source:?}: the newest release is more than one upgrade away and must not be \
             a target of it, got {targets:?}"
        );
    }
}

/// `UpgradeElasticsearchDomain` checks a requested target against this same
/// matrix, so a domain on a release the newest one is published as a target of is
/// upgraded onto it, and a domain further back is refused — with the matrix's own
/// targets named in the refusal.
#[tokio::test]
async fn an_upgrade_onto_the_newest_release_is_accepted_from_the_releases_that_reach_it() {
    let router = router();
    let served = matrix(&router, "the published matrix").await;

    for (index, source) in [PRECEDING_LINE_END, "OpenSearch_3.1", "OpenSearch_3.5"]
        .into_iter()
        .enumerate()
    {
        let name = format!("currency-accepted-{index}");
        let created = create(&router, &name, source).await;
        assert_eq!(
            created.status, 200,
            "case {source:?}: create must answer 200, got {} {}",
            created.status, created.body
        );

        let started = upgrade(&router, &name, NEWEST).await;
        assert_eq!(
            started.status, 200,
            "case {source:?}: an upgrade onto the newest published release must be accepted, \
             got {} {}",
            started.status, started.body
        );
        assert_eq!(
            started.at(source, "/TargetVersion"),
            &json!(NEWEST),
            "case {source:?}: the started upgrade must name the target it was asked for, got {}",
            started.body
        );

        // The domain really lands on it: read back through the describe, not from
        // the upgrade's own answer.
        let reported = settles_on(&router, &name, NEWEST).await;
        assert_eq!(
            reported, NEWEST,
            "case {source:?}: the domain must report the release it was upgraded onto, got \
             {reported:?}"
        );
    }

    // A domain two lines back cannot reach it in one upgrade, and the refusal
    // names the targets the matrix does publish for it.
    let source = "OpenSearch_1.3";
    let name = "currency-refused";
    let created = create(&router, name, source).await;
    assert_eq!(
        created.status, 200,
        "case {source:?}: create must answer 200, got {} {}",
        created.status, created.body
    );
    let refused = upgrade(&router, name, NEWEST).await;
    assert_eq!(
        refused.status, 400,
        "case {source:?}: an upgrade onto a release the matrix does not offer it must be \
         refused with 400, got {} {}",
        refused.status, refused.body
    );
    assert!(
        refused.error_type.contains("ValidationException"),
        "case {source:?}: the error must be ValidationException, got {:?} / {}",
        refused.error_type,
        refused.body
    );
    let offered = row(&served, source)
        .unwrap_or_else(|| panic!("case {source:?}: the matrix must carry a row for it"));
    assert!(
        refused
            .text(source, "/message")
            .contains(&offered.join(", ")),
        "case {source:?}: the refusal must name the targets the matrix publishes for it \
         ({offered:?}), got {}",
        refused.body
    );
}
