// SPDX-License-Identifier: CC0-1.0

//! WHO SageMaker enumerates a create's input data source AS, as the refusal of that
//! enumeration reports it.
//!
//! The rule under test: **the Amazon S3 clause of an input-data-source refusal names the
//! assumed-role SESSION the listing was made under, and that session is the one opened by the
//! component that made it** — a processing job's inputs are enumerated by the validator
//! answering the create
//! ([`service_com_amazonaws_sagemaker_sagemaker::state::PROCESSING_VALIDATION_SESSION`]), while
//! a training job's channels are read under the job's own session
//! ([`service_com_amazonaws_sagemaker_sagemaker::state::EXECUTION_ROLE_SESSION`]). Everything
//! else about the sentence is the one wording both families answer: the S3 URL as the request
//! sent it, the Region the call addressed, the role ARN, the bucket the role has to be allowed
//! to list, and the IAM rule that withheld the listing.
//!
//! It is a difference a CLIENT acts on: a refusal naming the job's own session is the one a
//! grant still propagating produces, so a caller that retries for that window cannot tell a
//! TERMINAL least-privilege refusal from a transient one and waits out its whole budget
//! instead of settling.
//!
//! The rows differ along what the rule generalises over: which family validates the create
//! (and so which session the clause names), WHY the role may not list the bucket (no Amazon S3
//! grant at all, a grant reaching another bucket only, an explicit `Deny`), where the role
//! lives (the default path and a path, so the bare role name the clause carries is the ARN's
//! own last segment), and the role that may list it, which is refused nothing.
//!
//! The sibling suite [`crate::processing_input_listing_grant`] drives the same refusal END TO
//! END over a least-privilege pair of roles, and takes this suite's request builders.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    EXECUTION_ROLE_SESSION, PROCESSING_VALIDATION_SESSION,
};

use super::model_artifact_admission::{
    error_code, message, trust_for, Emulator, ACCOUNT, REGION,
};

/// The service principal a SageMaker execution role's trust document admits.
pub(crate) const SERVICE_PRINCIPAL: &str =
    service_com_amazonaws_sagemaker_sagemaker::state::SERVICE_PRINCIPAL;

/// The directory a processing job's SageMaker-managed input is placed under.
pub(crate) const INPUT_DIRECTORY: &str = "/opt/ml/processing/input";

/// The directory a processing job's SageMaker-managed output is collected from.
pub(crate) const OUTPUT_DIRECTORY: &str = "/opt/ml/processing/output";

/// The object every input bucket below holds, and the bytes it carries.
pub(crate) const INPUT_KEY: &str = "input/data.txt";
pub(crate) const INPUT_BYTES: &str = "least-privilege-input";

/// What IAM answers for a role whose statements say nothing about the action.
pub(crate) const NOT_STATED: &str =
    "because no identity-based policy allows the s3:ListBucket action";

/// What IAM answers for a statement that denies it.
const DENIED: &str = "with an explicit deny in an identity-based policy";

/// An ECR-shaped path for a processing container of the caller's own.
fn processing_image() -> String {
    format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/my-processor:1")
}

/// A policy document with one statement.
fn statement(effect: &str, actions: Value, resources: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": actions, "Resource": resources }],
    })
}

/// A `CreateProcessingJob` request reading `s3://<input>/input/` and writing
/// `s3://<output>/output/`, with `program` as the container's argument vector after
/// `/bin/sh -c`.
pub(crate) fn processing_request(
    name: &str,
    role: &str,
    input: &str,
    output: &str,
    program: &str,
) -> Value {
    json!({
        "ProcessingJobName": name,
        "RoleArn": role,
        "AppSpecification": {
            "ImageUri": processing_image(),
            "ContainerEntrypoint": ["/bin/sh", "-c"],
            "ContainerArguments": [program],
        },
        "ProcessingResources": {
            "ClusterConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "VolumeSizeInGB": 30,
            },
        },
        "ProcessingInputs": [{
            "InputName": "input-1",
            "S3Input": {
                "S3Uri": format!("s3://{input}/input/"),
                "LocalPath": INPUT_DIRECTORY,
                "S3DataType": "S3Prefix",
                "S3InputMode": "File",
                "S3DataDistributionType": "FullyReplicated",
            },
        }],
        "ProcessingOutputConfig": {
            "Outputs": [{
                "OutputName": "output-1",
                "S3Output": {
                    "S3Uri": format!("s3://{output}/output/"),
                    "LocalPath": OUTPUT_DIRECTORY,
                    "S3UploadMode": "EndOfJob",
                },
            }],
        },
    })
}

