// SPDX-License-Identifier: CC0-1.0

//! After a `ComposeEnvironments` call there IS a group to tear down.
//!
//! The rule under test: the composition creates one environment per version label,
//! so the teardown a client runs after it finds each of them —
//! `TerminateEnvironment` for a name one of the manifests asked for is served and
//! the environment it names reaches its terminal status, and the same call for a
//! name the composition never created, or for an environment id this service never
//! issued, is refused with the service's own not-found statement for the member the
//! request named.
//!
//! The rows span how the teardown addresses what the composition created: a plain
//! environment name a manifest declared, a name the request's `GroupName`
//! completed, and the environment id the composition itself answered with — plus a
//! termination that also asks for the resources to go.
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

/// The three manifests the composition names, and the environment each one asks
/// for once the group has completed its name — written out rather than
/// recomputed.
const MANIFESTS: [(&str, &str, &str); 3] = [
    ("cgt-v-front", "cgt-front", "cgt-front"),
    ("cgt-v-worker", "cgt-worker+", "cgt-worker-ops"),
    ("cgt-v-cache", "cgt-cache+", "cgt-cache-ops"),
];

/// The service's statement for an identifier no environment answers to, in the
/// template the operations that act on an environment's own lifecycle use: the
/// kind of identifier the request carried, its value, and the account the lookup
/// was made in.
fn no_environment_found(member: &str, value: &str) -> String {
    let kind = member.trim_start_matches("Environment");
    format!(
        "Environment not found with {kind}: {value} in account '{}'",
        crate::lifecycle::account()
    )
}

/// One teardown attempt: the case it stands for, the member the request
/// addresses the environment by, the value of that member, and whatever else the
/// request asks for.
type Teardown<'a> = (&'a str, &'a str, &'a str, &'a [(&'a str, &'a str)]);

/// RULE: every environment the composition created can be terminated, and
/// nothing it did not create can be.
#[tokio::test]
async fn a_composition_leaves_the_group_it_created_to_terminate() {
    let case = "a three-component group";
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

    let labels: Vec<&str> = MANIFESTS
        .iter()
        .map(|(version_label, _, _)| *version_label)
        .collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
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
        "case {case:?}: expected the group's environments {expected:?}, got body {}",
        composed.body
    );
    // The id the composition answered with for the last component, which the
    // teardown addresses that one by: an identifier this service really issued.
    let composed_id = composed
        .elements_at("Environments/member")
        .last()
        .and_then(|environment| environment.value("EnvironmentId").map(str::to_string))
        .unwrap_or_default();
    assert!(
        crate::lifecycle::is_environment_id(&composed_id),
        "case {case:?}: expected the composition to answer an environment id, got \
         {composed_id:?} and body {}",
        composed.body
    );
    for (_, _, requested_name) in MANIFESTS {
        wait_for_status(&emulator, case, requested_name, eb::state::STATUS_READY).await;
    }

    // Each component of the group is terminated through the identifier the client
    // holds for it: the plain name, the name the group completed, and the id the
    // composition answered with.
    let teardowns: [Teardown<'_>; 3] = [
        (
            "the plain name a manifest declared",
            "EnvironmentName",
            MANIFESTS[0].2,
            &[],
        ),
        (
            "the name the group completed",
            "EnvironmentName",
            MANIFESTS[1].2,
            &[("TerminateResources", "true")],
        ),
        (
            "the id the composition answered with",
            "EnvironmentId",
            composed_id.as_str(),
            &[],
        ),
    ];
    for (row, member, value, extra) in teardowns {
        let mut params: Vec<(&str, &str)> = vec![(member, value)];
        params.extend(extra.iter().copied());
        let terminated = emulator.call("TerminateEnvironment", &params).await;
        assert_eq!(
            terminated.status, 200,
            "case {row:?}: expected the composed environment to be terminable, got {} and body \
             {}",
            terminated.status, terminated.body
        );
    }
    for (_, _, requested_name) in MANIFESTS {
        wait_for_status(
            &emulator,
            case,
            requested_name,
            eb::state::STATUS_TERMINATED,
        )
        .await;
    }

    // And nothing the composition did NOT create can be torn down: a name none of
    // its manifests asked for, and an id of the shape this service issues that it
    // never issued.
    for (row, member, value) in [
        (
            "a name no manifest asked for",
            "EnvironmentName",
            "cgt-never-composed",
        ),
        (
            "an environment id of this service's own shape",
            "EnvironmentId",
            "e-cgtexample1",
        ),
    ] {
        let refused = emulator.call("TerminateEnvironment", &[(member, value)]).await;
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
        let expected = no_environment_found(member, value);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {row:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}
