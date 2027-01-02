// SPDX-License-Identifier: CC0-1.0

//! After a `ComposeEnvironments` call the COMPOSED ENVIRONMENTS ARE THERE to
//! tear down.
//!
//! The rule under test: the composition creates one environment per version
//! label it resolves, so the teardown a client runs after it FINDS each of them
//! — `TerminateEnvironment` addressed by the name a manifest asked for is
//! served, and the environment it names then reaches `Terminated`
//! ("Environment is not running"), where before the composition that same call
//! was refused with the service's shared not-found statement.
//!
//! The rows span how such a teardown addresses what the compose created: the
//! environment names the manifests declared, one per component.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The manifests the composition names, and the environment each one asks for —
/// written out rather than recomputed.
const MANIFESTS: [(&str, &str, &str); 2] = [
    ("cgx-v-front", "cgx-front", "cgx-front"),
    ("cgx-v-worker", "cgx-worker", "cgx-worker"),
];

/// RULE: the group the manifests describe EXISTS after the composition, so every
/// call that tears one of them down names an environment the account holds —
/// where the same call before the composition named nothing.
#[tokio::test]
async fn the_composed_group_is_there_to_tear_down() {
    let case = "the composed group's teardown";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    for (version_label, manifest_name, _) in MANIFESTS {
        given_version(
            &emulator,
            case,
            version_label,
            &[(
                "env.yaml",
                &manifest(manifest_name, Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    // BEFORE the composition the teardown finds nothing, worded in the template
    // the calls that act on an environment's own LIFECYCLE answer in: the
    // account-scoped one. The sentence is written out here rather than
    // imported, so a change to the handlers' wording fails this suite instead of
    // moving with it.
    for (_, _, requested_name) in MANIFESTS {
        let expected = format!(
            "Environment not found with Name: {requested_name} in account '{}'",
            crate::lifecycle::account()
        );
        let row = format!("TerminateEnvironment for {requested_name:?} before the compose");
        let refused = emulator
            .call("TerminateEnvironment", &[("EnvironmentName", requested_name)])
            .await;
        assert_eq!(
            refused.status, 400,
            "case {row:?}: expected HTTP 400, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {row:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }

    let labels: Vec<&str> = MANIFESTS.iter().map(|(label, _, _)| *label).collect();
    let composed = compose(&emulator, None, &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let expected: Vec<String> = MANIFESTS
        .iter()
        .map(|(_, _, requested_name)| (*requested_name).to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case {case:?}: expected one composed environment per manifest, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for (_, _, requested_name) in MANIFESTS {
        let row = format!("TerminateEnvironment for {requested_name:?} after the compose");
        // "Ready: Environment is available to have an action performed on it,
        // such as update or terminate" — the condition the teardown waits on,
        // polled rather than slept for.
        wait_for_status(&emulator, &row, requested_name, eb::state::STATUS_READY).await;
        let terminated = emulator
            .call("TerminateEnvironment", &[("EnvironmentName", requested_name)])
            .await;
        assert_eq!(
            terminated.status, 200,
            "case {row:?}: expected HTTP 200, got {} and body {}",
            terminated.status, terminated.body
        );
        assert_eq!(
            terminated.value("EnvironmentName"),
            Some(requested_name),
            "case {row:?}: expected the teardown to name the composed environment, got body {}",
            terminated.body
        );
        wait_for_status(
            &emulator,
            &row,
            requested_name,
            eb::state::STATUS_TERMINATED,
        )
        .await;
    }
}
