// SPDX-License-Identifier: CC0-1.0

//! A `ComposeEnvironments` call PUBLISHES its environments' addresses and TAKES
//! the CNAME prefix each manifest declares.
//!
//! The rule under test: an `EnvironmentDescription` publishes its `CNAME` ("the
//! URL to the CNAME for this environment") for an environment whose initial
//! deployment has finished — and a composition LAUNCHES an environment per
//! manifest, so the prefix a manifest declares in `CName` is TAKEN by the
//! environment composed from it: `CheckDNSAvailability` reports the name it
//! forms unavailable after the call, and a later `CreateEnvironment` stating it
//! as its own `CNAMEPrefix` is refused for the environment holding that name
//! (`DNS name (<cname>) is not available.`).
//!
//! `published_address_hosts.rs` holds the published-address rule over
//! `CreateEnvironment`, the launch this service performs; what this suite adds is
//! that a composition takes the prefix its manifest declared. The rows span what a
//! manifest can declare: a prefix of its own and a second one beside it.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One component of the call: the version label whose bundle carries its
/// manifest, the `EnvironmentName` and the `CName` that manifest declares, the
/// environment name and the prefix those declarations ask for — written out
/// rather than recomputed.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    declared_cname: &'static str,
    composed_name: &'static str,
    requested_prefix: &'static str,
    /// The environment name a later launch tries the prefix with, which has to be
    /// one no manifest of this suite named.
    launched_name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix as written",
            version_label: "cpa-v-declared",
            manifest_name: "cpa-declared",
            declared_cname: "cpa-declared-live",
            composed_name: "cpa-declared",
            requested_prefix: "cpa-declared-live",
            launched_name: "cpa-taker-one",
        },
        Row {
            case: "a second manifest's own prefix",
            version_label: "cpa-v-group",
            manifest_name: "cpa-second",
            declared_cname: "cpa-second-live",
            composed_name: "cpa-second",
            requested_prefix: "cpa-second-live",
            launched_name: "cpa-taker-two",
        },
    ]
}

/// An environment manifest declaring `CName` beside everything the shared writer
/// puts in one: `CName` is a member of Elastic Beanstalk's environment-manifest
/// reference, documented beside `EnvironmentName`, so it is written as a
/// top-level mapping key like those.
fn manifest_with_cname(environment_name: &str, declared_cname: &str, stack: &str) -> Vec<u8> {
    let mut text = manifest(environment_name, Some(stack), None, &[], &[]);
    text.extend_from_slice(format!("CName: {declared_cname}\n").as_bytes());
    text
}

/// RULE: the composition takes every prefix its manifests declared, and the
/// environment it composed publishes the name that prefix forms.
#[tokio::test]
async fn a_composition_takes_the_prefix_its_manifest_declares() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest_with_cname(row.manifest_name, row.declared_cname, &stack),
            )],
        )
        .await;
        // Nothing holds the prefix the manifest declares before the call.
        let before = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", row.requested_prefix)])
            .await;
        assert_eq!(
            before.value("Available"),
            Some("true"),
            "case {:?}: the declared prefix must be free before the call, got body {}",
            row.case,
            before.body
        );
    }

    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, None, &labels).await;
    assert_eq!(
        composed.status, 200,
        "case \"the composition\": expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let expected: Vec<String> = rows
        .iter()
        .map(|row| row.composed_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case \"the composition\": expected one environment per manifest, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for row in &rows {
        let case = row.case;
        // The environment the composition launched answers to the name its
        // manifest declared, and it publishes the CNAME its declared prefix
        // forms once its initial deployment has finished — the CONDITION the read
        // waits on.
        wait_for_status(&emulator, case, row.composed_name, eb::state::STATUS_READY).await;
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.composed_name)],
            )
            .await;
        assert_eq!(
            composed_environment_names(&described),
            vec![row.composed_name.to_string()],
            "case {case:?}: expected an environment under {:?}, got body {}",
            row.composed_name,
            described.body
        );

        // The prefix is no longer available …
        let after = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", row.requested_prefix)])
            .await;
        assert_eq!(
            after.value("Available"),
            Some("false"),
            "case {case:?}: the prefix {:?} the composition took must no longer be free, got body \
             {}",
            row.requested_prefix,
            after.body
        );
        // … which a launch stating it as its own prefix is the proof of: a prefix
        // another environment holds is refused, naming the name it forms.
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.launched_name),
                    ("SolutionStackName", stack.as_str()),
                    ("CNAMEPrefix", row.requested_prefix),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 400,
            "case {case:?}: expected the launch to be refused the taken prefix {:?}, got {} and \
             body {}",
            row.requested_prefix,
            launched.status,
            launched.body
        );
        assert!(
            launched.error_message().starts_with("DNS name ("),
            "case {case:?}: expected the refusal to name the DNS name the prefix forms, got {:?}",
            launched.error_message()
        );
    }
}
