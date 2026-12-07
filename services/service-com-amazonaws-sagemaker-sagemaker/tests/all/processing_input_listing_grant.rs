// SPDX-License-Identifier: CC0-1.0

//! What a LEAST-PRIVILEGE pair of execution roles gets from `CreateProcessingJob`, driven end
//! to end over the real wire path (SageMaker, Amazon S3 and IAM on ONE shared engine).
//!
//! The rule under test: **the create-time enumeration of a SageMaker-managed `S3Input` decides
//! the call.** Of two otherwise identical requests, the one whose execution role may not
//! `s3:ListBucket` the bucket behind its `S3Prefix` input — though it may read the object
//! itself — is refused HTTP 400 `ValidationException` with the sentence that names the S3 URL,
//! the Region, the role, the bucket and what Amazon S3 answered, leaving no job and nothing
//! under its declared output prefix; the one whose role may list it is accepted, and its job's
//! own work is performed: the status the clock owes it is `Completed` and the object under its
//! declared output prefix carries the input object's bytes.
//!
//! WHICH session the refusal's Amazon S3 clause names, and what else that sentence states, is
//! the sibling suite [`crate::processing_input_enumeration_session`]'s rule; its request
//! builders and wording are taken from there, so the two suites cannot word one refusal two
//! ways.
//!
//! Every wait here polls for the CONDITION, never a fixed pause, bounded by a deadline far
//! longer than any span this state gives a job's work.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::PROCESSING_VALIDATION_SESSION;

use super::model_artifact_admission::{
    error_code, message, role_arn, str_field, trust_for, Emulator,
};
use super::processing_input_enumeration_session::{
    processing_request, refusal, withheld, INPUT_BYTES, INPUT_DIRECTORY, INPUT_KEY, NOT_STATED,
    OUTPUT_DIRECTORY, SERVICE_PRINCIPAL,
};
use super::sagemaker_job_execution_over_s3::{listed_keys, look_again, object_bytes, SETTLE_BUDGET};

/// The `ProcessingJobStatus` members a job's work has ENDED in
/// (`smithy_query(query="shape",shape="ProcessingJobStatus")` lists these three beside the
/// transient ones).
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Failed", "Stopped"];

/// The grant both roles below carry: read the input bucket's objects, write the output
/// bucket's, list the output bucket — and list the INPUT bucket only when `list_input`, which
/// is the ONE difference between the pair.
fn grant(input: &str, output: &str, list_input: bool) -> Value {
    let mut statements = vec![
        json!({
            "Effect": "Allow",
            "Action": ["s3:GetObject"],
            "Resource": [format!("arn:aws:s3:::{input}/*")],
        }),
        json!({
            "Effect": "Allow",
            "Action": ["s3:PutObject"],
            "Resource": [format!("arn:aws:s3:::{output}/*")],
        }),
        json!({
            "Effect": "Allow",
            "Action": ["s3:ListBucket"],
            "Resource": [format!("arn:aws:s3:::{output}")],
        }),
    ];
    if list_input {
        statements.push(json!({
            "Effect": "Allow",
            "Action": ["s3:ListBucket"],
            "Resource": [format!("arn:aws:s3:::{input}")],
        }));
    }
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// Hold one of the pair's roles in IAM with its grant, and answer its ARN.
async fn given_pair_role(
    emulator: &Emulator,
    role_name: &str,
    input: &str,
    output: &str,
    list_input: bool,
) -> String {
    let arn = emulator
        .given_role(role_name, &trust_for(SERVICE_PRINCIPAL))
        .await;
    emulator
        .given_role_policy(role_name, &grant(input, output, list_input))
        .await;
    arn
}

/// Poll `DescribeProcessingJob` until the job has reached a terminal status, and answer the
/// read that saw it.
async fn ended(emulator: &Emulator, case: &str, job: &str) -> Value {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = emulator
            .sagemaker_ok(
                case,
                "DescribeProcessingJob",
                &json!({ "ProcessingJobName": job }),
            )
            .await;
        if TERMINAL_STATUSES.contains(&str_field(&read, "ProcessingJobStatus").as_str()) {
            return read;
        }
        look_again(
            deadline,
            case,
            "the processing job reached a terminal status",
            &read.to_string(),
        )
        .await;
    }
}

