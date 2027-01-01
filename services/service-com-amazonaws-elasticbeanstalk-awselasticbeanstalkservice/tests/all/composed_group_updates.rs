// SPDX-License-Identifier: CC0-1.0

//! `ComposeEnvironments` CREATES OR UPDATES: a composition naming an
//! environment this account already holds DEPLOYS to that environment instead
//! of launching a second one beside it.
//!
//! The rule under test: "create or update a group of environments that each run
//! a separate component of a single application. Takes a list of version labels
//! that specify application source bundles for each of the environments to
//! create or update" — so a label whose manifest declares a name nothing holds
//! launches an environment, and a label whose manifest declares a name an
//! environment already carries deploys the version that label names to THAT
//! environment: the record keeps its `EnvironmentId`, reports the newly
//! composed `VersionLabel`, and the account goes on holding one environment per
//! manifest name rather than two.
//!
//! The rows span what the manifest can ask for: two environment names a
//! composition deploys to, each declared in full.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, APPLICATION,
};
use crate::harness::{wait_for_described_environment, wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One row: the version label the client's own launch runs, a second label whose
/// manifest declares the SAME environment name, and the name that manifest asks
/// for.
struct Row {
    case: &'static str,
    launched_label: &'static str,
    composed_label: &'static str,
    manifest_name: &'static str,
    composed_name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest naming the standing environment",
            launched_label: "cgu-v-plain-1",
            composed_label: "cgu-v-plain-2",
            manifest_name: "cgu-plain",
            composed_name: "cgu-plain",
        },
        Row {
            case: "a second manifest naming its own standing environment",
            launched_label: "cgu-v-group-1",
            composed_label: "cgu-v-group-2",
            manifest_name: "cgu-second",
            composed_name: "cgu-second",
        },
    ]
}

/// RULE: a composition naming a standing environment deploys the version its
/// label names to that very environment.
#[tokio::test]
async fn a_composition_updates_the_standing_environment() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        for version_label in [row.launched_label, row.composed_label] {
            given_version(
                &emulator,
                row.case,
                version_label,
                &[(
                    "env.yaml",
                    &manifest(row.manifest_name, Some(&stack), None, &[], &[]),
                )],
            )
            .await;
        }
    }

    for row in &rows {
        let case = row.case;
        // The environment under that name is the CLIENT's own: it created it
        // through the launch path, on the version it chose.
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.composed_name),
                    ("SolutionStackName", stack.as_str()),
                    ("VersionLabel", row.launched_label),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        let launched_id = launched
            .value("EnvironmentId")
            .unwrap_or_default()
            .to_string();
        // The composition below acts on an environment available for an action,
        // waited FOR rather than waited out.
        wait_for_status(&emulator, case, row.composed_name, eb::state::STATUS_READY).await;

        // A composition naming ANOTHER version whose manifest declares that very
        // environment name deploys that version to it.
        let composed = compose(&emulator, None, &[row.composed_label]).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
            composed.status, composed.body
        );
        assert_eq!(
            composed_environment_names(&composed),
            vec![row.composed_name.to_string()],
            "case {case:?}: expected the standing environment to be reported, got {:?} and body \
             {}",
            composed_environment_names(&composed),
            composed.body
        );
        assert_eq!(
            composed.value("Environments/member/EnvironmentId"),
            Some(launched_id.as_str()),
            "case {case:?}: expected the composition to report the environment the client \
             launched, got body {}",
            composed.body
        );

        // The STORED record is the proof: the client's environment still carries
        // its own id and now runs the version the composition deployed. The
        // deployment settles on the clock, so the version is read once the
        // environment is available for an action again.
        wait_for_status(&emulator, case, row.composed_name, eb::state::STATUS_READY).await;
        let stored = wait_for_described_environment(&emulator, case, row.composed_name).await;
        assert_eq!(
            (
                stored.value("EnvironmentId"),
                stored.value("VersionLabel"),
                stored.value("Status"),
            ),
            (
                Some(launched_id.as_str()),
                Some(row.composed_label),
                Some(eb::state::STATUS_READY),
            ),
            "case {case:?}: expected the standing environment to carry the composed version, got \
             body {}",
            stored.body
        );
    }

    // One environment per row: the composition deployed to the client's own
    // launch rather than launching a second environment under its name.
    let (environments, described) =
        described_environments(&emulator, "the application's environments").await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case \"the application's environments\": expected one environment per row, got {:?} and \
         body {}",
        composed_environment_names(&described),
        described.body
    );
}

/// RULE, within ONE call: two version labels whose manifests declare the SAME
/// environment name name ONE component, so the composition composes one
/// environment out of the first source bundle the request listed for it.
#[tokio::test]
async fn two_components_naming_one_environment_compose_one_environment() {
    let case = "two manifests declaring one environment name";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let labels = ["cgu-v-twin-a", "cgu-v-twin-b"];
    for version_label in labels {
        given_version(
            &emulator,
            case,
            version_label,
            &[(
                "env.yaml",
                &manifest("cgu-twin", Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    let composed = compose(&emulator, None, &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let ids: Vec<&str> = composed.values_at("Environments/member/EnvironmentId");
    assert_eq!(
        ids.len(),
        1,
        "case {case:?}: expected the two labels to compose one environment, got {ids:?} and body \
         {}",
        composed.body
    );
    assert_eq!(
        composed.value("Environments/member/VersionLabel"),
        Some(labels[0]),
        "case {case:?}: expected the first source bundle the request listed to be the one \
         composed, got body {}",
        composed.body
    );

    // And the account holds exactly that one environment under that name.
    let (environments, described) = described_environments(&emulator, case).await;
    assert_eq!(
        composed_environment_names(&described),
        vec!["cgu-twin".to_string()],
        "case {case:?}: expected one environment under the shared name, got {} element(s) and \
         body {}",
        environments.len(),
        described.body
    );
}
