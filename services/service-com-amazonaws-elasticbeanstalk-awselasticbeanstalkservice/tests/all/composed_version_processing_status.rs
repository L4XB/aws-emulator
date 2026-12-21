// SPDX-License-Identifier: CC0-1.0

//! What a composition requires of the application version each of its labels
//! names: that the version's PRE-PROCESSING has succeeded.
//!
//! The rule under test: `CreateApplicationVersion$Process` "pre-processes and
//! validates the environment manifest (`env.yaml`) and configuration files in
//! the source bundle", and that manifest is exactly what `ComposeEnvironments`
//! composes an environment out of — so a label naming a version of the named
//! application whose status is anything but the one that says the validation
//! passed carries no validated configuration, and the whole call is refused `400`
//! `ConfigurationValidationException`, with the label the REQUEST carried and the
//! status the STORED version is in quoted back
//! (`eb::state::unprocessed_version_refusal`). Only a successfully pre-processed
//! version is accepted at all — and what the accepted call then composes is the
//! environment its manifest names (`crate::composed_environments`), so the
//! difference the status makes is between a `400` refusal that writes nothing and
//! a served `200` that creates that environment.
//!
//! The table spans the statuses an application version can be in, taken from the
//! service's own `ApplicationVersionStatus` constants rather than written out
//! here: the one a create that asked for no pre-processing leaves (`Unprocessed`),
//! the transient one while the validation runs (`Processing`), the one a bundle
//! that did not pass settles in (`Failed`), and — as the control the rows are
//! measured against — the one that says it passed (`Processed`), which composes.
//! Each row carries its own version label, so the refusal's variable parts are
//! read from the request and from state rather than fixed.
//!
//! Sibling suites own the pieces this one drives the service with: the manifest
//! writer, the application and the composition call are `composed_environments`'s,
//! the archive writer is `application_version_processing`'s, and the router, the
//! form encoder, the XML reader, the upload and the polls are the harness
//! `lifecycle.rs` publishes.

use crate::application_version_processing::zip_of;
use crate::composed_environments::{compose_for, given_application, manifest, APPLICATION};
use crate::harness::{wait_for_version_status, Answer, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The key every source bundle below is uploaded under, in a bucket of its own
/// per version label so no row depends on the order the uploads ran in.
const BUNDLE_KEY: &str = "bundles/bundle.zip";

/// An `env.yaml` that no YAML reader will parse: a flow sequence that is never
/// closed. Pre-processing validates the manifest it finds in the bundle, so a
/// bundle carrying this one settles the version in the status that says the
/// validation did not pass.
const UNPARSABLE_MANIFEST: &[u8] = b"EnvironmentName: [\n";

/// The error the service refuses a composition acting on a version whose
/// pre-processing has not succeeded with: the configuration failure that version
/// is, as the model spells that error's code on the wire.
const CONFIGURATION_VALIDATION: &str = "ConfigurationValidationException";

/// Upload a source bundle carrying `files` and create the version
/// `version_label` of the shared application from it, asking for pre-processing
/// only where `process` says the client asked for it. Answers the create's own
/// report, which carries the status the version starts in.
async fn given_bundled_version(
    emulator: &Emulator,
    case: &str,
    version_label: &str,
    files: &[(&str, &[u8])],
    process: bool,
) -> Answer {
    given_bundled_version_of(emulator, case, APPLICATION, version_label, files, process).await
}

/// [`given_bundled_version`] under `application_name`, which the row composing
/// against another application than the one its version belongs to names.
async fn given_bundled_version_of(
    emulator: &Emulator,
    case: &str,
    application_name: &str,
    version_label: &str,
    files: &[(&str, &[u8])],
    process: bool,
) -> Answer {
    let bucket = format!("eb-processing-bundles-{version_label}");
    emulator
        .put_object(&bucket, BUNDLE_KEY, &zip_of(files))
        .await;
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", application_name),
        ("VersionLabel", version_label),
        ("SourceBundle.S3Bucket", &bucket),
        ("SourceBundle.S3Key", BUNDLE_KEY),
    ];
    if process {
        params.push(("Process", "true"));
    }
    let created = emulator.call("CreateApplicationVersion", &params).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion for {version_label:?}, got {} \
         and body {}",
        created.status, created.body
    );
    created
}

/// Create the application a row composes against, by name.
async fn given_named_application(emulator: &Emulator, case: &str, application_name: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", application_name)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication for {application_name:?}, got {} and \
         body {}",
        created.status, created.body
    );
}

/// The environments the shared application holds, as the elements a read
/// reported them in — so "nothing was composed" is asserted on the STORED
/// records.
async fn held_environments(emulator: &Emulator, case: &str) -> (Vec<Answer>, Answer) {
    let described = emulator
        .call("DescribeEnvironments", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    let environments = described.elements_at("Environments/member");
    (environments, described)
}

/// One row of the table: a version in one of the statuses an application version
/// reaches, and the environment its manifest names where it carries one.
struct Row {
    case: &'static str,
    version_label: &'static str,
    /// The `EnvironmentName` the bundle's manifest declares, or `None` for the
    /// bundle whose manifest does not parse at all.
    environment_name: Option<&'static str>,
    /// Whether the create asked for pre-processing.
    process: bool,
    /// The modelled `ApplicationVersionStatus` the version is in when the
    /// composition is called.
    status: &'static str,
}

/// One row per status the rule generalises over, the statuses named by the
/// service's own constants.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a version whose create asked for no pre-processing",
            version_label: "cvs-unprocessed",
            environment_name: Some("cvs-unprocessed-env"),
            process: false,
            status: eb::state::VERSION_STATUS_UNPROCESSED,
        },
        Row {
            case: "a version whose pre-processing has not finished",
            version_label: "cvs-processing",
            environment_name: Some("cvs-processing-env"),
            process: true,
            status: eb::state::VERSION_STATUS_PROCESSING,
        },
        Row {
            case: "a version whose pre-processing did not pass",
            version_label: "cvs-failed",
            environment_name: None,
            process: true,
            status: eb::state::VERSION_STATUS_FAILED,
        },
    ]
}

