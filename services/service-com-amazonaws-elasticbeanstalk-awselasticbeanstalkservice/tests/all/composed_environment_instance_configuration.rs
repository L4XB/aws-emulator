// SPDX-License-Identifier: CC0-1.0

//! What a `ComposeEnvironments` call LEAVES BEHIND for every version label it
//! names: an environment whose INSTANCES run what that label's manifest
//! configured.
//!
//! The rule under test: the composition launches an environment for a requested
//! version label whose bundle carries an environment manifest, so whatever that
//! manifest's `OptionSettings` configure for the instances of the environment it
//! describes — the instance type its
//! `aws:autoscaling:launchconfiguration` / `InstanceType` names, or the default
//! the platform version publishes for a manifest that names none — configures
//! the instances it leaves behind: `DescribeInstancesHealth` addressed by the
//! name the manifest asked for reports them, each running the type the
//! environment's own configuration set resolves that option to.
//!
//! What this suite adds to the composition's own coverage: `composed_environments`
//! and `composed_group_creation` pin that a call composes one environment per
//! manifest and takes its names, `composed_group_tiers` pins the tier each is
//! composed in and `composed_launch_failure` pins the launch a manifest with no
//! instance profile cannot have. None of them reads INSTANCES, so none of them
//! says what capacity a composition leaves behind — which is what a client
//! waiting on a composed set of environments acts on. The resolved option value every row is
//! measured against is read over the WIRE from the environment's own
//! configuration set, so nothing here restates a published default.
//!
//! The rows span what a manifest can say about its instances: a declared type, a
//! second declared type, and no declaration at all.
//!
//! The manifest this suite writes states both of the launch-configuration options
//! it varies in ONE block of that namespace, which is why it is written here rather
//! than taken from the `composed_environments` suite's writer: that writer states
//! the instance profile in a block of its own, and a second block of the same
//! namespace would be a repeated mapping key the manifest's own pre-processing
//! refuses. The version upload and the composition call are that suite's; the
//! harness (the router, the form encoder, the XML reader and the polls) is
//! `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, APPLICATION,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The namespace that carries the instances' own options and the option in it that
/// names the single instance type an environment runs, as Elastic Beanstalk's
/// published configuration-option reference spells them.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const OPTION_INSTANCE_TYPE: &str = "InstanceType";

/// The option in that same namespace that names the IAM instance profile the
/// environment's instances are given, and the profile every manifest here
/// associates — what a composed launch needs to be provisioned at all.
const OPTION_IAM_INSTANCE_PROFILE: &str = "IamInstanceProfile";
/// See [`OPTION_IAM_INSTANCE_PROFILE`].
const INSTANCE_PROFILE: &str = "eb-ec2-role";

/// An environment manifest, as Elastic Beanstalk's environment-manifest reference
/// lays `env.yaml` out: the configuration-template version, the environment's name,
/// the solution stack to use and the option settings by namespace — here the one
/// namespace whose options this suite varies, so the manifest names each mapping
/// key once.
fn manifest(environment_name: &str, stack: &str, instance_type: Option<&str>) -> Vec<u8> {
    let mut text = String::from("AWSConfigurationTemplateVersion: 1.1.0.0\n");
    text.push_str(&format!("EnvironmentName: {environment_name}\n"));
    text.push_str(&format!("SolutionStack: {stack}\n"));
    text.push_str("OptionSettings:\n");
    text.push_str(&format!("  {LAUNCH_CONFIGURATION}:\n"));
    text.push_str(&format!(
        "    {OPTION_IAM_INSTANCE_PROFILE}: '{INSTANCE_PROFILE}'\n"
    ));
    if let Some(instance_type) = instance_type {
        text.push_str(&format!("    {OPTION_INSTANCE_TYPE}: '{instance_type}'\n"));
    }
    text.into_bytes()
}

