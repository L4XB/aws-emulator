// SPDX-License-Identifier: CC0-1.0

//! A deployment that FAILS on the instances, over the service's own HTTP
//! surface.
//!
//! RULE: a deployment of an application version whose source bundle was
//! DELIVERED and carries nothing the platform can deploy fails on the
//! environment's instances: `UpdateEnvironment` accepts it and reports
//! `Updating`, nothing of it reaches the instances, and the environment settles
//! back to `Ready` still RUNNING and REPORTING the release it was running —
//! which goes on answering the published address with its own content — while
//! the environment reports the degraded health such a deployment leaves it in
//! and `DescribeEvents` carries the sentence Elastic Beanstalk logs for a
//! deployment that did not land, with `ERROR` severity.
//!
//! The rows span what "nothing the platform can deploy" generalises over: a
//! source bundle that is not an archive at all, one that is an archive carrying
//! no file, and — as the CONTROL that says the rule is about the bundle and not
//! about the call — a bundle carrying a runnable application, whose deployment
//! lands and replaces what the address answers with.
//!
//! The pre-processing of such a bundle is a different question and is not what
//! this is about: `Process` validates the two files it names inside the bundle,
//! so a bundle carrying neither settles `Processed` all the same — which is what
//! the rows below check before deploying, so what each deployment then does is
//! the deployment's own doing.
//!
//! The bundle, its probe server, the upload and the launch are
//! `running_application_process.rs`'s, which owns one copy of each in this same
//! test binary.

use crate::application_version_processing::zip_of;
use crate::harness::{wait_for_status, wait_for_version_status, Answer, Emulator};
use crate::running_application_process::{answered, launched, published, APPLICATION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The environment every row deploys over.
const ENVIRONMENT: &str = "deploy-failing";

/// The release that environment is launched on, which every failed deployment
/// must leave running.
const GOOD_VERSION: &str = "v-failing-good";

/// What the probe application answers a request at its root.
const APPLICATION_ANSWERED: u16 = 200;

/// One deployment: the version label it carries, the source bundle that version
/// was created from, and whether the deployment lands.
struct Row {
    case: &'static str,
    version_label: &'static str,
    /// The bytes uploaded as that version's source bundle.
    bundle: Vec<u8>,
    /// Whether the deployment reaches the instances at all.
    lands: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a source bundle that is not an archive at all",
            version_label: "v-failing-not-an-archive",
            bundle: b"#!/bin/sh\necho this is not a zip archive\n".to_vec(),
            lands: false,
        },
        Row {
            case: "an archive carrying no file",
            version_label: "v-failing-empty-archive",
            bundle: zip_of(&[]),
            lands: false,
        },
        Row {
            case: "the control: a bundle carrying a runnable application",
            version_label: "v-failing-control",
            // Written by the shared publisher below, which uploads the probe.
            bundle: Vec::new(),
            lands: true,
        },
    ]
}

/// The sentence Elastic Beanstalk logs for a deployment that did not land, read
/// off the crate so the expectation cannot drift from what the service records.
fn failure_event() -> &'static str {
    eb::state::DEPLOYMENT_FAILED_EVENT
}

/// Create the version `version_label` from the source bundle `bundle`, asking for
/// the pre-processing a client asks for, and wait for the status it settles in.
async fn given_version(emulator: &Emulator, case: &str, version_label: &str, bundle: &[u8]) {
    let bucket = format!("eb-failing-bundles-{version_label}");
    let key = format!("bundles/{version_label}");
    emulator.put_object(&bucket, &key, bundle).await;
    let created = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", APPLICATION),
                ("VersionLabel", version_label),
                ("SourceBundle.S3Bucket", &bucket),
                ("SourceBundle.S3Key", &key),
                ("Process", "true"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
        created.status, created.body
    );
    // A bundle carrying none of the files pre-processing validates passes it, so
    // the version this suite deploys is one a client may deploy.
    wait_for_version_status(
        emulator,
        case,
        APPLICATION,
        version_label,
        eb::state::VERSION_STATUS_PROCESSED,
    )
    .await;
}

/// What `DescribeEnvironments` reports for the environment: its status, the
/// version label it reports running, and its health.
async fn described(emulator: &Emulator, case: &str) -> (String, String, String) {
    let answer = emulator
        .call(
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", ENVIRONMENT)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        answer.status, answer.body
    );
    (
        answer
            .value("Environments/member/Status")
            .unwrap_or_default()
            .to_string(),
        answer
            .value("Environments/member/VersionLabel")
            .unwrap_or_default()
            .to_string(),
        answer
            .value("Environments/member/Health")
            .unwrap_or_default()
            .to_string(),
    )
}

