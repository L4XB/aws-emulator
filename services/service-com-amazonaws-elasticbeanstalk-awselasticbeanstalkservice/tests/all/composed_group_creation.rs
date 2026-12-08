// SPDX-License-Identifier: CC0-1.0

//! A `ComposeEnvironments` call CREATES the group: every name and every published
//! CNAME prefix its manifests ask for is taken by the environment composed for it.
//!
//! The rule under test: the composition launches one environment per version label
//! through the one launch this service performs, so each takes the name its manifest
//! declares — a plain name as written, and a name ending in the `+` a `GroupName`
//! completes — and is published under the prefix its manifest declares in `CName`,
//! completed by the same group. Taking a prefix is what makes the name it forms
//! UNAVAILABLE: `CheckDNSAvailability` reports it free before the call and taken
//! after it, and a later `CreateEnvironment` asking for the same name is refused
//! because the composed environment already holds it.
//!
//! The rows span what the manifests can ask for: a plain environment name and one a
//! group completes, a declared prefix as written and one the group completes.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
};
use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group the composition names, completing every manifest name that ends in
/// the placeholder.
const GROUP_NAME: &str = "ops";

/// One manifest of the group: the version label whose source bundle carries it,
/// the `EnvironmentName` and the `CName` it declares as the manifest writes them,
/// and the environment name and prefix those two ask for once the group has
/// completed them — written out rather than recomputed.
struct Manifest {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    declared_cname: &'static str,
    requested_name: &'static str,
    requested_prefix: &'static str,
}

fn manifests() -> Vec<Manifest> {
    vec![
        Manifest {
            case: "a plain name and a prefix as written",
            version_label: "cgc-v-front",
            manifest_name: "cgc-front",
            declared_cname: "cgc-front-live",
            requested_name: "cgc-front",
            requested_prefix: "cgc-front-live",
        },
        Manifest {
            case: "a name and a prefix the group completes",
            version_label: "cgc-v-worker",
            manifest_name: "cgc-worker+",
            declared_cname: "cgc-worker-live+",
            requested_name: "cgc-worker-ops",
            requested_prefix: "cgc-worker-live-ops",
        },
    ]
}

/// An environment manifest declaring `CName` beside everything the shared writer
/// puts in one: `CName` is a member of Elastic Beanstalk's environment-manifest
/// reference, documented beside `EnvironmentName`, so it is written as a
/// top-level mapping key like those.
fn manifest_with_cname(environment_name: &str, declared_cname: &str) -> Vec<u8> {
    let mut text = manifest(environment_name, Some(SOLUTION_STACK.as_str()), None, &[], &[]);
    text.extend_from_slice(format!("CName: {declared_cname}\n").as_bytes());
    text
}

/// What `CheckDNSAvailability` answers for `prefix`.
async fn dns_availability(emulator: &Emulator, case: &str, prefix: &str) -> Answer {
    let checked = emulator
        .call("CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    assert_eq!(
        checked.status, 200,
        "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
        checked.status, checked.body
    );
    checked
}

/// The environments `DescribeEnvironments` reports under `name`, deleted ones
/// included.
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

/// RULE: the call creates every environment of the group and takes the prefixes
/// its manifests declare — and the names it took are no longer free.
#[tokio::test]
async fn a_composition_creates_the_group_and_takes_its_names() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let manifests = manifests();
    for row in &manifests {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest_with_cname(row.manifest_name, row.declared_cname),
            )],
        )
        .await;
        // Nothing holds the prefix this manifest declares before the call.
        let before = dns_availability(&emulator, row.case, row.requested_prefix).await;
        assert_eq!(
            before.value("Available"),
            Some("true"),
            "case {:?}: the declared prefix must be free before the call, got body {}",
            row.case,
            before.body
        );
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
        "case \"the group\": expected the group's environments {expected:?}, got body {}",
        composed.body
    );

    for row in &manifests {
        let case = row.case;
        // The environment exists under the name the manifest asked for …
        wait_for_status(&emulator, case, row.requested_name, eb::state::STATUS_READY).await;
        let described = described_by_name(&emulator, case, row.requested_name).await;
        assert_eq!(
            composed_environment_names(&described),
            vec![row.requested_name.to_string()],
            "case {case:?}: expected an environment under {:?}, got body {}",
            row.requested_name,
            described.body
        );
        // … and it is published under the prefix the manifest declared, which it
        // now HOLDS — as the ADDRESS this emulator answers that prefix's traffic
        // at, the same value `CreateEnvironment` publishes (the composition
        // launches through the one launch this service performs).
        let cname = described
            .elements_at("Environments/member")
            .first()
            .and_then(|environment| environment.value("CNAME").map(str::to_string))
            .unwrap_or_default();
        crate::lifecycle::assert_published_cname(
            case,
            &cname,
            crate::lifecycle::TEST_REGION,
            row.requested_prefix,
        );
        let (_, published) = eb::state::environment_address_parts(&cname).unwrap_or_else(|| {
            panic!("case {case:?}: expected the published CNAME to name a prefix, got {cname:?}")
        });
        assert_eq!(
            published,
            service_common::data_plane_addressing::dns_label(row.requested_prefix),
            "case {case:?}: expected the manifest's prefix {:?} to be published, got {cname:?}",
            row.requested_prefix
        );
        let after = dns_availability(&emulator, case, row.requested_prefix).await;
        assert_eq!(
            after.value("Available"),
            Some("false"),
            "case {case:?}: the prefix the composition took must be held, got body {}",
            after.body
        );
    }

    // What says the composition really took those names: a launch asking for one
    // of them is refused, because the environment the composition created holds
    // it.
    for row in &manifests {
        let case = row.case;
        let refused = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.requested_name),
                    ("SolutionStackName", SOLUTION_STACK.as_str()),
                ],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the name {:?} the composition took must not be free, got {} and \
             body {}",
            row.requested_name,
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            refused.body
        );
    }
}
