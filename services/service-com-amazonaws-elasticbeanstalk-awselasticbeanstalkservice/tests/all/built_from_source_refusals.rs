// SPDX-License-Identifier: CC0-1.0

//! What `CreateApplicationVersion` requires of a version built FROM SOURCE, driven end to
//! end over the service's awsQuery HTTP surface with the shared harness in
//! `crate::harness`.
//!
//! RULE: "You can create an application version from a source bundle in Amazon S3, a
//! commit in CodeCommit, or the output of an CodeBuild build as follows: Specify a commit
//! in an CodeCommit repository with SourceBuildInformation. Specify a build in an CodeBuild
//! with SourceBuildInformation and BuildConfiguration." — so a create that names
//! `SourceBuildInformation`:
//!
//! * must carry a `BuildConfiguration` when the source it names is held in Amazon S3,
//!   which is a build's input rather than a commit to pull, and is refused
//!   `InvalidParameterValue` with the fixed sentence `Build configuration is required.`
//!   when it does not;
//! * must ask for pre-processing — `Process`: "You must turn processing on for application
//!   versions that you create using CodeBuild or CodeCommit" — and is refused
//!   `InvalidParameterValue` with the fixed sentence `"Must set process request to true"`,
//!   quotation marks included, when it does not.
//!
//! Both are statements about the REQUEST's own parameters, so each is made before the
//! application the version would belong to is resolved: a request naming an application
//! that does not exist earns these refusals rather than the missing-application one, and a
//! request naming one that does exist earns exactly the same sentence.
//!
//! The rows span the source location (`S3`, `CodeCommit`), whether a build configuration
//! is carried, what `Process` says (absent, `false`, `true`), whether the request names
//! source build information at all, and whether the application exists.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::Emulator;

/// The application the rows that name an EXISTING application use.
const APPLICATION: &str = "built-from-source-app";

/// The application no row creates, so a request naming it is one whose application does
/// not exist.
const GHOST: &str = "built-from-source-ghost";

/// The source a row names when it names source held in Amazon S3 — the bucket and object
/// key, as the member's own documentation spells one ("the format is the S3 bucket name
/// and object key, separated by a forward slash").
const S3_SOURCE: &str = "built-from-source-bucket/app.zip";

/// The source a row names when it names a commit in a CodeCommit repository ("the format
/// is the repository name and commit ID, separated by a forward slash").
const COMMIT_SOURCE: &str = "built-from-source-repo/265cfa0cf6af46153527f55d6503ec030551f57a";

/// One create, and the message it must be refused with — `None` for a request that reaches
/// the handler instead.
struct BuiltFromSourceCase {
    case: &'static str,
    /// The `SourceBuildInformation` members the request carries, if any.
    source: Option<(&'static str, &'static str, &'static str)>,
    /// Whether the request carries a `BuildConfiguration`.
    build_configuration: bool,
    /// What the request says about `Process`.
    process: Option<&'static str>,
    refused: Option<&'static str>,
}

/// The sentence a create of a built version with no build configuration earns.
const BUILD_CONFIGURATION_REQUIRED: &str = "Build configuration is required.";

/// The sentence a create of a built version that does not ask for pre-processing earns,
/// quotation marks included.
const PROCESS_REQUIRED: &str = "\"Must set process request to true\"";

const CASES: &[BuiltFromSourceCase] = &[
    BuiltFromSourceCase {
        case: "source in Amazon S3 with no build configuration",
        source: Some(("Zip", "S3", S3_SOURCE)),
        build_configuration: false,
        process: None,
        refused: Some(BUILD_CONFIGURATION_REQUIRED),
    },
    BuiltFromSourceCase {
        case: "a commit named with the other source type, still in Amazon S3",
        source: Some(("Git", "S3", S3_SOURCE)),
        build_configuration: false,
        process: Some("true"),
        refused: Some(BUILD_CONFIGURATION_REQUIRED),
    },
    BuiltFromSourceCase {
        case: "source in Amazon S3 with a build configuration but no processing",
        source: Some(("Zip", "S3", S3_SOURCE)),
        build_configuration: true,
        process: None,
        refused: Some(PROCESS_REQUIRED),
    },
    BuiltFromSourceCase {
        case: "source in Amazon S3 with a build configuration and processing turned off",
        source: Some(("Zip", "S3", S3_SOURCE)),
        build_configuration: true,
        process: Some("false"),
        refused: Some(PROCESS_REQUIRED),
    },
    BuiltFromSourceCase {
        case: "a commit in CodeCommit, which needs no build configuration, but no processing",
        source: Some(("Git", "CodeCommit", COMMIT_SOURCE)),
        build_configuration: false,
        process: None,
        refused: Some(PROCESS_REQUIRED),
    },
    BuiltFromSourceCase {
        case: "a commit in CodeCommit with processing turned on",
        source: Some(("Git", "CodeCommit", COMMIT_SOURCE)),
        build_configuration: false,
        process: Some("true"),
        refused: None,
    },
    BuiltFromSourceCase {
        case: "source in Amazon S3 with both the build configuration and processing",
        source: Some(("Zip", "S3", S3_SOURCE)),
        build_configuration: true,
        process: Some("true"),
        refused: None,
    },
    BuiltFromSourceCase {
        case: "no source build information at all, so nothing is built",
        source: None,
        build_configuration: false,
        process: None,
        refused: None,
    },
    BuiltFromSourceCase {
        case: "no source build information and processing turned off",
        source: None,
        build_configuration: false,
        process: Some("false"),
        refused: None,
    },
];

/// RULE, over the rows above and over both applications: the one that exists and the one
/// that does not, because each refusal is about the request rather than about the store.
#[tokio::test]
async fn a_version_built_from_source_needs_its_build_configuration_and_its_processing() {
    let emulator = Emulator::new();
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case \"the fixture application\": expected HTTP 200, got {} and body {}",
        created.status, created.body
    );

