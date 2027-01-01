// SPDX-License-Identifier: CC0-1.0

//! The `EnvironmentLinks` a manifest declares are CARRIED by the environment the
//! composition launched from that manifest.
//!
//! The rule under test: a link is "defined in the environment's manifest"
//! (`EnvironmentLink`) and is carried by the environment that manifest
//! describes — and a `ComposeEnvironments` call launches one environment per
//! manifest, so each of them reports the links its own manifest declared, with
//! `EnvironmentLink$EnvironmentName` ("the name of the linked environment (the
//! dependency)") as the manifest wrote it. A manifest that declares no link
//! leaves its environment reporting an empty list.
//!
//! The rows span how the manifests can name each other: a link to one
//! environment, a manifest that declares several links, and one that declares
//! none.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// One manifest of the application: the version label whose bundle carries it,
/// the `EnvironmentName` it declares, the links it declares as it writes them,
/// the environment name it is composed under, and the links the composed
/// environment then REPORTS — written out rather than recomputed.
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
            case: "a manifest linking to one environment",
            version_label: "cel-v-front",
            manifest_name: "cel-front",
            links: &[("WORKERQUEUE", "cel-worker")],
            composed_name: "cel-front",
            reported_links: &[("WORKERQUEUE", "cel-worker")],
        },
        Row {
            case: "a manifest linking to two environments",
            version_label: "cel-v-worker",
            manifest_name: "cel-worker",
            links: &[("CACHE", "cel-cache"), ("FRONT", "cel-front")],
            composed_name: "cel-worker",
            reported_links: &[("CACHE", "cel-cache"), ("FRONT", "cel-front")],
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

/// The links `row` expects, as the pairs a read reports them in.
fn expected_links(row: &Row) -> Vec<(String, String)> {
    row.reported_links
        .iter()
        .map(|(link_name, target)| ((*link_name).to_string(), (*target).to_string()))
        .collect()
}

/// RULE: a linked manifest set composes an environment per manifest, each
/// carrying the links its own manifest declared.
#[tokio::test]
async fn a_linked_manifest_set_wires_the_group_together() {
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
    let composed = compose(&emulator, None, &labels).await;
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
    // The composing call itself reports the links of every component it
    // composed.
    for (row, member) in rows.iter().zip(composed.elements_at("Environments/member")) {
        assert_eq!(
            reported_links(&member),
            expected_links(row),
            "case {:?}: unexpected links on the composing call's answer, got body {}",
            row.case,
            composed.body
        );
    }

    // And a read reports them too: the links are on the stored record rather
    // than on the one answer.
    let (environments, described) = described_environments(&emulator, case).await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case {case:?}: expected the application to hold one environment per manifest, got body {}",
        described.body
    );
    for row in &rows {
        let named = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.composed_name)],
            )
            .await;
        let members = named.elements_at("Environments/member");
        let [member] = members.as_slice() else {
            panic!(
                "case {:?}: expected exactly one environment under {:?}, got body {}",
                row.case, row.composed_name, named.body
            );
        };
        assert_eq!(
            reported_links(member),
            expected_links(row),
            "case {:?}: unexpected links read back for {:?}, got body {}",
            row.case,
            row.composed_name,
            named.body
        );
    }
}

/// The `(LinkName, EnvironmentName)` pairs an answer reports, in the order it
/// reported them.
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