/// A `CreateTrainingJob` request whose one channel reads `s3://<input>/input/`.
fn training_request(name: &str, role: &str, input: &str) -> Value {
    json!({
        "TrainingJobName": name,
        "RoleArn": role,
        "AlgorithmSpecification": {
            "TrainingImage": processing_image(),
            "TrainingInputMode": "File",
        },
        "InputDataConfig": [{
            "ChannelName": "train",
            "DataSource": {
                "S3DataSource": {
                    "S3DataType": "S3Prefix",
                    "S3Uri": format!("s3://{input}/input/"),
                },
            },
            "ContentType": "text/csv",
        }],
        "OutputDataConfig": { "S3OutputPath": format!("s3://{input}/out/") },
        "ResourceConfig": {
            "InstanceType": "ml.m5.large",
            "InstanceCount": 1,
            "VolumeSizeInGB": 10,
        },
        "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
    })
}

/// The sentence every create that resolves an input data source refuses one with, for the
/// location `uri` under the role `role` — and `clause` whatever Amazon S3 answered about the
/// listing, which follows it.
pub(crate) fn refusal(uri: &str, role: &str, bucket: &str, clause: &str) -> String {
    format!(
        "No S3 objects found under S3 URL \"{uri}\" given in input data source. Please ensure \
         that the bucket exists in the selected region ({REGION}), that objects exist under \
         that S3 prefix, and that the role \"{role}\" has \"s3:ListBucket\" permissions on \
         bucket \"{bucket}\".{clause}"
    )
}

/// What Amazon S3 answers a listing it withheld from the session `session` of the role
/// `role_name`: the identity-based refusal, naming the principal, the action, the bucket and
/// the IAM rule that withheld it.
pub(crate) fn withheld(session: &str, role_name: &str, bucket: &str, reason: &str) -> String {
    format!(
        " Error message from S3: User: arn:aws:sts::{ACCOUNT}:assumed-role/{role_name}/{session} \
         is not authorized to perform: s3:ListBucket on resource: \"arn:aws:s3:::{bucket}\" \
         {reason}"
    )
}

/// One row: which create resolves the input, the grant the role carries, where the role lives,
/// and the IAM rule the refusal reports — or that the create is accepted.
struct Row {
    case: &'static str,
    /// The create operation the row drives.
    operation: &'static str,
    /// The session the clause has to name, and `None` for a row that is accepted.
    session: Option<&'static str>,
    /// The role's name, and the path it lives under.
    role_name: &'static str,
    path: Option<&'static str>,
    /// The Amazon S3 grant the role carries, given the bucket the input lives in.
    grant: fn(&str) -> Value,
    /// The IAM rule the clause reports, for a refused row.
    reason: &'static str,
}

/// The bucket the rows read their input from.
const BUCKET: &str = "enumeration-session";