    for (application, exists) in [(APPLICATION, true), (GHOST, false)] {
        for (index, case) in CASES.iter().enumerate() {
            let label = format!(
                "{}, application {}",
                case.case,
                if exists { "that exists" } else { "that does not" }
            );
            // A version label of its own per row, so a row that is NOT refused cannot
            // collide with a version an earlier row stored.
            let version_label = format!("v{index}");
            let mut params: Vec<(String, String)> = vec![
                ("ApplicationName".to_string(), application.to_string()),
                ("VersionLabel".to_string(), version_label),
            ];
            if let Some((source_type, repository, location)) = case.source {
                params.push((
                    "SourceBuildInformation.SourceType".to_string(),
                    source_type.to_string(),
                ));
                params.push((
                    "SourceBuildInformation.SourceRepository".to_string(),
                    repository.to_string(),
                ));
                params.push((
                    "SourceBuildInformation.SourceLocation".to_string(),
                    location.to_string(),
                ));
            }
            if case.build_configuration {
                // Both members of a `BuildConfiguration` the model requires.
                params.push((
                    "BuildConfiguration.CodeBuildServiceRole".to_string(),
                    format!(
                        "arn:aws:iam::{}:role/service-role/codebuild-eb",
                        crate::lifecycle::account()
                    ),
                ));
                params.push((
                    "BuildConfiguration.Image".to_string(),
                    "aws/codebuild/standard:5.0".to_string(),
                ));
            }
            if let Some(process) = case.process {
                params.push(("Process".to_string(), process.to_string()));
            }
            let borrowed: Vec<(&str, &str)> = params
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            let answered = emulator.call("CreateApplicationVersion", &borrowed).await;

            match case.refused {
                Some(expected) => {
                    assert_eq!(
                        (answered.status, answered.error_code()),
                        (400, "InvalidParameterValue"),
                        "case {label:?}: expected HTTP 400 InvalidParameterValue, got {} and \
                         body {}",
                        answered.status,
                        answered.body
                    );
                    assert_eq!(
                        answered.error_message(),
                        expected,
                        "case {label:?}: expected {expected:?}, got {:?}",
                        answered.error_message()
                    );
                }
                None => {
                    for refusal in [BUILD_CONFIGURATION_REQUIRED, PROCESS_REQUIRED] {
                        assert_ne!(
                            answered.error_message(),
                            refusal,
                            "case {label:?}: expected the request to reach the handler, got {} \
                             and body {}",
                            answered.status,
                            answered.body
                        );
                    }
                    if exists {
                        assert_eq!(
                            answered.status, 200,
                            "case {label:?}: expected the create to be served, got {} and body {}",
                            answered.status, answered.body
                        );
                    } else {
                        // The application does not exist and `AutoCreateApplication` was
                        // not asked for, so what such a request earns is the
                        // missing-application refusal — the handler's own, which is what
                        // shows the two refusals above are raised ahead of it.
                        assert_eq!(
                            answered.error_message(),
                            eb::state::missing_application_message(GHOST),
                            "case {label:?}: expected the missing-application refusal, got {} \
                             and body {}",
                            answered.status,
                            answered.body
                        );
                    }
                }
            }
        }
    }
}
