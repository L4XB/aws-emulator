// SPDX-License-Identifier: CC0-1.0

//! After a `ComposeEnvironments` call there IS a group to tear down.
//!
//! The rule under test: the composition creates one environment per version
//! label, under the name that label's manifest asks for, so the teardown a client
//! runs after it finds every one of them — `TerminateEnvironment` addressed by
//! that name is served and takes the environment to its terminal status, and a
//! second teardown of the same name is refused with the service's own not-found
//! statement, exactly as it is for a name nothing ever created.
//!
//! The rows span how such a teardown addresses what was composed: a plain
//! environment name a manifest declared, and a name the request's `GroupName`
//! completed.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group the composition names.
const GROUP_NAME: &str = "ops";

/// The manifests the composition names, and the environment each one asks for
/// once the group has completed its name — written out rather than recomputed.
const MANIFESTS: [(&str, &str, &str); 2] = [
    ("cgx-v-front", "cgx-front", "cgx-front"),
    ("cgx-v-worker", "cgx-worker+", "cgx-worker-ops"),
];

/// RULE: the group the manifests describe exists, so every call that tears one
/// of them down is served — and only a SECOND teardown of the same name is
/// refused for the environment it named.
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

    let labels: Vec<&str> = MANIFESTS.iter().map(|(label, _, _)| *label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    // The teardown below has every composed environment to find: the composition
    // answered one per manifest.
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
        // An environment that has just been composed is still taking the launch
        // the clock owes it; the teardown waits for it to be available for an
        // action rather than waiting out a span.
        wait_for_status(&emulator, case, requested_name, eb::state::STATUS_READY).await;
        let terminated = emulator
            .call(
                "TerminateEnvironment",
                &[
                    ("EnvironmentName", requested_name),
                    ("TerminateResources", "true"),
                ],
            )
            .await;
        assert_eq!(
            terminated.status, 200,
            "case {case:?}: expected the composed environment {requested_name:?} to be torn \
             down, got {} and body {}",
            terminated.status, terminated.body
        );
        wait_for_status(
            &emulator,
            case,
            requested_name,
            eb::state::STATUS_TERMINATED,
        )
        .await;

        // A second teardown of the same name finds nothing left to tear down: the
        // environment it named is no longer in a state one can be terminated
        // from. And `RestartAppServer`, the other call a client reaches for after
        // a compose, finds the terminated environment ABSENT: an operation that
        // acts on a RUNNING environment words that in the service's shared
        // not-found template. Both sentences are written out here rather than
        // imported, so a change to the handlers' wording fails this suite instead
        // of moving with it.
        let rows: [(&str, String); 2] = [
            (
                "TerminateEnvironment",
                format!(
                    "Environment {requested_name} is not in a state from which it can be \
                     terminated."
                ),
            ),
            (
                "RestartAppServer",
                format!("No Environment found for EnvironmentName = '{requested_name}'."),
            ),
        ];
        for (action, expected) in rows {
            let row = format!("{action} for {requested_name:?} after the teardown");
            let refused = emulator
                .call(action, &[("EnvironmentName", requested_name)])
                .await;
            assert_eq!(
                refused.status, 400,
                "case {row:?}: expected HTTP 400, got {} and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {row:?}: expected InvalidParameterValue, got body {}",
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                expected,
                "case {row:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
        }
    }
}
