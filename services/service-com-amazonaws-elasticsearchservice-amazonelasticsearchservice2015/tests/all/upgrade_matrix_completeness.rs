// SPDX-License-Identifier: CC0-1.0

//! The published upgrade matrix never stops SHORT of a release the service
//! offers.
//!
//! The rule under test: `GetCompatibleElasticsearchVersions` answers over the
//! releases the service runs NOW, and a row of that answer reaches every release
//! of a line it reaches into that the service offers an upgrade to and that is
//! later than the row's own source — so the newest release the service publishes
//! is a target of every release behind it in its line, and is the source of no
//! row at all. A matrix that carries a line but stops one release short of its
//! end reads to every client as a release no domain can be upgraded onto, and
//! `UpgradeElasticsearchDomain`, which gates a requested target against this same
//! matrix, then refuses an upgrade the service offers.
//!
//! The cases below state that rule over the WHOLE served matrix rather than over
//! the rows of one line: the no-gap invariant is checked for every row and every
//! line that row reaches into, which spans the legacy Elasticsearch lines, the
//! migration onto the OpenSearch line and the line the service currently runs.
//! The one figure written out by hand is the newest release the service
//! publishes, so a catalog that has moved past it fails here instead of being
//! checked against itself.
//!
//! The modelled FORM of a version string, which every spelling below satisfies,
//! is this service's own model:
//!
//! ```text
//! smithy_query(query="shape",shape="ElasticsearchVersionString",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// The newest engine release the service publishes, in this surface's spelling.
///
/// Source: the service's own published engine-release catalog — the 2021-01-01
/// surface's `state::SUPPORTED_ENGINE_VERSIONS`, the ONE statement of which
/// releases the service runs, which this surface projects into the matrix. The
/// Smithy model constrains only the spelling of a version
/// (`ElasticsearchVersionString`'s pattern) and enumerates no releases, so the
/// catalog's CONTENT is the service's own statement; it is written out here
/// rather than imported so a matrix that stops a release short of the catalog
/// fails this suite.
const NEWEST_PUBLISHED: &str = "OpenSearch_3.9";

/// The release the newest one is reached from in ONE upgrade: the release before
/// it in the same line, from the same published catalog.
const BEFORE_NEWEST: &str = "OpenSearch_3.7";

/// A version's place in the upgrade order — engine lineage, then major and minor
/// as NUMBERS — computed here from the version string itself, independently of
/// the handler.
fn order(version: &str) -> (u8, u32, u32) {
    let (lineage, number) = match version.split_once('_') {
        Some((prefix, number)) => {
            assert!(
                prefix == "OpenSearch" || prefix == "OS",
                "case {version:?}: unexpected version prefix {prefix:?}"
            );
            (1u8, number)
        }
        None => (0u8, version),
    };
    let (major, minor) = number
        .split_once('.')
        .unwrap_or_else(|| panic!("case {version:?}: version has no minor part"));
    (
        lineage,
        major.parse().expect("major is a number"),
        minor.parse().expect("minor is a number"),
    )
}

/// The LINE a version belongs to: its lineage and major, which is the unit an
/// upgrade path is published along.
fn line(version: &str) -> (u8, u32) {
    let (lineage, major, _) = order(version);
    (lineage, major)
}

async fn create(router: &MultiServiceRouter, name: &str, version: &str) -> Answer {
    let body = json!({
        "DomainName": name,
        "ElasticsearchVersion": version,
        "ElasticsearchClusterConfig": {"InstanceType": "t2.small.elasticsearch", "InstanceCount": 1}
    });
    call_in(router, REGION, "POST", "/2015-01-01/es/domain", Some(&body)).await
}

