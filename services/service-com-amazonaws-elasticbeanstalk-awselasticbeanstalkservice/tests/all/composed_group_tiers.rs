// SPDX-License-Identifier: CC0-1.0

//! What a `ComposeEnvironments` call composes for manifests declaring DIFFERENT
//! tiers: one environment in each of them.
//!
//! The rule under test: "create or update a group of environments that each run a
//! separate component of a single application", so the tier a manifest's
//! `EnvironmentTier` declares is the tier the environment composed from it runs —
//! a web-server component beside a worker component, and a manifest declaring no
//! tier at all, which takes the model's own default tier.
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
/// manifest, the tier that manifest declares, the environment name it asks for
/// once the group has completed it, and the `(Name, Type)` the composed
/// environment must report for its tier — the manifest's own, or the model's
/// default for a manifest that declares none.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    tier: Option<(&'static str, &'static str)>,
    requested_name: &'static str,
    reported_tier: (&'static str, &'static str),
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a web server component",
            version_label: "cgt-v-front",
            manifest_name: "cgt-front+",
            tier: Some((eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD)),
            requested_name: "cgt-front-dev",
            reported_tier: (eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD),
        },
        Row {
            case: "a worker component",
            version_label: "cgt-v-worker",
            manifest_name: "cgt-worker+",
            tier: Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE)),
            requested_name: "cgt-worker-dev",
            reported_tier: (eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE),
        },
        Row {
            // A manifest that declares no tier takes the tier every launch
            // stating none takes: the model's own default.
            case: "a component whose manifest declares no tier",
            version_label: "cgt-v-plain",
            manifest_name: "cgt-plain+",
            tier: None,
            requested_name: "cgt-plain-dev",
            reported_tier: (eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD),
        },
    ]
}

/// RULE: a manifest set spanning several tiers composes one environment in each
/// of them, every one running the tier its own manifest declared.
#[tokio::test]
async fn a_multi_tier_manifest_set_composes_one_environment_in_each_tier() {
    let case = "a group spanning two tiers";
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
    let composed = compose(&emulator, Some("dev"), &labels).await;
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

    // Each component exists under the name its own manifest asked for, running
    // the tier that manifest declared.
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
        assert_eq!(
            composed_environment_names(&described),
            vec![row.requested_name.to_string()],
            "case {:?}: expected an environment under {:?}, got {:?} and body {}",
            row.case,
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );
        let (tier_name, tier_type) = row.reported_tier;
        assert_eq!(
            (
                described.value("Environments/member/Tier/Name"),
                described.value("Environments/member/Tier/Type"),
            ),
            (Some(tier_name), Some(tier_type)),
            "case {:?}: expected the tier its manifest declared, got body {}",
            row.case,
            described.body
        );
    }
    let (environments, described) = described_environments(&emulator, case).await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case {case:?}: expected the application to hold one environment per component, got \
         body {}",
        described.body
    );
}
