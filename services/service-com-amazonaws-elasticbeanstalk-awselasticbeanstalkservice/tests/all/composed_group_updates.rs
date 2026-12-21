// SPDX-License-Identifier: CC0-1.0

//! `ComposeEnvironments` CREATES OR UPDATES: a second composition of one group
//! leaves one environment per manifest, not two.
//!
//! The rule under test: "create or update a group of environments that each run a
//! separate component of a single application" — the environment a component
//! names is the one carrying the name its manifest asks for, so a composition
//! whose manifest names an environment this account already holds acts ON that
//! environment: a component whose version it already runs leaves it as it stands,
//! and a component naming ANOTHER version of the same manifest name deploys that
//! version to it. Either way the account holds exactly one environment per
//! manifest name, whatever order and however often the compositions arrive.
//!
//! The rows span what the manifest can ask for: a plain environment name and one
//! the request's `GroupName` completes.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest,
};
use crate::harness::{wait_for_described_environment, wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group the compositions name.
const GROUP_NAME: &str = "stage";

/// One row: two version labels whose manifests declare the SAME environment name,
/// the name that manifest asks for once the group has completed it, and whether
/// the request names a group at all.
struct Row {
    case: &'static str,
    first_label: &'static str,
    second_label: &'static str,
    manifest_name: &'static str,
    composed_name: &'static str,
    group_name: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain manifest name",
            first_label: "cgu-v-plain-1",
            second_label: "cgu-v-plain-2",
            manifest_name: "cgu-plain",
            composed_name: "cgu-plain",
            group_name: None,
        },
        Row {
            case: "a manifest name the group completes",
            first_label: "cgu-v-group-1",
            second_label: "cgu-v-group-2",
            manifest_name: "cgu-group+",
            composed_name: "cgu-group-stage",
            group_name: Some(GROUP_NAME),
        },
    ]
}

/// The environment id the name `composed_name` answers to, read off the
/// `DescribeEnvironments` path.
async fn environment_id(emulator: &Emulator, case: &str, composed_name: &str) -> String {
    let described = wait_for_described_environment(emulator, case, composed_name).await;
    described
        .value("EnvironmentId")
        .unwrap_or_default()
        .to_string()
}

/// RULE: composing a group twice creates the group once; a component naming
/// another version of the same manifest name deploys it to the environment that
/// name already holds.
#[tokio::test]
async fn a_second_composition_updates_the_group_rather_than_duplicating_it() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        for version_label in [row.first_label, row.second_label] {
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
        // The FIRST composition creates the environment the manifest names.
        let created = compose(&emulator, row.group_name, &[row.first_label]).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from the first ComposeEnvironments, got {} and \
             body {}",
            created.status, created.body
        );
        assert_eq!(
            composed_environment_names(&created),
            vec![row.composed_name.to_string()],
            "case {case:?}: expected the environment its manifest names, got body {}",
            created.body
        );
        let first_id = environment_id(&emulator, case, row.composed_name).await;

        // A SECOND composition naming the very same label composes the same
        // environment: it already runs that version, so the account still holds
        // one environment under that name, with the id the first call minted.
        let again = compose(&emulator, row.group_name, &[row.first_label]).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: expected HTTP 200 from the second ComposeEnvironments, got {} and \
             body {}",
            again.status, again.body
        );
        assert_eq!(
            again.value("Environments/member/EnvironmentId"),
            Some(first_id.as_str()),
            "case {case:?}: expected the standing environment rather than a second one, got \
             body {}",
            again.body
        );
        assert_eq!(
            again.value("Environments/member/VersionLabel"),
            Some(row.first_label),
            "case {case:?}: expected the environment to go on running {:?}, got body {}",
            row.first_label,
            again.body
        );

        // And a composition naming ANOTHER version of the same manifest name
        // deploys that version to the environment that name holds. Before it is
        // READY, though, that environment is in no state to take a deployment:
        // the component is REFUSED with this service's shared statement of that
        // condition rather than having its deployment dropped.
        let too_early = compose(&emulator, row.group_name, &[row.second_label]).await;
        assert_eq!(
            too_early.status, 400,
            "case {case:?}: an environment still launching takes no deployment, got {} and \
             body {}",
            too_early.status, too_early.body
        );
        assert_eq!(
            too_early.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            too_early.body
        );
        let expected = eb::state::environment_invalid_state_message(
            row.composed_name,
            eb::state::STATUS_READY,
        );
        assert_eq!(
            too_early.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            too_early.error_message()
        );
        // And the refused component deployed nothing: the environment still runs
        // the version the first composition launched it on.
        let untouched = wait_for_described_environment(&emulator, case, row.composed_name).await;
        assert_eq!(
            untouched.value("VersionLabel"),
            Some(row.first_label),
            "case {case:?}: a refused component deploys nothing, got body {}",
            untouched.body
        );

        wait_for_status(&emulator, case, row.composed_name, eb::state::STATUS_READY).await;
        let updated = compose(&emulator, row.group_name, &[row.second_label]).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected HTTP 200 from the updating ComposeEnvironments, got {} and \
             body {}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.value("Environments/member/EnvironmentId"),
            Some(first_id.as_str()),
            "case {case:?}: expected the update to act on the standing environment, got body {}",
            updated.body
        );
        assert_eq!(
            updated.value("Environments/member/VersionLabel"),
            Some(row.second_label),
            "case {case:?}: expected the environment to run {:?} after the update, got body {}",
            row.second_label,
            updated.body
        );
        // The STORED record carries the deployment, not just the answer: the
        // environment that name holds is the one the version was deployed to, and
        // it is taking the change the clock owes for it.
        let stored = wait_for_described_environment(&emulator, case, row.composed_name).await;
        assert_eq!(
            (stored.value("EnvironmentId"), stored.value("VersionLabel")),
            (Some(first_id.as_str()), Some(row.second_label)),
            "case {case:?}: the standing environment must carry the deployed version, got body {}",
            stored.body
        );
        assert_eq!(
            stored.value("Status"),
            Some(eb::state::STATUS_UPDATING),
            "case {case:?}: expected the standing environment to be taking the deployment, got \
             body {}",
            stored.body
        );
    }

    // Three compositions per row, and one environment per row to show for them.
    let (environments, described) =
        described_environments(&emulator, "the application's environments").await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case \"the application's environments\": expected one environment per manifest name, \
         got {:?} and body {}",
        composed_environment_names(&described),
        described.body
    );
}

/// RULE, within ONE call: two version labels whose manifests declare the SAME
/// environment name ask for ONE environment, so the composition composes one and
/// reports that one for each label — never two environments under one name.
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
        labels.len(),
        "case {case:?}: expected one report per version label, got {ids:?} and body {}",
        composed.body
    );
    assert_eq!(
        ids.first(),
        ids.last(),
        "case {case:?}: both labels name one environment, so both report one id, got {ids:?}"
    );
    assert_eq!(
        composed_environment_names(&composed),
        vec!["cgu-twin".to_string(), "cgu-twin".to_string()],
        "case {case:?}: expected the one environment the manifests name, got body {}",
        composed.body
    );

    // And the account holds exactly ONE environment under that name.
    let (environments, described) = described_environments(&emulator, case).await;
    assert_eq!(
        environments.len(),
        1,
        "case {case:?}: expected one environment under the shared name, got {:?} and body {}",
        composed_environment_names(&described),
        described.body
    );
}
