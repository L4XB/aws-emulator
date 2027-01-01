// SPDX-License-Identifier: CC0-1.0

//! Every engine release the service PUBLISHES is reachable through the upgrade matrix,
//! on BOTH API surfaces of this service.
//!
//! The rule under test: the upgrade matrix is projected from the ONE catalog of engine
//! releases the service runs, so every published release an upgrade may land on is a
//! `TargetVersions` entry of at least one row — the newest release of the current line
//! included, which is reached from the release before it as that line's terminal row —
//! and the two API versions of the service publish that same matrix, each in its own
//! spelling of a release. A catalog that stops a release short of the one the service
//! runs reads to every client as a release no domain can be upgraded onto; a catalog
//! short on one surface only reads differently depending on which API version a planner
//! happens to call.
//!
//! A domain is ONE resource published through two API versions, so the two matrices are
//! two projections of one statement: this suite drives both the 2015-01-01
//! `GetCompatibleElasticsearchVersions` and the 2021-01-01 `GetCompatibleVersions`, over
//! one shared engine, as the emulator mounts them. The modelled FORM of a version string
//! — which every spelling below satisfies — is each surface's own model:
//!
//! ```text
//! smithy_query(query="shape",shape="ElasticsearchVersionString",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```
//!
//! Neither model enumerates the releases, so which releases exist is the service's own
//! statement, read here from the published catalog as well as written out by hand for the
//! tail of it, so a catalog that loses its newest release fails this suite instead of
//! being asserted against itself.

use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_opensearch_amazonopensearchservice::state as published;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, Answer};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// Both API versions of this service over ONE shared engine, which is how the emulator
/// mounts them: the same catalog of engine releases is behind both matrices.
fn both_surfaces() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_opensearch_amazonopensearchservice::EmulatedService::new(engine),
    );
    router
}

