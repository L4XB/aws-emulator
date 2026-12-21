// SPDX-License-Identifier: CC0-1.0

//! A composed launch has to HAVE an IAM instance profile for its instances.
//!
//! The rule under test: an environment's instances are given the instance profile
//! its configuration associates with them
//! (`aws:autoscaling:launchconfiguration` / `IamInstanceProfile`, "instance
//! profile that gives the environment's instances the permissions they need"),
//! and the environment manifest is the whole of what configures an environment a
//! composition creates — so a manifest that associates none leaves that launch
//! with no profile at all. The composition is still ACCEPTED and the environment
//! is recorded, and the failure is reported where a client reads the progress of
//! a launch: the environment carries the diagnosis as an `ERROR` event and the
//! clock takes it to its terminal status instead of to `Ready`.
//!
//! The rows span what a manifest can associate: no `IamInstanceProfile` option at
//! all, one whose value is only blanks (which associates none either), and — as
//! the control the rows are measured against — a profile this caller may pass,
//! which reaches `Ready`.
//!
//! The manifest writer this suite varies, the version upload and the composition
//! call are the ones the `composed_environments` suite owns; the harness is
//! `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The namespace and the option that name the IAM instance profile an
/// environment's instances are given, as Elastic Beanstalk's published
/// configuration-option reference spells them.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const IAM_INSTANCE_PROFILE: &str = "IamInstanceProfile";

/// An environment manifest naming `environment_name`, associating the instance
/// profile `instance_profile` where the row declares one at all.
fn manifest(environment_name: &str, stack: &str, instance_profile: Option<&str>) -> Vec<u8> {
    let mut text = String::from("AWSConfigurationTemplateVersion: 1.1.0.0\n");
    text.push_str(&format!("EnvironmentName: {environment_name}\n"));
    text.push_str(&format!("SolutionStack: {stack}\n"));
    if let Some(instance_profile) = instance_profile {
        text.push_str("OptionSettings:\n");
        text.push_str(&format!(
            "  {LAUNCH_CONFIGURATION}:\n    {IAM_INSTANCE_PROFILE}: '{instance_profile}'\n"
        ));
    }
    text.into_bytes()
}

/// One row: the manifest's version label and environment name, the instance
/// profile it associates, and the status the composed environment settles in.
struct Row {
    case: &'static str,
    version_label: &'static str,
    environment_name: &'static str,
    instance_profile: Option<&'static str>,
    settles_in: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest associating no instance profile at all",
            version_label: "clf-v-none",
            environment_name: "clf-none",
            instance_profile: None,
            settles_in: eb::state::STATUS_TERMINATED,
        },
        Row {
            // A setting whose value is only blanks associates no profile either.
            case: "a manifest whose instance profile is blank",
            version_label: "clf-v-blank",
            environment_name: "clf-blank",
            instance_profile: Some("   "),
            settles_in: eb::state::STATUS_TERMINATED,
        },
        Row {
            case: "a manifest associating a profile this caller may pass",
            version_label: "clf-v-profile",
            environment_name: "clf-profile",
            instance_profile: Some("eb-ec2-role"),
            settles_in: eb::state::STATUS_READY,
        },
    ]
}

/// RULE: a composition whose manifest associates no instance profile is accepted
/// and the environment it composed fails to launch, carrying the diagnosis.
#[tokio::test]
async fn a_composed_launch_without_an_instance_profile_fails_to_launch() {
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
                &manifest(row.environment_name, &stack, row.instance_profile),
            )],
        )
        .await;
    }

    for row in &rows {
        let case = row.case;
        let composed = compose(&emulator, None, &[row.version_label]).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: the composition is accepted whatever the launch can be provisioned \
             with, got {} and body {}",
            composed.status, composed.body
        );
        assert_eq!(
            composed_environment_names(&composed),
            vec![row.environment_name.to_string()],
            "case {case:?}: expected the environment its manifest names, got body {}",
            composed.body
        );
        // The CONDITION: the clock settles the launch, either into the terminal
        // status a launch that could not be provisioned reaches or into `Ready`.
        wait_for_status(&emulator, case, row.environment_name, row.settles_in).await;

        let events = emulator
            .call(
                "DescribeEvents",
                &[("EnvironmentName", row.environment_name)],
            )
            .await;
        assert_eq!(
            events.status, 200,
            "case {case:?}: expected 200 from DescribeEvents, got {} and body {}",
            events.status, events.body
        );
        let messages: Vec<String> = events
            .values_at("Events/member/Message")
            .iter()
            // The reader hands back the element's text as the document carries
            // it, so the apostrophes the diagnosis quotes the option name with
            // arrive XML-escaped.
            .map(|message| message.replace("&apos;", "'"))
            .collect();
        let diagnosed = messages
            .iter()
            .any(|message| *message == eb::state::missing_instance_profile_diagnosis());
        assert_eq!(
            diagnosed,
            row.instance_profile_is_absent(),
            "case {case:?}: expected the missing-profile diagnosis to be recorded only for a \
             manifest that associates none, got {messages:?}"
        );
        let failed = messages
            .iter()
            .any(|message| *message == eb::state::LAUNCH_FAILED_EVENT);
        assert_eq!(
            failed,
            row.instance_profile_is_absent(),
            "case {case:?}: expected the failed-launch event only where the launch could not be \
             provisioned, got {messages:?}"
        );
    }
}

impl Row {
    /// Whether this row's manifest associates NO instance profile: one that
    /// declares the option nowhere, and one whose value is only blanks.
    fn instance_profile_is_absent(&self) -> bool {
        self.instance_profile
            .is_none_or(|profile| profile.trim().is_empty())
    }
}
