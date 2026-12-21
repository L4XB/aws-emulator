// SPDX-License-Identifier: CC0-1.0

//! A `ComposeEnvironments` call creates the GROUP its manifests ask for, and
//! takes every name they declare.
//!
//! The rule under test: the composition launches one environment per version
//! label, under the name that label's manifest asks for — a name the manifest
//! declares as written, and one ending in the `+` the request's `GroupName`
//! completes. Each name is then TAKEN: a `CreateEnvironment` asking for one of
//! them is refused for a name another environment already holds (`Environment
//! <name> already exists.`), which is what says the composition took it.
//!
//! The rows span what the manifests can ask for: a plain environment name and one
//! a group completes.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
};
use crate::harness::{Answer, Emulator, SOLUTION_STACK};

/// The group the composition names, which would complete every manifest name that
/// ends in the placeholder.
const GROUP_NAME: &str = "ops";

/// One manifest of the group: the version label whose source bundle carries it,
/// the `EnvironmentName` it declares as the manifest writes it, and the name that
/// declaration asks for once the group has completed it — written out rather than
/// recomputed.
struct Manifest {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    requested_name: &'static str,
}

fn manifests() -> Vec<Manifest> {
    vec![
        Manifest {
            case: "a plain name as written",
            version_label: "cgc-v-front",
            manifest_name: "cgc-front",
            requested_name: "cgc-front",
        },
        Manifest {
            case: "a name the group completes",
            version_label: "cgc-v-worker",
            manifest_name: "cgc-worker+",
            requested_name: "cgc-worker-ops",
        },
    ]
}

/// The environments `DescribeEnvironments` reports under `name`, deleted ones
/// included — so a name nothing answers to is reported as nothing rather than as
/// something merely filtered out.
async fn described_by_name(emulator: &Emulator, case: &str, name: &str) -> Answer {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", name),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
}

/// RULE: the call creates every environment of the group, and every name its
/// manifests asked for is taken afterwards.
#[tokio::test]
async fn a_composition_creates_its_group_and_takes_every_one_of_its_names() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let manifests = manifests();
    for row in &manifests {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.manifest_name, Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = manifests.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case \"the group\": expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let expected: Vec<String> = manifests
        .iter()
        .map(|row| row.requested_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case \"the group\": expected one environment per manifest, got body {}",
        composed.body
    );

    for row in &manifests {
        let case = row.case;
        // An environment answers to the name the manifest asked for …
        let described = described_by_name(&emulator, case, row.requested_name).await;
        assert_eq!(
            composed_environment_names(&described),
            vec![row.requested_name.to_string()],
            "case {case:?}: expected an environment under {:?}, got {:?} and body {}",
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );
        // … and the name is TAKEN, which a launch asking for it is the proof of:
        // a name an environment already holds is refused.
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.requested_name),
                    ("SolutionStackName", stack.as_str()),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 400,
            "case {case:?}: the name {:?} the composition took must not be free, got {} and \
             body {}",
            row.requested_name,
            launched.status,
            launched.body
        );
        let expected = format!("Environment {} already exists.", row.requested_name);
        assert_eq!(
            launched.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            launched.error_message()
        );
    }
}
