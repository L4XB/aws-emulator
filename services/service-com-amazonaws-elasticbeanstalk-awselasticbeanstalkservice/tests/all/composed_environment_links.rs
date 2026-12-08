// SPDX-License-Identifier: CC0-1.0

//! An environment manifest's `EnvironmentLinks` are WIRED UP by the composition.
//!
//! The rule under test: "optionally can specify environment links to create"
//! (`ComposeEnvironments$VersionLabels`), and a link is "defined in the
//! environment's manifest" — so the environment a manifest is composed into reports
//! one `EnvironmentLink` per link the manifest declares, carrying the caller's own
//! `LinkName` and the `EnvironmentName` it links to, with a target ending in the `+`
//! a `GroupName` completes completed by that same group. The links are on the
//! STORED record, so a `DescribeEnvironments` taken afterwards reports them exactly
//! as the composition answered them. The launch that reads the same manifest for its
//! own name, `CreateEnvironment`, belongs to no group and so reports no link.
//!
//! The rows span what a manifest can declare: one link, several links, a link whose
//! target is a plain environment name, one whose target ends in the `+` a group name
//! completes, and a manifest that declares none.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
    WORKER_TIER_TYPE,
};
use crate::harness::{wait_for_described_environment, Answer, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group the composition names, which completes a target ending in the
/// placeholder.
const GROUP_NAME: &str = "dev";

/// The link name a manifest declares, as Elastic Beanstalk's environment-manifest
/// reference writes one: the caller's own name for the connection.
const LINK_NAME: &str = "WORKERQUEUE";

/// The web tier and the worker tier, as a manifest's `EnvironmentTier` declares
/// them.
const WEB_SERVER_TIER: Option<(&str, &str)> = Some((
    eb::state::TIER_NAME_WEB_SERVER,
    eb::state::TIER_TYPE_STANDARD,
));
/// See [`WEB_SERVER_TIER`].
const WORKER_TIER: Option<(&str, &str)> = Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE));

/// One row: the version label whose manifest declares the links, the
/// `EnvironmentName` that manifest declares, the environment it is composed into
/// once the group has completed the name, the tier it declares, the links it
/// declares as the manifest writes them, and the links the composed environment
/// must then report — written out rather than recomputed.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    environment_name: &'static str,
    tier: Option<(&'static str, &'static str)>,
    links: &'static [(&'static str, &'static str)],
    wired: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one link whose target a group completes",
            version_label: "cel-v-front",
            manifest_name: "cel-front+",
            environment_name: "cel-front-dev",
            tier: WEB_SERVER_TIER,
            links: &[(LINK_NAME, "cel-worker+")],
            wired: &[(LINK_NAME, "cel-worker-dev")],
        },
        Row {
            case: "one link whose target is a plain environment name",
            version_label: "cel-v-api",
            manifest_name: "cel-api",
            environment_name: "cel-api",
            tier: WEB_SERVER_TIER,
            links: &[(LINK_NAME, "cel-worker")],
            wired: &[(LINK_NAME, "cel-worker")],
        },
        Row {
            case: "several links at once",
            version_label: "cel-v-hub",
            manifest_name: "cel-hub",
            environment_name: "cel-hub",
            tier: WORKER_TIER,
            links: &[(LINK_NAME, "cel-worker"), ("CACHE", "cel-cache+")],
            wired: &[(LINK_NAME, "cel-worker"), ("CACHE", "cel-cache-dev")],
        },
        Row {
            case: "a manifest that declares no link",
            version_label: "cel-v-plain",
            manifest_name: "cel-plain",
            environment_name: "cel-plain",
            tier: None,
            links: &[],
            wired: &[],
        },
    ]
}

/// The links an `EnvironmentDescription` reports, as `(LinkName,
/// EnvironmentName)` pairs.
fn links_of(environment: &Answer) -> Vec<(String, String)> {
    environment
        .elements_at("EnvironmentLinks/member")
        .iter()
        .map(|link| {
            (
                link.value("LinkName").unwrap_or_default().to_string(),
                link.value("EnvironmentName").unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The pairs a row expects, in the shape [`links_of`] reports them.
fn expected_links(row: &Row) -> Vec<(String, String)> {
    row.wired
        .iter()
        .map(|(link_name, target)| ((*link_name).to_string(), (*target).to_string()))
        .collect()
}

/// RULE: the composition wires up every link its manifest declares, while the
/// launch that reads the same manifest wires up none.
#[tokio::test]
async fn a_manifests_links_are_wired_up_by_the_composition() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();

    for row in rows() {
        let case = row.case;
        given_version(
            &emulator,
            case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.manifest_name, Some(&stack), row.tier, &[], row.links),
            )],
        )
        .await;

        // The composition reads the manifest's links and reports them on the
        // environment it composed.
        let composed = compose(&emulator, Some(GROUP_NAME), &[row.version_label]).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
            composed.status, composed.body
        );
        assert_eq!(
            composed_environment_names(&composed),
            vec![row.environment_name.to_string()],
            "case {case:?}: expected the composed environment {:?}, got body {}",
            row.environment_name,
            composed.body
        );
        let answered = composed
            .elements_at("Environments/member")
            .first()
            .map(links_of)
            .unwrap_or_default();
        assert_eq!(
            answered,
            expected_links(&row),
            "case {case:?}: expected the manifest's links {:?}, got {answered:?} and body {}",
            expected_links(&row),
            composed.body
        );
        // And they are on the STORED record, which is what a later read reports.
        let described =
            wait_for_described_environment(&emulator, case, row.environment_name).await;
        assert_eq!(
            links_of(&described),
            expected_links(&row),
            "case {case:?}: the stored environment must carry the manifest's links, got {:?} \
             and body {}",
            links_of(&described),
            described.body
        );

        // The launch that takes its definition from the same manifest reports no
        // link: the environment it creates belongs to no group.
        let environment_name = format!("{}-launched", row.manifest_name.trim_end_matches('+'));
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", environment_name.as_str()),
                    ("VersionLabel", row.version_label),
                    ("SolutionStackName", &stack),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        assert!(
            links_of(&launched).is_empty(),
            "case {case:?}: a launch reports no link, got {:?} and body {}",
            links_of(&launched),
            launched.body
        );
        let described = wait_for_described_environment(&emulator, case, &environment_name).await;
        assert!(
            links_of(&described).is_empty(),
            "case {case:?}: the stored environment reports no link, got {:?} and body {}",
            links_of(&described),
            described.body
        );
    }
}