/// RULE: the clause of an input-data-source refusal names the session the component that made
/// the listing opened — the processing validator's for a processing create, the job's own for a
/// training create — and the IAM rule that withheld it.
#[tokio::test]
async fn an_input_enumeration_refusal_names_the_session_the_listing_was_made_under() {
    let rows = vec![
        Row {
            case: "a processing create under a role with no Amazon S3 grant at all",
            operation: "CreateProcessingJob",
            session: Some(PROCESSING_VALIDATION_SESSION),
            role_name: "proc-no-grant",
            path: None,
            grant: |_| statement("Allow", json!("sts:AssumeRole"), json!("*")),
            reason: NOT_STATED,
        },
        Row {
            case: "a processing create under a role whose grant reaches another bucket only",
            operation: "CreateProcessingJob",
            session: Some(PROCESSING_VALIDATION_SESSION),
            role_name: "proc-other-bucket",
            path: None,
            grant: |_| {
                statement(
                    "Allow",
                    json!(["s3:GetObject", "s3:PutObject", "s3:ListBucket"]),
                    json!([
                        "arn:aws:s3:::enumeration-session-elsewhere",
                        "arn:aws:s3:::enumeration-session-elsewhere/*"
                    ]),
                )
            },
            reason: NOT_STATED,
        },
        Row {
            case: "a processing create under a role whose statement denies the listing",
            operation: "CreateProcessingJob",
            session: Some(PROCESSING_VALIDATION_SESSION),
            role_name: "proc-denied",
            path: None,
            grant: |bucket| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        { "Effect": "Allow", "Action": "s3:*", "Resource": "*" },
                        {
                            "Effect": "Deny",
                            "Action": "s3:ListBucket",
                            "Resource": format!("arn:aws:s3:::{bucket}"),
                        },
                    ],
                })
            },
            reason: DENIED,
        },
        Row {
            case: "a processing create under a role that lives under a path",
            operation: "CreateProcessingJob",
            session: Some(PROCESSING_VALIDATION_SESSION),
            role_name: "proc-path-scoped",
            path: Some("/service-role/"),
            grant: |_| statement("Allow", json!("sts:AssumeRole"), json!("*")),
            reason: NOT_STATED,
        },
        Row {
            case: "a training create under a role with no Amazon S3 grant at all",
            operation: "CreateTrainingJob",
            session: Some(EXECUTION_ROLE_SESSION),
            role_name: "train-no-grant",
            path: None,
            grant: |_| statement("Allow", json!("sts:AssumeRole"), json!("*")),
            reason: NOT_STATED,
        },
        Row {
            case: "a processing create under a role that may list the input bucket",
            operation: "CreateProcessingJob",
            session: None,
            role_name: "proc-granted",
            path: None,
            grant: |bucket| {
                statement(
                    "Allow",
                    json!(["s3:GetObject", "s3:PutObject", "s3:ListBucket"]),
                    json!([
                        format!("arn:aws:s3:::{bucket}"),
                        format!("arn:aws:s3:::{bucket}/*")
                    ]),
                )
            },
            reason: NOT_STATED,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        emulator.given_bucket(BUCKET).await;
        emulator.given_object(BUCKET, INPUT_KEY, INPUT_BYTES).await;
        let held = match row.path {
            // A role under a path is held under that path and its ARN carries it, so the bare
            // role name the clause carries is the ARN's own last segment.
            Some(path) => {
                let (status, body) = emulator
                    .iam(
                        "CreateRole",
                        &[
                            ("RoleName", row.role_name),
                            ("Path", path),
                            ("AssumeRolePolicyDocument", &trust_for(SERVICE_PRINCIPAL)),
                        ],
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the role must be created, got {status} {body}"
                );
                format!("arn:aws:iam::{ACCOUNT}:role{path}{}", row.role_name)
            }
            None => {
                emulator
                    .given_role(row.role_name, &trust_for(SERVICE_PRINCIPAL))
                    .await
            }
        };
        emulator
            .given_role_policy(row.role_name, &(row.grant)(BUCKET))
            .await;

        let name = format!("enumsession{index}");
        let body = match row.operation {
            "CreateTrainingJob" => training_request(&name, &held, BUCKET),
            _ => processing_request(
                &name,
                &held,
                BUCKET,
                BUCKET,
                &format!("cp {INPUT_DIRECTORY}/data.txt {OUTPUT_DIRECTORY}/data.txt"),
            ),
        };
        let (status, answered) = emulator.sagemaker(row.operation, &body).await;

        let Some(session) = row.session else {
            assert_eq!(
                status, 200,
                "case {case:?}: a role that may list the input bucket is refused nothing, got \
                 {status} with {answered}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: an input the role may not list must be refused, got {status} with \
             {answered}"
        );
        let expected = refusal(
            &format!("s3://{BUCKET}/input/"),
            &held,
            BUCKET,
            &withheld(session, row.role_name, BUCKET, row.reason),
        );
        let answered_message = message(&answered);
        assert_eq!(
            answered_message, expected,
            "case {case:?}: expected {expected:?}, got {answered_message:?}"
        );
    }
}