/// RULE: of two otherwise identical creates, the one whose role may not list its input bucket
/// is refused and leaves nothing behind, while the one whose role may is accepted, runs to
/// `Completed` and writes the input object's bytes under its declared output prefix.
#[tokio::test]
async fn the_role_that_may_list_its_input_completes_and_the_one_that_may_not_is_refused() {
    let emulator = Emulator::new();
    for bucket in [
        "pair-in-granted",
        "pair-out-granted",
        "pair-in-denied",
        "pair-out-denied",
    ] {
        emulator.given_bucket(bucket).await;
    }
    emulator
        .given_object("pair-in-granted", INPUT_KEY, INPUT_BYTES)
        .await;
    emulator
        .given_object("pair-in-denied", INPUT_KEY, INPUT_BYTES)
        .await;
    let granted = given_pair_role(
        &emulator,
        "pair-granted",
        "pair-in-granted",
        "pair-out-granted",
        true,
    )
    .await;
    let denied = given_pair_role(
        &emulator,
        "pair-denied",
        "pair-in-denied",
        "pair-out-denied",
        false,
    )
    .await;
    let program = format!("cp {INPUT_DIRECTORY}/data.txt {OUTPUT_DIRECTORY}/data.txt");

    // The role that may not LIST the input bucket, though it may read the object itself: the
    // create is refused, with the sentence the validator's own session made the listing under.
    let (status, answered) = emulator
        .sagemaker(
            "CreateProcessingJob",
            &processing_request(
                "pairdenied",
                &denied,
                "pair-in-denied",
                "pair-out-denied",
                &program,
            ),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case {:?}: the create must be refused, got {status} with {answered}",
        "a role without s3:ListBucket on its input bucket"
    );
    let expected = refusal(
        "s3://pair-in-denied/input/",
        &denied,
        "pair-in-denied",
        &withheld(
            PROCESSING_VALIDATION_SESSION,
            "pair-denied",
            "pair-in-denied",
            NOT_STATED,
        ),
    );
    let answered_message = message(&answered);
    assert_eq!(
        answered_message, expected,
        "case {:?}: expected {expected:?}, got {answered_message:?}",
        "a role without s3:ListBucket on its input bucket"
    );
    assert_eq!(
        denied,
        role_arn("pair-denied"),
        "case {:?}: the refusal names the role ARN the request sent, got {denied:?}",
        "a role without s3:ListBucket on its input bucket"
    );
    // The refusal is PRE-CREATION: no job of that name, and nothing under its output prefix.
    let (read_status, read) = emulator
        .sagemaker(
            "DescribeProcessingJob",
            &json!({ "ProcessingJobName": "pairdenied" }),
        )
        .await;
    assert_ne!(
        read_status, 200,
        "case {:?}: a refused create stores no job, but one was described: {read}",
        "a role without s3:ListBucket on its input bucket"
    );
    let left = listed_keys(&emulator, "pair-out-denied", "output/").await;
    assert!(
        left.is_empty(),
        "case {:?}: a refused create writes nothing under its output prefix, got {left:?}",
        "a role without s3:ListBucket on its input bucket"
    );

    // The same request under the role that may list it: accepted, and its job's work is
    // performed — the status the clock owes it is `Completed`, and the object its program wrote
    // carries the input's own bytes.
    let (status, answered) = emulator
        .sagemaker(
            "CreateProcessingJob",
            &processing_request(
                "pairgranted",
                &granted,
                "pair-in-granted",
                "pair-out-granted",
                &program,
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: the create must be accepted, got {status} with {answered}",
        "a role with s3:ListBucket on its input bucket"
    );
    let settled = ended(
        &emulator,
        "a role with s3:ListBucket on its input bucket",
        "pairgranted",
    )
    .await;
    assert_eq!(
        str_field(&settled, "ProcessingJobStatus"),
        "Completed",
        "case {:?}: the accepted job runs to Completed, got {settled}",
        "a role with s3:ListBucket on its input bucket"
    );
    let uploaded = object_bytes(
        &emulator,
        "a role with s3:ListBucket on its input bucket",
        "pair-out-granted",
        "output/data.txt",
    )
    .await;
    assert_eq!(
        String::from_utf8_lossy(&uploaded),
        INPUT_BYTES,
        "case {:?}: the object under the output prefix carries the input's own bytes, got {:?}",
        "a role with s3:ListBucket on its input bucket",
        String::from_utf8_lossy(&uploaded)
    );
}
