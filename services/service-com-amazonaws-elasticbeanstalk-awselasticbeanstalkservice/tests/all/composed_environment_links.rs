// SPDX-License-Identifier: CC0-1.0

//! The `EnvironmentLinks` a manifest declares are CARRIED by the environment it
//! describes.
//!
//! The rule under test: a link is "defined in the environment's manifest"
//! (`EnvironmentLink`) and is carried by the environment that manifest describes,
//! so a manifest set whose members link to each other composes environments that
//! each report their own links — every link naming the environment its target
//! manifest name asks for once the `GroupName` has completed it. The member is
//! reported for every described environment, as an empty list for one whose
//! manifest declares none.
//!
//! The rows span how the manifests can name each other: a link to a name a
//! `GroupName` completes, a link to a plain name, a manifest that declares
//! several links, and one that declares none.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The group the composition names, which completes every link target that ends
/// in the placeholder.
const GROUP_NAME: &str = "dev";

/// One manifest of the group: the version label whose bundle carries it, the
/// `EnvironmentName` it declares, the links it declares as it writes them, the
/// environment name the group completes its own name to, and the
/// `(LinkName, EnvironmentName)` pairs the composed environment must report —
/// written out rather than recomputed.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    links: &'static [(&'static str, &'static str)],
    composed_name: &'static str,
    reported_links: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest linking to a name the group completes",
            version_label: "cel-v-front",
            manifest_name: "cel-front+",
            links: &[("WORKERQUEUE", "cel-worker+")],
            composed_name: "cel-front-dev",
            reported_links: &[("WORKERQUEUE", "cel-worker-dev")],
        },
        Row {
            case: "a manifest linking to a plain name, and to two environments",
            version_label: "cel-v-worker",
            manifest_name: "cel-worker+",
            links: &[("CACHE", "cel-cache"), ("FRONT", "cel-front+")],
            composed_name: "cel-worker-dev",
            reported_links: &[("CACHE", "cel-cache"), ("FRONT", "cel-front-dev")],
        },
        Row {
            case: "a manifest declaring no link at all",
            version_label: "cel-v-cache",
            manifest_name: "cel-cache",
            links: &[],
            composed_name: "cel-cache",
            reported_links: &[],
        },
    ]
}

/// RULE: a linked manifest set composes one environment per manifest, each
/// carrying the links its own manifest declared.
#[tokio::test]
async fn a_linked_manifest_set_wires_every_environment_it_composes() {
    let case = "a linked manifest set";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.manifest_name, Some(&stack), None, &[], row.links),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let expected: Vec<String> = rows
        .iter()
        .map(|row| row.composed_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case {case:?}: expected one environment per manifest, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );
    for (row, element) in rows.iter().zip(composed.elements_at("Environments/member")) {
        assert_eq!(
            reported_links(&element),
            pairs(row.reported_links),
            "case {:?}: expected the links its manifest declared, got {:?} and body {}",
            row.case,
            reported_links(&element),
            element.body
        );
    }

    // And every read reports them too: the links are carried by the STORED
    // environment, not composed for the answer of the call that created it.
    let (environments, described) = described_environments(&emulator, case).await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case {case:?}: expected the application to hold one environment per manifest, got body {}",
        described.body
    );
    for row in &rows {
        let element = environments
            .iter()
            .find(|element| element.value("EnvironmentName") == Some(row.composed_name))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected {:?} to be described, got body {}",
                    row.case, row.composed_name, described.body
                )
            });
        assert_eq!(
            reported_links(element),
            pairs(row.reported_links),
            "case {:?}: expected the stored environment to carry its manifest's links, got body {}",
            row.case,
            element.body
        );
    }
}

/// The `(LinkName, EnvironmentName)` pairs an environment element reports, in the
/// order it reported them.
fn reported_links(element: &crate::harness::Answer) -> Vec<(String, String)> {
    element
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

/// The row's expected pairs as the comparison above takes them.
fn pairs(declared: &[(&str, &str)]) -> Vec<(String, String)> {
    declared
        .iter()
        .map(|(link_name, environment_name)| {
            ((*link_name).to_string(), (*environment_name).to_string())
        })
        .collect()
}