/// RULE: every version whose pre-processing has not succeeded is refused, with
/// the status it is actually in named in the refusal, and composes nothing.
#[tokio::test]
async fn a_version_that_is_not_successfully_processed_is_refused() {
    let stack = SOLUTION_STACK.as_str().to_string();
    for row in rows() {
        let case = row.case;
        // One emulator per row: each row asserts that ITS refused composition
        // left the account holding no environment at all.
        let emulator = Emulator::with_object_storage();
        given_application(&emulator, case).await;
        let bundle = match row.environment_name {
            Some(environment_name) => manifest(environment_name, Some(&stack), None, &[], &[]),
            None => UNPARSABLE_MANIFEST.to_vec(),
        };
        let created = given_bundled_version(
            &emulator,
            case,
            row.version_label,
            &[("env.yaml", &bundle)],
            row.process,
        )
        .await;
        let on_the_wire = eb::state::version_status_on_the_wire(row.status);
        if row.status == eb::state::VERSION_STATUS_PROCESSING {
            // The transient status is the one the create itself reports: the
            // validation it started is not finished when the call returns, and
            // the composition below is the client's very next call.
            assert_eq!(
                created.value("ApplicationVersion/Status"),
                Some(on_the_wire.as_str()),
                "case {case:?}: expected the create to report {on_the_wire}, got body {}",
                created.body
            );
        } else {
            // A settled status is waited FOR, never waited out: the row's
            // composition runs once the version reports it.
            wait_for_version_status(&emulator, case, APPLICATION, row.version_label, row.status)
                .await;
        }

        let refused = compose_for(&emulator, APPLICATION, None, &[row.version_label]).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 from ComposeEnvironments, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            CONFIGURATION_VALIDATION,
            "case {case:?}: expected {CONFIGURATION_VALIDATION}, got body {}",
            refused.body
        );
        let expected = eb::state::unprocessed_version_refusal(row.version_label, row.status);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
        let (environments, described) = held_environments(&emulator, case).await;
        assert!(
            environments.is_empty(),
            "case {case:?}: a refused composition composes nothing, got body {}",
            described.body
        );
    }
}

/// The CONTROL the rows above are measured against: the one status that says the
/// manifest and the configuration files in the bundle were read and passed is
/// SERVED rather than refused — and it composes the environment that manifest
/// names, which the account then holds.
#[tokio::test]
async fn a_successfully_processed_version_is_served_and_composes_its_environment() {
    let case = "a successfully pre-processed version";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let environment_name = "cvs-processed-env";
    given_bundled_version(
        &emulator,
        case,
        "cvs-processed",
        &[(
            "env.yaml",
            &manifest(environment_name, Some(&stack), None, &[], &[]),
        )],
        true,
    )
    .await;
    wait_for_version_status(
        &emulator,
        case,
        APPLICATION,
        "cvs-processed",
        eb::state::VERSION_STATUS_PROCESSED,
    )
    .await;

    let composed = compose_for(&emulator, APPLICATION, None, &["cvs-processed"]).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    assert_eq!(
        composed.value("Environments/member/EnvironmentName"),
        Some(environment_name),
        "case {case:?}: expected the environment the manifest names, got body {}",
        composed.body
    );
    let (environments, described) = held_environments(&emulator, case).await;
    assert_eq!(
        environments.len(),
        1,
        "case {case:?}: expected the account to hold the composed environment, got body {}",
        described.body
    );
    // The environment the manifest named is there under its own name.
    let named = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment_name),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    assert_eq!(
        named.values_at("Environments/member/EnvironmentName"),
        vec![environment_name],
        "case {case:?}: expected an environment under {environment_name:?}, got body {}",
        named.body
    );
}

/// A label the named application has NO version for is refused for that — the
/// scoping refusal — even when some OTHER application holds a version under it
/// whose pre-processing has not succeeded: the composition resolves a label
/// against the application the request names before it has any status to judge.
#[tokio::test]
async fn a_label_of_another_applications_version_is_refused_for_the_scope() {
    let case = "a label only another application carries";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let other_application = "composed-processing-other-app";
    given_named_application(&emulator, case, other_application).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    given_bundled_version_of(
        &emulator,
        case,
        other_application,
        "cvs-foreign",
        &[(
            "env.yaml",
            &manifest("cvs-foreign-env", Some(&stack), None, &[], &[]),
        )],
        false,
    )
    .await;

    let refused = compose_for(&emulator, APPLICATION, None, &["cvs-foreign"]).await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400 from ComposeEnvironments, got {} and body {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code(),
        "MissingParameter",
        "case {case:?}: a label the application has no version for is the scoping refusal, got \
         body {}",
        refused.body
    );
    let (environments, described) = held_environments(&emulator, case).await;
    assert!(
        environments.is_empty(),
        "case {case:?}: a refused composition composes nothing, got body {}",
        described.body
    );
}
