// SPDX-License-Identifier: CC0-1.0

//! A `ComposeEnvironments` call PUBLISHES each composed environment's addresses
//! and TAKES the CNAME prefix its manifest declares.
//!
//! The rule under test: an `EnvironmentDescription` publishes its `CNAME` ("the
//! URL to the CNAME for this environment") and its `EndpointURL` for an
//! environment whose initial deployment has finished, and the composition creates
//! one environment per version label — so each of them publishes both members
//! once it is available, under the CNAME prefix its manifest declares in `CName`,
//! completed by the request's `GroupName` exactly as a declared environment name
//! is. That prefix is then HELD: `CheckDNSAvailability` reports it unavailable
//! after the call, and a later `CreateEnvironment` stating it as its own
//! `CNAMEPrefix` is refused for the environment that holds the name it forms.
//!
//! `published_address_hosts.rs` holds the published-address rule over
//! `CreateEnvironment`, the launch this service performs; what this suite adds is
//! that a composition publishes the same way. The rows span what a manifest can
//! declare: a prefix as written and one a `GroupName` completes.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
};
use crate::harness::{wait_for_described_environment, wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group the composition names, which completes every declared prefix that
/// ends in the placeholder.
const GROUP_NAME: &str = "ops";

/// One component of the group: the version label whose bundle carries its
/// manifest, the `EnvironmentName` and the `CName` that manifest declares as it
/// writes them, the environment name and the prefix those declarations ask for
/// once the group has completed them — written out rather than recomputed.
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
            case: "a prefix the group completes",
            version_label: "cpa-v-group",
            manifest_name: "cpa-group+",
            declared_cname: "cpa-group-live+",
            composed_name: "cpa-group-ops",
            requested_prefix: "cpa-group-live-ops",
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

/// RULE: the composition publishes each environment's addresses and holds every
/// prefix its manifests declared.
#[tokio::test]
async fn a_composition_publishes_its_addresses_and_holds_every_declared_prefix() {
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
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case \"the group\": expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let expected: Vec<String> = rows
        .iter()
        .map(|row| row.composed_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case \"the group\": expected one environment per manifest, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for row in &rows {
        let case = row.case;
        // The published addresses are PROVISIONED identities, so they are
        // reported once the launch the clock owes has finished — the CONDITION
        // this waits on, never a fixed wait.
        wait_for_status(&emulator, case, row.composed_name, eb::state::STATUS_READY).await;
        let described = wait_for_described_environment(&emulator, case, row.composed_name).await;
        for member in ["CNAME", "EndpointURL"] {
            let published = described.value(member).unwrap_or_default();
            assert!(
                !published.is_empty(),
                "case {case:?}: expected the composed environment to publish {member}, got body {}",
                described.body
            );
            crate::lifecycle::assert_published_address(case, member, published);
        }
        // The prefix the environment HOLDS is the one its manifest declared, read
        // off the record it was reserved on.
        let environment_id = described.value("EnvironmentId").unwrap_or_default();
        let held = emulator.reserved_prefix(environment_id).unwrap_or_else(|| {
            panic!("case {case:?}: expected the composition to reserve a CNAME prefix")
        });
        assert_eq!(
            service_common::data_plane_addressing::dns_label(&held),
            service_common::data_plane_addressing::dns_label(row.requested_prefix),
            "case {case:?}: expected the prefix {:?} the manifest declared, got {held:?}",
            row.requested_prefix
        );

        // The prefix is no longer available …
        let after = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", row.requested_prefix)])
            .await;
        assert_eq!(
            after.value("Available"),
            Some("false"),
            "case {case:?}: the prefix {:?} the composition took must not be free, got body {}",
            row.requested_prefix,
            after.body
        );
        // … which a launch stating it as its own prefix is the proof of: a prefix
        // another environment holds is refused.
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
            "case {case:?}: expected the launch to be refused the held prefix {:?}, got {} and \
             body {}",
            row.requested_prefix,
            launched.status,
            launched.body
        );
        assert_eq!(
            launched.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            launched.body
        );
    }
}