/// One matrix answer as `SourceVersion` to `TargetVersions` pairs, in the order served.
fn rows(case: &str, answer: &Answer, member: &str) -> Vec<(String, Vec<String>)> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the matrix to be served with 200, got {} with {}",
        answer.status, answer.body
    );
    answer
        .at(case, &format!("/{member}"))
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {member} to be a list, got {body}",
                body = answer.body
            )
        })
        .iter()
        .map(|row| {
            let source = row
                .get("SourceVersion")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a SourceVersion, got {row}"))
                .to_string();
            let targets = row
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
                                        "case {case:?}: expected a version string, got {target}"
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

/// The matrix this surface publishes: `GET /2015-01-01/es/compatibleVersions` with no
/// domain named, which is the whole published matrix.
async fn legacy_matrix(router: &MultiServiceRouter, case: &str) -> Vec<(String, Vec<String>)> {
    let answer = call_in(
        router,
        REGION,
        "GET",
        "/2015-01-01/es/compatibleVersions",
        None,
    )
    .await;
    rows(case, &answer, "CompatibleElasticsearchVersions")
}

/// The same matrix as the 2021-01-01 surface publishes it:
/// `GET /2021-01-01/opensearch/compatibleVersions`.
async fn modern_matrix(router: &MultiServiceRouter, case: &str) -> Vec<(String, Vec<String>)> {
    let answer = call_in(
        router,
        REGION,
        "GET",
        "/2021-01-01/opensearch/compatibleVersions",
        None,
    )
    .await;
    rows(case, &answer, "CompatibleVersions")
}

/// The targets of the row whose source is `source`, or `None` when the matrix carries no
/// row for it.
fn row_for(matrix: &[(String, Vec<String>)], source: &str) -> Option<Vec<String>> {
    matrix
        .iter()
        .find(|(served, _)| served == source)
        .map(|(_, targets)| targets.clone())
}

/// One hand-written row of the tail of the published matrix: the source release in this
/// surface's spelling and the releases ONE upgrade reaches from it.
///
/// Source: the service's own published engine-release catalog — the 2021-01-01 surface's
/// `state::SUPPORTED_ENGINE_VERSIONS`, the ONE statement of which releases it runs, whose
/// current line is the OpenSearch 3 one. Written out rather than derived so a catalog that
/// stops short of the release it currently runs fails here. The rows span the class the
/// rule covers: the end of the legacy Elasticsearch line (which crosses onto the first
/// OpenSearch line), the middle and the end of the line before the current one, every
/// release of the current line, and its terminal row.
const TAIL_ROWS: [(&str, &[&str]); 7] = [
    (
        "7.10",
        &[
            "OpenSearch_1.0",
            "OpenSearch_1.1",
            "OpenSearch_1.2",
            "OpenSearch_1.3",
        ],
    ),
    ("OpenSearch_2.17", &["OpenSearch_2.19"]),
    (
        "OpenSearch_2.19",
        &[
            "OpenSearch_3.1",
            "OpenSearch_3.3",
            "OpenSearch_3.5",
            "OpenSearch_3.7",
            "OpenSearch_3.9",
        ],
    ),
    (
        "OpenSearch_3.1",
        &[
            "OpenSearch_3.3",
            "OpenSearch_3.5",
            "OpenSearch_3.7",
            "OpenSearch_3.9",
        ],
    ),
    (
        "OpenSearch_3.3",
        &["OpenSearch_3.5", "OpenSearch_3.7", "OpenSearch_3.9"],
    ),
    ("OpenSearch_3.5", &["OpenSearch_3.7", "OpenSearch_3.9"]),
    ("OpenSearch_3.7", &["OpenSearch_3.9"]),
];

/// The newest release the service publishes, from that same catalog: the source of no
/// upgrade, so it carries no row of its own, and the end of every upgrade path.
const NEWEST_PUBLISHED: &str = "OpenSearch_3.9";

/// RULE: every published release an upgrade may LAND on, from the floor the service offers
/// an upgrade from onwards, is a target of at least one row — so no release the service
/// runs is unreachable — and the matrix reaches nothing the catalog does not publish.
#[tokio::test]
async fn every_published_release_an_upgrade_lands_on_is_a_target_of_the_matrix() {
    let case = "the published matrix";
    let router = both_surfaces();
    let matrix = legacy_matrix(&router, case).await;

    let served: Vec<String> = matrix
        .iter()
        .flat_map(|(_, targets)| targets.iter().cloned())
        .collect();

    // A release older than the floor the service offers an upgrade from has no source row
    // to be reached from, and a release the service offers no upgrade TO is passed through
    // rather than landed on; everything else the catalog publishes must be reachable.
    let floor = published::upgrade_rank(published::UPGRADE_OFFERED_FROM);
    let landable: Vec<&str> = published::SUPPORTED_ENGINE_VERSIONS
        .iter()
        .copied()
        .filter(|release| {
            published::upgrade_rank(release) > floor && published::offers_upgrade_to(release)
        })
        .collect();
    assert!(
        landable.len() > 1,
        "case {case:?}: expected the published catalog to offer more than one upgrade \
         destination, got {landable:?}"
    );

    for release in &landable {
        let spelled = published::legacy_engine_version(release).to_string();
        assert!(
            served.contains(&spelled),
            "case {release:?}: expected a published upgrade destination to be reached by some \
             row of the matrix, got targets {served:?}"
        );
    }

    // And nothing else: every target is a release the catalog publishes, in this surface's
    // spelling of it.
    let publishable: Vec<String> = published::SUPPORTED_ENGINE_VERSIONS
        .iter()
        .map(|release| published::legacy_engine_version(release).to_string())
        .collect();
    for (source, targets) in &matrix {
        for target in targets {
            assert!(
                publishable.contains(target),
                "case {source:?}: expected every target to be a release the service publishes, \
                 got {target:?} among {targets:?}"
            );
        }
    }
}

/// RULE: the tail of the matrix is the published catalog's own tail — each release of the
/// current line reaches the releases of that line ahead of it, the newest one included,
/// and the newest release itself is the source of no upgrade.
#[tokio::test]
async fn the_tail_of_the_matrix_reaches_the_newest_published_release() {
    let case = "the published matrix";
    let router = both_surfaces();
    let matrix = legacy_matrix(&router, case).await;

    for (source, expected) in TAIL_ROWS {
        let targets = row_for(&matrix, source).unwrap_or_else(|| {
            panic!(
                "case {source:?}: expected the matrix to carry a row for a release the service \
                 publishes, got sources {:?}",
                matrix.iter().map(|(served, _)| served).collect::<Vec<_>>()
            )
        });
        assert_eq!(
            targets,
            expected
                .iter()
                .map(|target| (*target).to_string())
                .collect::<Vec<_>>(),
            "case {source:?}: unexpected TargetVersions, got {targets:?}"
        );
    }

    assert!(
        row_for(&matrix, NEWEST_PUBLISHED).is_none(),
        "case {NEWEST_PUBLISHED:?}: expected the newest published release to be the source of no \
         upgrade, got {:?}",
        row_for(&matrix, NEWEST_PUBLISHED)
    );
}

/// RULE: both API versions publish the SAME matrix, each in its own spelling of a release
/// — one catalog of engine releases behind two surfaces — so a planner reading either one
/// is told the same upgrade paths.
#[tokio::test]
async fn both_surfaces_publish_the_same_matrix() {
    let case = "both surfaces";
    let router = both_surfaces();
    let legacy = legacy_matrix(&router, case).await;
    let modern = modern_matrix(&router, case).await;

    // The modern surface spells an Elasticsearch release with its engine name, this one
    // without it, so the modern matrix is read through that spelling to compare.
    let projected: Vec<(String, Vec<String>)> = modern
        .iter()
        .map(|(source, targets)| {
            (
                published::legacy_engine_version(source).to_string(),
                targets
                    .iter()
                    .map(|target| published::legacy_engine_version(target).to_string())
                    .collect(),
            )
        })
        .collect();

    for (source, targets) in &projected {
        let served = row_for(&legacy, source).unwrap_or_else(|| {
            panic!(
                "case {source:?}: expected this surface to publish the row the other one does, \
                 got sources {:?}",
                legacy.iter().map(|(served, _)| served).collect::<Vec<_>>()
            )
        });
        assert_eq!(
            served, *targets,
            "case {source:?}: expected both surfaces to publish the same targets, got {served:?} \
             here against {targets:?} there"
        );
    }
    assert_eq!(
        legacy.len(),
        projected.len(),
        "case {case:?}: expected both surfaces to publish the same number of rows, got {} here \
         against {} there",
        legacy.len(),
        projected.len()
    );
}
