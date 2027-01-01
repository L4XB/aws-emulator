// SPDX-License-Identifier: CC0-1.0

//! The standard CloudFormation deploy loop, driven over the TEMPLATE LANGUAGES a client
//! declares its estate in.
//!
//! RULE: a stack whose every declared resource the owning services accept reaches a TERMINAL
//! `StackStatus`, and the Elastic Beanstalk estate it declared is then readable through this
//! service's own API — exactly one application version under the label CloudFormation decided
//! for it, exactly one live environment carrying that `VersionLabel`, and
//! `DescribeEnvironmentHealth(AttributeNames=["All"])` settling on `Status` = `Ready` with a
//! `HealthStatus` out of the running vocabulary — NO MATTER HOW THE TEMPLATE IS WRITTEN. A
//! template is a document in one of the two languages CloudFormation accepts, and the estate
//! it declares is the same estate either way: the language decides how a resource and an
//! intrinsic are SPELLED, never what the deployment does, so the deploy loop terminates the
//! same way for each.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_deploy_settles`], which
//! drives the same loop over who names the resources and how the environment reads the role
//! the same stack created: every estate there — and in every other suite of this binary that
//! declares one — is a JSON document built by `serde_json`, so the language itself is not a
//! row of any table. A client that writes its template by hand writes YAML, and writes the
//! intrinsics in the SHORT form that only YAML has (`!Ref`, `!GetAtt`), which is a different
//! reading of the same declaration: a deploy loop that terminated for one spelling and hung
//! for the other is exactly this rule failing, and it is the shape a client's own template
//! most often has.
//!
//! Four services have to agree for the loop to terminate: CloudFormation makes the calls,
//! Amazon S3 holds the source bundle, IAM holds the identities the environment runs on, and
//! this service launches the environment and settles it — all mounted on ONE engine here
//! ([`Emulator::with_every_service_and_orchestration`]), the assembled emulator's own
//! arrangement. The terminal-status predicate, the archive entries, the CloudFormation wire
//! and the status constants are the ones [`crate::declared_estate_deploy_settles`] owns in
//! this same test binary, so no two suites can disagree about when a create has concluded.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed sleep, and
//! nothing asserts on elapsed time: how long each step takes is per-run, and that each read
//! reaches a terminal value is the requirement.

use crate::application_version_processing::zip_of;
use crate::declared_estate_deploy_settles::{
    terminal, BUNDLE_ENTRIES, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE,
    RUNNING_HEALTH,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The release a launch that names NO version deploys, which is never the label of a version
/// a stack built from an uploaded bundle (`CreateEnvironment$VersionLabel`: "If not specified,
/// Elastic Beanstalk attempts to deploy the sample application").
const SAMPLE_APPLICATION: &str = "Sample Application";

/// One row: the language the estate's template is written in, and how its intrinsics are
/// spelled in it.
struct Row {
    case: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
    /// The template document itself, built for this row's bucket, key, platform and
    /// application.
    written: fn(&str, &str, &str, &str) -> String,
}

/// The rows the rule is driven over: the two languages CloudFormation accepts, with YAML in
/// both of its intrinsic spellings — the short tag form only YAML has, and the long form that
/// is the JSON object spelled as YAML mapping keys.
const ROWS: &[Row] = &[
    Row {
        case: "a YAML template with the short-form intrinsics a hand-written template carries",
        slug: "yaml-short",
        written: yaml_with_short_intrinsics,
    },
    Row {
        case: "a YAML template whose intrinsics are written in their long form",
        slug: "yaml-long",
        written: yaml_with_long_intrinsics,
    },
    Row {
        case: "a JSON template",
        slug: "json",
        written: json_template,
    },
];

/// The estate every row declares, in JSON: the application, the version built from the
/// uploaded bundle, the service role and the instance role plus its profile, and the
/// single-instance enhanced-health environment that deploys that version.
fn json_template(bucket: &str, key: &str, solution_stack: &str, application: &str) -> String {
    ::serde_json::json!({
        "Resources": {
            "Application": {
                "Type": "AWS::ElasticBeanstalk::Application",
                "Properties": { "ApplicationName": application }
            },
            "AppVersion": {
                "Type": "AWS::ElasticBeanstalk::ApplicationVersion",
                "Properties": {
                    "ApplicationName": { "Ref": "Application" },
                    "SourceBundle": { "S3Bucket": bucket, "S3Key": key }
                }
            },
            "ServiceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": trust("elasticbeanstalk") }
            },
            "InstanceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": trust("ec2") }
            },
            "InstanceProfile": {
                "Type": "AWS::IAM::InstanceProfile",
                "Properties": { "Roles": [{ "Ref": "InstanceRole" }] }
            },
            "Environment": {
                "Type": "AWS::ElasticBeanstalk::Environment",
                "Properties": {
                    "ApplicationName": { "Ref": "Application" },
                    "VersionLabel": { "Ref": "AppVersion" },
                    "SolutionStackName": solution_stack,
                    "OptionSettings": [
                        {
                            "Namespace": "aws:elasticbeanstalk:environment",
                            "OptionName": "EnvironmentType",
                            "Value": "SingleInstance"
                        },
                        {
                            "Namespace": "aws:elasticbeanstalk:healthreporting:system",
                            "OptionName": "SystemType",
                            "Value": "enhanced"
                        },
                        {
                            "Namespace": "aws:elasticbeanstalk:environment",
                            "OptionName": "ServiceRole",
                            "Value": { "Fn::GetAtt": ["ServiceRole", "Arn"] }
                        },
                        {
                            "Namespace": "aws:autoscaling:launchconfiguration",
                            "OptionName": "IamInstanceProfile",
                            "Value": { "Ref": "InstanceProfile" }
                        }
                    ]
                }
            }
        }
    })
    .to_string()
}