/// The `(Message, Severity)` of every event `DescribeEvents` reports for the
/// environment.
async fn logged(emulator: &Emulator, case: &str) -> Vec<(String, String)> {
    let described = emulator
        .call("DescribeEvents", &[("EnvironmentName", ENVIRONMENT)])
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEvents, got {} and body {}",
        described.status, described.body
    );
    described
        .elements_at("Events/member")
        .into_iter()
        .map(|event| {
            (
                event.value("Message").unwrap_or_default().to_string(),
                event.value("Severity").unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// How many times the failure event has been logged so far.
async fn failures_logged(emulator: &Emulator, case: &str) -> usize {
    logged(emulator, case)
        .await
        .into_iter()
        .filter(|(message, severity)| {
            message == failure_event() && severity == eb::state::SEVERITY_ERROR
        })
        .count()
}

/// The boot identity the probe reports, which is minted once per process: what
/// says WHICH release answered.
fn boot_of(answer: &Answer, case: &str) -> String {
    let reported: serde_json::Value = serde_json::from_str(&answer.body).unwrap_or_else(|failure| {
        panic!(
            "case {case:?}: expected the probe's report, got {:?} ({failure})",
            answer.body
        )
    });
    reported
        .get("boot")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a boot identity, got {reported}"))
        .to_string()
}

#[tokio::test]
async fn a_deployment_of_an_undeployable_bundle_leaves_the_previous_release_serving() {
    let case = "the failed-deploy fixture";
    let emulator = Emulator::with_object_storage();
    published(&emulator, case, GOOD_VERSION, &[]).await;
    launched(&emulator, case, ENVIRONMENT, GOOD_VERSION, &[]).await;
    // The release the environment runs answers its published address, and the
    // process that answered is the one every failed deployment below must leave
    // running.
    let before = answered(&emulator, case, ENVIRONMENT, "/boot").await;
    assert_eq!(
        before.status, APPLICATION_ANSWERED,
        "case {case:?}: expected the launched release to answer, got {} and body {}",
        before.status, before.body
    );
    let serving = boot_of(&before, case);

    let mut failures = failures_logged(&emulator, case).await;
    assert_eq!(
        failures, 0,
        "case {case:?}: nothing has failed to deploy yet, got {:?}",
        logged(&emulator, case).await
    );

    for row in rows() {
        let case = row.case;
        if row.lands {
            published(&emulator, case, row.version_label, &[]).await;
        } else {
            given_version(&emulator, case, row.version_label, &row.bundle).await;
        }

        let deployed = emulator
            .call(
                "UpdateEnvironment",
                &[
                    ("EnvironmentName", ENVIRONMENT),
                    ("VersionLabel", row.version_label),
                ],
            )
            .await;
        assert_eq!(
            deployed.status, 200,
            "case {case:?}: expected the deploy to be ACCEPTED, got {} and body {}",
            deployed.status, deployed.body
        );
        assert_eq!(
            deployed.value("Status"),
            Some(eb::state::STATUS_UPDATING),
            "case {case:?}: expected the accepted deploy to report Updating, got body {}",
            deployed.body
        );
        // The deployment is a change the CLOCK carries out, so the test waits for
        // the CONDITION: the environment available again.
        wait_for_status(&emulator, case, ENVIRONMENT, eb::state::STATUS_READY).await;

        let (status, version_label, health) = described(&emulator, case).await;
        assert_eq!(
            status,
            eb::state::STATUS_READY,
            "case {case:?}: expected the environment to settle Ready, got {status:?}"
        );
        let answer = answered(&emulator, case, ENVIRONMENT, "/boot").await;
        assert_eq!(
            answer.status, APPLICATION_ANSWERED,
            "case {case:?}: expected the address to keep being answered, got {} and body {}",
            answer.status, answer.body
        );
        if row.lands {
            // The CONTROL: a deployable bundle lands, so the environment reports
            // the release the call named and a NEW process answers the address.
            assert_eq!(
                version_label, row.version_label,
                "case {case:?}: expected the landed release to be reported"
            );
            assert_ne!(
                boot_of(&answer, case),
                serving,
                "case {case:?}: expected the landed release to replace the process serving the \
                 address, got body {}",
                answer.body
            );
            assert_eq!(
                failures_logged(&emulator, case).await,
                failures,
                "case {case:?}: a deployment that landed records no failure, got {:?}",
                logged(&emulator, case).await
            );
            continue;
        }
        // The release the instances were running is the one the environment
        // reports, and the process running it is the one still answering: the
        // deployment reached neither.
        assert_eq!(
            version_label, GOOD_VERSION,
            "case {case:?}: expected the previous release to be reported after the failed \
             deploy, got {version_label:?}"
        );
        assert_eq!(
            boot_of(&answer, case),
            serving,
            "case {case:?}: expected the previous release's own process to go on answering, got \
             body {}",
            answer.body
        );
        // The environment says it is not healthy, and the log says what happened.
        assert_eq!(
            health,
            eb::state::HEALTH_RED,
            "case {case:?}: expected the degraded health a failed deployment leaves, got \
             {health:?}"
        );
        failures += 1;
        assert_eq!(
            failures_logged(&emulator, case).await,
            failures,
            "case {case:?}: expected exactly one ERROR {:?} event per failed deployment, got {:?}",
            failure_event(),
            logged(&emulator, case).await
        );
    }
}
