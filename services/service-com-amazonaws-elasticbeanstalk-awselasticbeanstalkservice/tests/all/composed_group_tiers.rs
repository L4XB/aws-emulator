// SPDX-License-Identifier: CC0-1.0

//! What a `ComposeEnvironments` call composes for manifests declaring DIFFERENT
//! tiers: one environment per manifest, each in the tier its own manifest
//! declared.
//!
//! The rule under test: "the name of each environment and other required
//! information must be included in the source bundles in an environment
//! manifest named `env.yaml`" — so the tier a manifest's `EnvironmentTier`
//! declares is the tier the environment composed from it runs in, and the
//! components of one application each run in their own: a web-server component
//! beside a worker one. A manifest that declares no tier takes the tier every
//! launch
//! stating none takes, which is the model's own default
//! (`EnvironmentTier$Name` "if the tier is not specified, the default is
//! `WebServer`").
//!
//! The rows span the tier declarations a manifest can carry, by the service's own
//! tier constants: `WebServer`/`Standard`, `Worker`/`SQS/HTTP`, and no declaration
//! at all.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, WORKER_TIER_TYPE,
};
use crate::harness::{Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One component of the call: the version label whose bundle carries its
/// manifest, the tier that manifest declares, the environment name it asks for,
/// and the tier the composed environment then
/// REPORTS — written out rather than recomputed.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    tier: Option<(&'static str, &'static str)>,
    requested_name: &'static str,
    /// `EnvironmentTier$Name` / `$Type` the composed environment reports.
    reported_tier: (&'static str, &'static str),
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a web server component",
            version_label: "cgt-v-front",
            manifest_name: "cgt-front",
            tier: Some((eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD)),
            requested_name: "cgt-front",
            reported_tier: (eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD),
        },
        Row {
            case: "a worker component",
            version_label: "cgt-v-worker",
            manifest_name: "cgt-worker",
            tier: Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE)),
            requested_name: "cgt-worker",
            reported_tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
        },
        Row {
            // A manifest that declares no tier takes the tier every launch
            // stating none takes: the model's own default.
            case: "a component whose manifest declares no tier",
            version_label: "cgt-v-plain",
            manifest_name: "cgt-plain",
            tier: None,
            requested_name: "cgt-plain",
            reported_tier: (eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD),
        },
    ]
}

/// RULE: a manifest set spanning several tiers composes one environment per
/// manifest, each in the tier that manifest declared.
#[tokio::test]
async fn a_multi_tier_manifest_set_composes_one_environment_per_tier() {
    let case = "a manifest set spanning two tiers";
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
                &manifest(row.manifest_name, Some(&stack), row.tier, &[], &[]),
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
        .map(|row| row.requested_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case {case:?}: expected one environment per component, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    // Each component stands under the name its manifest asked for, in the tier
    // that manifest declared.
    for row in &rows {
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.requested_name),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {:?}: expected 200 from DescribeEnvironments, got {} and body {}",
            row.case, described.status, described.body
        );
        let members = described.elements_at("Environments/member");
        let [member] = members.as_slice() else {
            panic!(
                "case {:?}: expected exactly one environment under {:?}, got body {}",
                row.case, row.requested_name, described.body
            );
        };
        assert_eq!(
            (
                member.value("Tier/Name").unwrap_or_default(),
                member.value("Tier/Type").unwrap_or_default(),
            ),
            row.reported_tier,
            "case {:?}: expected the tier the manifest declared, got body {}",
            row.case,
            described.body
        );
    }
    // And the application holds exactly those environments: one per manifest.
    let (environments, described) = described_environments(&emulator, case).await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case {case:?}: expected the application to hold one environment per component, got body \
         {}",
        described.body
    );
}