/// One component of the call: the version label whose source bundle carries its
/// manifest, the `EnvironmentName` that manifest declares, the name that
/// declaration asks for — written out rather than
/// recomputed — and the instance type the manifest's `OptionSettings` declare,
/// where it declares one at all.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    requested_name: &'static str,
    declared_instance_type: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest declaring an instance type",
            version_label: "ceic-v-front",
            manifest_name: "ceic-front",
            requested_name: "ceic-front",
            declared_instance_type: Some("c5.xlarge"),
        },
        Row {
            case: "a manifest declaring another instance type",
            version_label: "ceic-v-batch",
            manifest_name: "ceic-batch",
            requested_name: "ceic-batch",
            declared_instance_type: Some("t3.small"),
        },
        Row {
            // A manifest that declares no instance type leaves the environment
            // running the platform version's published default, which is read
            // off the environment's own configuration set below rather than
            // written out here.
            case: "a manifest declaring no instance type",
            version_label: "ceic-v-plain",
            manifest_name: "ceic-plain",
            requested_name: "ceic-plain",
            declared_instance_type: None,
        },
    ]
}

/// The value the environment `environment_name`'s own configuration set resolves
/// `aws:autoscaling:launchconfiguration` / `InstanceType` to, read over the wire.
async fn resolved_instance_type(emulator: &Emulator, case: &str, environment_name: &str) -> String {
    let settings = emulator
        .call(
            "DescribeConfigurationSettings",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment_name),
            ],
        )
        .await;
    assert_eq!(
        settings.status, 200,
        "case {case:?}: expected 200 from DescribeConfigurationSettings, got {} and body {}",
        settings.status, settings.body
    );
    let option = settings
        .elements_at("ConfigurationSettings/member/OptionSettings/member")
        .into_iter()
        .find(|option| {
            option.value("Namespace") == Some(LAUNCH_CONFIGURATION)
                && option.value("OptionName") == Some(OPTION_INSTANCE_TYPE)
        });
    let option = option.unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the configuration set of {environment_name:?} to carry \
             {LAUNCH_CONFIGURATION}/{OPTION_INSTANCE_TYPE}, got body {}",
            settings.body
        )
    });
    option
        .value("Value")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a value in force for the instance type of \
                 {environment_name:?}, got body {}",
                settings.body
            )
        })
        .to_string()
}

/// RULE: every manifest-bearing version label a composition names leaves an
/// environment behind whose instances run what that manifest configured.
#[tokio::test]
async fn a_composition_leaves_the_instances_its_manifest_configured() {
    let case = "the composed environments";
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
                &manifest(row.manifest_name, &stack, row.declared_instance_type),
            )],
        )
        .await;
    }

    // ONE call over every label, so the components are composed as a client
    // composes them.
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
        "case {case:?}: expected one environment per version label, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for row in &rows {
        let case = row.case;
        // The name the manifest asked for answers to the composed environment …
        wait_for_status(&emulator, case, row.requested_name, eb::state::STATUS_READY).await;
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.requested_name)],
            )
            .await;
        assert_eq!(
            composed_environment_names(&described),
            vec![row.requested_name.to_string()],
            "case {case:?}: expected an environment under {:?}, got {:?} and body {}",
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );

        // … and a read of its instances reports the capacity the composition
        // provisioned, each instance running the type the environment's own
        // configuration set resolves the option to. A manifest that declared one
        // resolves to exactly that type.
        let resolved = resolved_instance_type(&emulator, case, row.requested_name).await;
        if let Some(declared) = row.declared_instance_type {
            assert_eq!(
                resolved, declared,
                "case {case:?}: expected the manifest's own instance type to be in force, got \
                 {resolved:?}"
            );
        }
        let health = emulator
            .call(
                "DescribeInstancesHealth",
                &[
                    ("EnvironmentName", row.requested_name),
                    ("AttributeNames.member.1", OPTION_INSTANCE_TYPE),
                ],
            )
            .await;
        assert_eq!(
            health.status, 200,
            "case {case:?}: expected HTTP 200 from DescribeInstancesHealth, got {} and body {}",
            health.status, health.body
        );
        let running = health.values_at("InstanceHealthList/member/InstanceType");
        assert!(
            !running.is_empty(),
            "case {case:?}: expected the composed environment {:?} to run instances, got body {}",
            row.requested_name,
            health.body
        );
        for reported in &running {
            assert_eq!(
                *reported, resolved,
                "case {case:?}: expected every instance of {:?} to run {resolved:?}, got \
                 {running:?}",
                row.requested_name
            );
        }
    }
}