/// The trust policy of the role the service principal `service` assumes, as a document.
fn trust(service: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": format!("{service}.amazonaws.com") },
            "Action": "sts:AssumeRole"
        }]
    })
}

/// The SAME estate in YAML, with the short-tag intrinsics (`!Ref`, `!GetAtt`) a client writes
/// by hand.
fn yaml_with_short_intrinsics(
    bucket: &str,
    key: &str,
    solution_stack: &str,
    application: &str,
) -> String {
    yaml_estate(
        bucket,
        key,
        solution_stack,
        application,
        "!Ref Application",
        "!Ref AppVersion",
        "!Ref InstanceRole",
        "!Ref InstanceProfile",
        "!GetAtt ServiceRole.Arn",
    )
}

/// The same estate in YAML with every intrinsic written in its LONG form — the mapping
/// `Ref: Application`, which is the JSON object spelled as YAML.
fn yaml_with_long_intrinsics(
    bucket: &str,
    key: &str,
    solution_stack: &str,
    application: &str,
) -> String {
    yaml_estate(
        bucket,
        key,
        solution_stack,
        application,
        "{ Ref: Application }",
        "{ Ref: AppVersion }",
        "{ Ref: InstanceRole }",
        "{ Ref: InstanceProfile }",
        "{ Fn::GetAtt: [ServiceRole, Arn] }",
    )
}

/// The YAML estate both spellings above are, with each intrinsic handed in as the text that
/// row writes it as — so the two rows differ in NOTHING but how an intrinsic is spelled.
#[allow(clippy::too_many_arguments)]
fn yaml_estate(
    bucket: &str,
    key: &str,
    solution_stack: &str,
    application: &str,
    application_ref: &str,
    version_ref: &str,
    instance_role_ref: &str,
    instance_profile_ref: &str,
    service_role_arn: &str,
) -> String {
    format!(
        "Resources:
  Application:
    Type: AWS::ElasticBeanstalk::Application
    Properties:
      ApplicationName: {application}
  AppVersion:
    Type: AWS::ElasticBeanstalk::ApplicationVersion
    Properties:
      ApplicationName: {application_ref}
      SourceBundle:
        S3Bucket: {bucket}
        S3Key: {key}
  ServiceRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: elasticbeanstalk.amazonaws.com
            Action: sts:AssumeRole
  InstanceRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: ec2.amazonaws.com
            Action: sts:AssumeRole
  InstanceProfile:
    Type: AWS::IAM::InstanceProfile
    Properties:
      Roles:
        - {instance_role_ref}
  Environment:
    Type: AWS::ElasticBeanstalk::Environment
    Properties:
      ApplicationName: {application_ref}
      VersionLabel: {version_ref}
      SolutionStackName: {solution_stack}
      OptionSettings:
        - Namespace: aws:elasticbeanstalk:environment
          OptionName: EnvironmentType
          Value: SingleInstance
        - Namespace: aws:elasticbeanstalk:healthreporting:system
          OptionName: SystemType
          Value: enhanced
        - Namespace: aws:elasticbeanstalk:environment
          OptionName: ServiceRole
          Value: {service_role_arn}
        - Namespace: aws:autoscaling:launchconfiguration
          OptionName: IamInstanceProfile
          Value: {instance_profile_ref}
"
    )
}