/// `GetCompatibleElasticsearchVersions`, with or without a domain name, as
/// `SourceVersion` to `TargetVersions` pairs in the order they were served in.
async fn matrix(
    router: &MultiServiceRouter,
    case: &str,
    domain_name: Option<&str>,
) -> Vec<(String, Vec<String>)> {
    let path = match domain_name {
        Some(name) => format!("/2015-01-01/es/compatibleVersions?domainName={name}"),
        None => "/2015-01-01/es/compatibleVersions".to_string(),
    };
    let answer = call_in(router, REGION, "GET", &path, None).await;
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
                                        "case {case:?}: a target version must be a string, got \
                                         {target}"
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

/// Every release the matrix offers as a target anywhere, grouped by the line it
/// belongs to: the destinations the service publishes, read from the matrix
/// itself.
fn offered_by_line(matrix: &[(String, Vec<String>)]) -> BTreeMap<(u8, u32), BTreeSet<String>> {
    let mut offered: BTreeMap<(u8, u32), BTreeSet<String>> = BTreeMap::new();
    for (_, targets) in matrix {
        for target in targets {
            offered
                .entry(line(target))
                .or_default()
                .insert(target.clone());
        }
    }
    offered
}

/// No row of the matrix stops short: for every line a row reaches into, it
/// reaches every release of that line the service offers an upgrade TO and that
/// is later than the row's own source.
///
/// Checked for every row of the served matrix, so it covers the legacy
/// Elasticsearch lines, the crossing onto the OpenSearch line and the line the
/// service currently runs, rather than the rows of one line.
#[tokio::test]
async fn no_row_stops_short_of_the_releases_its_line_offers() {
    let case = "the published matrix";
    let router = router();
    let served = matrix(&router, case, None).await;
    assert!(
        served.len() > 1,
        "case {case:?}: the matrix must carry more than one row, got {served:?}"
    );
    let offered = offered_by_line(&served);

    for (source, targets) in &served {
        let source_order = order(source);
        let reached: BTreeSet<(u8, u32)> = targets.iter().map(|target| line(target)).collect();
        assert!(
            !reached.is_empty(),
            "case {source:?}: a row of the matrix must reach at least one release, got \
             {targets:?}"
        );
        for reached_line in reached {
            let expected: Vec<&String> = offered
                .get(&reached_line)
                .map(|releases| {
                    releases
                        .iter()
                        .filter(|release| order(release) > source_order)
                        .collect()
                })
                .unwrap_or_default();
            for release in expected {
                assert!(
                    targets.contains(release),
                    "case {source:?}: its row reaches the {reached_line:?} line, so it must \
                     reach every release of that line the service offers an upgrade to and \
                     that is later than it — {release:?} is missing from {targets:?}"
                );
            }
        }
    }
}

/// The newest release the service publishes is where the matrix ENDS: it is
/// offered as a target, every release behind it in its own line reaches it, and
/// it is the source of no row, since there is nowhere to go from it.
#[tokio::test]
async fn the_newest_published_release_ends_the_matrix() {
    let case = "the published matrix";
    let router = router();
    let served = matrix(&router, case, None).await;

    let newest = NEWEST_PUBLISHED.to_string();
    assert!(
        served
            .iter()
            .any(|(_, targets)| targets.contains(&newest)),
        "case {NEWEST_PUBLISHED:?}: the newest release the service publishes must be offered \
         as an upgrade target, got rows {served:?}"
    );
    assert!(
        !served.iter().any(|(source, _)| *source == newest),
        "case {NEWEST_PUBLISHED:?}: the newest release the service publishes is the source of \
         no upgrade and must carry no row, got rows for {:?}",
        served
            .iter()
            .map(|(source, _)| source)
            .collect::<Vec<_>>()
    );

    // Nothing the matrix offers is later than it, so no row reaches past the
    // release the service currently runs.
    let newest_order = order(NEWEST_PUBLISHED);
    for (source, targets) in &served {
        for target in targets {
            assert!(
                order(target) <= newest_order,
                "case {source:?}: {target:?} is later than the newest release the service \
                 publishes ({NEWEST_PUBLISHED:?}), got {targets:?}"
            );
        }
    }

    // Every release behind it in its own line reaches it: a client on any of them
    // can be moved onto the current release in one upgrade.
    let newest_line = line(NEWEST_PUBLISHED);
    let mut behind = 0;
    for (source, targets) in &served {
        if line(source) != newest_line {
            continue;
        }
        behind += 1;
        assert!(
            targets.contains(&newest),
            "case {source:?}: a release of the line the service currently runs must reach its \
             newest release, got {targets:?}"
        );
    }
    assert!(
        behind > 0,
        "case {case:?}: the matrix must carry rows for the line the service currently runs, \
         got {served:?}"
    );
}

/// The form that names a domain projects out of the SAME table: a domain's row
/// is the row the account-wide matrix publishes for the release it stores, down
/// to the order of its targets.
///
/// Spans the class of stored releases: the release before the newest one, the end
/// of the line before the current one, the last Elasticsearch release, and a
/// legacy minor.
#[tokio::test]
async fn a_domains_row_is_the_matrixs_row_for_the_release_it_stores() {
    let router = router();
    let served = matrix(&router, "the published matrix", None).await;

    for (index, version) in [BEFORE_NEWEST, "OpenSearch_2.19", "7.10", "6.7"]
        .into_iter()
        .enumerate()
    {
        let name = format!("matrix-projection-{index}");
        let created = create(&router, &name, version).await;
        assert_eq!(
            created.status, 200,
            "case {version:?}: create must answer 200, got {} {}",
            created.status, created.body
        );

        let rows = matrix(&router, version, Some(&name)).await;
        let published = served
            .iter()
            .find(|(source, _)| source == version)
            .unwrap_or_else(|| {
                panic!(
                    "case {version:?}: the account-wide matrix must carry a row for it, got \
                     rows for {:?}",
                    served.iter().map(|(source, _)| source).collect::<Vec<_>>()
                )
            });
        assert_eq!(
            rows,
            vec![published.clone()],
            "case {version:?}: a named domain must be answered with the matrix's own row for \
             the release it stores, got {rows:?}"
        );
    }
}