/// RULE: the loop reaches a terminal reading for every row above, into one long-lived store.
#[tokio::test]
async fn the_declared_estate_settles_in_either_template_language() {
    let emulator = Emulator::with_every_service_and_orchestration();

    // The bucket a client uploads its bundle into is the account's own storage location.
    let location = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        location.status, 200,
        "fixture: CreateStorageLocation answered {} with body {}",
        location.status, location.body
    );
    let bucket = location
        .expect("S3Bucket", "the storage location")
        .to_string();
    // The platform the environments run, taken from what this service PUBLISHES rather than
    // from a name written here.
    let solution_stack = solution_stack_of("Node.js");

    for row in ROWS {
        deployed(&emulator, row, &bucket, &solution_stack).await;
    }
}

/// Deploy one row's estate and read the whole rule back off it.
async fn deployed(emulator: &Emulator, row: &Row, bucket: &str, solution_stack: &str) {
    let case = row.case;
    let stack = format!("language-{}", row.slug);
    let application = format!("language-{}-app", row.slug);
    let key = format!("language-{}/bundle.zip", row.slug);

    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &zip_of(BUNDLE_ENTRIES))
        .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
    );

    let body = (row.written)(bucket, &key, solution_stack, &application);
    let created = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "CreateStack",
            &[
                ("StackName", stack.as_str()),
                ("TemplateBody", body.as_str()),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateStack must be accepted, got {} with body {}",
        created.status, created.body
    );

    // The stack reaches a TERMINAL status — the reading a client's waiter waits for.
    let started = std::time::Instant::now();
    let mut reported = String::new();
    let mut described = String::new();
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .query_service(
                CLOUDFORMATION,
                CLOUDFORMATION_API_VERSION,
                TEST_REGION,
                "DescribeStacks",
                &[("StackName", stack.as_str())],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {} with body {}",
            answered.status, answered.body
        );
        reported = answered.value("StackStatus").unwrap_or_default().to_string();
        described = answered.body;
        if terminal(&reported) {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let resources = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "DescribeStackResources",
            &[("StackName", stack.as_str())],
        )
        .await;
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: the stack must reach a terminal {CREATE_COMPLETE}, got {reported:?} \
         with {described} and resources {}",
        resources.body
    );

    // The version the stack built, under the label CloudFormation decided for it.
    let version_label = resources
        .elements_at("StackResources/member")
        .into_iter()
        .find(|resource| resource.value("LogicalResourceId") == Some("AppVersion"))
        .and_then(|resource| resource.value("PhysicalResourceId").map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the stack must name its application version, got {}",
                resources.body
            )
        });
    assert_ne!(
        version_label, SAMPLE_APPLICATION,
        "case {case:?}: the stack builds a version of its own, never the sample release"
    );
    let versions = emulator
        .call(
            "DescribeApplicationVersions",
            &[("ApplicationName", application.as_str())],
        )
        .await;
    assert_eq!(
        versions.values_at("ApplicationVersions/member/VersionLabel"),
        vec![version_label.as_str()],
        "case {case:?}: the application must hold exactly the version the stack built, got \
         body {}",
        versions.body
    );

    // ...deployed on exactly the one environment the stack declared.
    let environments = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("ApplicationName", application.as_str()),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        environments.values_at("Environments/member/VersionLabel"),
        vec![version_label.as_str()],
        "case {case:?}: one environment must deploy the version the stack built, got body {}",
        environments.body
    );
    let environment = environments
        .value("EnvironmentName")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the environment must report its name, got body {}",
                environments.body
            )
        })
        .to_string();

    // And the reading the deploy loop ends on.
    let started = std::time::Instant::now();
    let mut health = String::new();
    let mut settled = false;
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", environment.as_str()),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeEnvironmentHealth must answer 200, got {} with body {}",
            answered.status, answered.body
        );
        let status_of = answered.value("Status").unwrap_or_default().to_string();
        let health_of = answered.value("HealthStatus").unwrap_or_default().to_string();
        health = answered.body;
        if status_of == eb::state::STATUS_READY && RUNNING_HEALTH.contains(&health_of.as_str()) {
            settled = true;
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        settled,
        "case {case:?}: the environment must report {:?} with a health status in \
         {RUNNING_HEALTH:?}, got body {health}",
        eb::state::STATUS_READY
    );

    // The version the environment deploys is unchanged by the reads above.
    let afterwards = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("ApplicationName", application.as_str()),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        afterwards.values_at("Environments/member/VersionLabel"),
        vec![version_label.as_str()],
        "case {case:?}: the environment must still deploy that version, got body {}",
        afterwards.body
    );
}
