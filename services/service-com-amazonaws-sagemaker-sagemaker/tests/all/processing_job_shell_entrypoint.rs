// SPDX-License-Identifier: CC0-1.0

//! The SHELL ENTRYPOINT a processing job declares, end to end over the real wire path
//! (SageMaker, Amazon S3 and IAM on ONE shared engine, the way the production router mounts
//! every service), so what is asserted is what a client sees.
//!
//! RULE ONE — `AppSpecification$ContainerEntrypoint` is "the entrypoint for a container used to
//! run a processing job" and `ContainerArguments` are "the arguments for a container used to run
//! a processing job", so the argument vector the container runs is the entrypoint followed by
//! those arguments: a command given INLINE as further entrypoint members and the same command
//! given as `ContainerArguments` are the same vector, and the shell the entrypoint names
//! performs it either way. The status the job ends in is the status that program exits with, and
//! the files it leaves under a `ProcessingS3Output`'s `LocalPath` are the objects under that
//! output's `S3Uri`.
//!
//! RULE TWO — the program is performed by a POSIX shell, so the ordinary idioms a one-line
//! transform is written with are performed: a word carrying an unquoted pattern character
//! becomes the pathnames of the container's own storage it matches (and stays the word it is
//! where it matches none), the utilities that write one component of a path (`basename`,
//! `dirname`) answer, and a path's `.` components name the directory they stand in — so
//! `cp -r DIR/. TARGET/` carries the entries of `DIR` into `TARGET`.
//!
//! RULE THREE — `DescribeProcessingJob$ExitMessage` is "metadata from the processing container
//! when the processing job exits", so a job whose container wrote on its standard error before
//! exiting reports that text, and a job whose container wrote none reports no `ExitMessage` at
//! all.
//!
//! The table spans what RULE ONE and RULE TWO generalise over: where the command is declared
//! (inline in the entrypoint, or in `ContainerArguments`), which shell the entrypoint names,
//! which idiom the command uses (a loop over a matched pattern with a per-file transform, a
//! recursive copy of a directory's entries, a copy of one matched file, a destination whose
//! directory the program computes), how many objects the job writes, and whether the program
//! exits zero at all.
//!
//! Every wait here is a poll for the CONDITION, never a pause of a fixed length, bounded by a
//! deadline far longer than any span this state gives a job's work.

use std::time::Instant;

use serde_json::{json, Value};

use super::model_artifact_admission::{str_field, Emulator, ACCOUNT, REGION};
use super::sagemaker_job_execution_over_s3::{
    every_s3_action_on, given_job_role, keys_until, look_again, object_bytes, SETTLE_BUDGET,
};

/// The `ProcessingJobStatus` members a job's work has ENDED in
/// (`smithy_query(query="shape",shape="ProcessingJobStatus")` lists these three beside the
/// transient ones).
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Failed", "Stopped"];

/// The directory the job's input objects are placed in, and the one its results are written to:
/// `ProcessingS3Input$LocalPath` "must begin with `/opt/ml/processing/`", and an output's
/// `LocalPath` is the directory of that tree the platform creates.
const INPUT_DIRECTORY: &str = "/opt/ml/processing/input";
/// See [`INPUT_DIRECTORY`].
const OUTPUT_DIRECTORY: &str = "/opt/ml/processing/output";

/// The bucket every case stages its input objects in and its job writes its output to.
const BUCKET: &str = "processing-shell-entrypoint";

/// The key prefix the input objects are staged under, and the one the output is declared at.
const INPUT_PREFIX: &str = "proc-input/";
/// See [`INPUT_PREFIX`].
const OUTPUT_PREFIX: &str = "proc-output/";

/// The two input objects every case is given, as `(name under the prefix, bytes)`.
const INPUTS: [(&str, &str); 2] = [("a.txt", "hello\n"), ("b.txt", "world\n")];

/// An ECR-shaped path for a processing image of the caller's own.
fn processing_image() -> String {
    format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/my-processor:1")
}

/// A `CreateProcessingJob` body whose `AppSpecification` declares `entrypoint` and, where the
/// row gives them, `ContainerArguments` — with the staged prefix as its one input channel and
/// the declared prefix as its one end-of-job output.
fn processing_request(
    name: &str,
    role: &str,
    entrypoint: &[String],
    arguments: Option<&[String]>,
) -> Value {
    let mut app = json!({
        "ImageUri": processing_image(),
        "ContainerEntrypoint": entrypoint,
    });
    if let Some(arguments) = arguments {
        app["ContainerArguments"] = json!(arguments);
    }
    json!({
        "ProcessingJobName": name,
        "AppSpecification": app,
        "ProcessingInputs": [{
            "InputName": "data",
            "S3Input": {
                "S3Uri": format!("s3://{BUCKET}/{INPUT_PREFIX}"),
                "LocalPath": INPUT_DIRECTORY,
                "S3DataType": "S3Prefix",
                "S3InputMode": "File",
            },
        }],
        "ProcessingOutputConfig": {
            "Outputs": [{
                "OutputName": "result",
                "AppManaged": false,
                "S3Output": {
                    "S3Uri": format!("s3://{BUCKET}/{OUTPUT_PREFIX}"),
                    "LocalPath": OUTPUT_DIRECTORY,
                    "S3UploadMode": "EndOfJob",
                },
            }],
        },
        "ProcessingResources": {
            "ClusterConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "VolumeSizeInGB": 10,
            },
        },
        "RoleArn": role,
    })
}

/// Poll `DescribeProcessingJob` until the job has reached a terminal status, and answer that
/// read.
async fn ended(emulator: &Emulator, case: &str, job: &str) -> Value {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = emulator
            .sagemaker_ok(case, "DescribeProcessingJob", &json!({ "ProcessingJobName": job }))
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

/// One row of the entrypoint table.
struct Row {
    case: &'static str,
    /// `ContainerEntrypoint`, as the request declares it.
    entrypoint: Vec<String>,
    /// `ContainerArguments`, as the request declares them — `None` declares none at all, which
    /// is the form whose whole command is in the entrypoint.
    arguments: Option<Vec<String>>,
    /// The status the job has to end in.
    status: &'static str,
    /// The objects the declared output prefix has to hold, as `(name under the prefix, bytes)`.
    uploaded: Vec<(String, String)>,
}

/// The table: one row per form of declared vector and per shell idiom its command uses.
fn rows() -> Vec<Row> {
    let shell = |program: &str| vec!["/bin/sh".to_string(), "-c".to_string(), program.to_string()];
    vec![
        Row {
            // The commonest Processing idiom: a shell entrypoint plus a one-line transform in
            // `ContainerArguments`, which matches the input directory's files with a pattern,
            // reads each one and names its destination with `basename`.
            case: "a bash entrypoint whose command is in ContainerArguments",
            entrypoint: vec!["/bin/bash".to_string(), "-c".to_string()],
            arguments: Some(vec![format!(
                "mkdir -p {OUTPUT_DIRECTORY} && for f in {INPUT_DIRECTORY}/*; do \
                 tr \"[:lower:]\" \"[:upper:]\" < \"$f\" > \"{OUTPUT_DIRECTORY}/$(basename \
                 \"$f\")\"; done"
            )]),
            status: "Completed",
            uploaded: vec![
                ("a.txt".to_string(), "HELLO\n".to_string()),
                ("b.txt".to_string(), "WORLD\n".to_string()),
            ],
        },
        Row {
            // The same command declared the other way round: every word of it an entrypoint
            // member, with no `ContainerArguments` at all.
            case: "a shell entrypoint carrying its command INLINE",
            entrypoint: shell(&format!(
                "cp -r {INPUT_DIRECTORY}/. {OUTPUT_DIRECTORY}/"
            )),
            arguments: None,
            status: "Completed",
            uploaded: vec![
                ("a.txt".to_string(), "hello\n".to_string()),
                ("b.txt".to_string(), "world\n".to_string()),
            ],
        },
        Row {
            // The same recursive copy given as an argument instead, which is the same vector.
            case: "the same copy given as ContainerArguments",
            entrypoint: vec!["/bin/sh".to_string(), "-c".to_string()],
            arguments: Some(vec![format!(
                "cp -r {INPUT_DIRECTORY}/. {OUTPUT_DIRECTORY}/"
            )]),
            status: "Completed",
            uploaded: vec![
                ("a.txt".to_string(), "hello\n".to_string()),
                ("b.txt".to_string(), "world\n".to_string()),
            ],
        },
        Row {
            // A pattern that matches ONE of the staged objects, inline in the entrypoint.
            case: "a pattern matching one of the input files",
            entrypoint: shell(&format!(
                "cp {INPUT_DIRECTORY}/a.* {OUTPUT_DIRECTORY}/only.txt"
            )),
            arguments: None,
            status: "Completed",
            uploaded: vec![("only.txt".to_string(), "hello\n".to_string())],
        },
        Row {
            // A destination whose DIRECTORY the program computes, which is the other path
            // utility, and a nested name under the output directory.
            case: "a destination directory the program computes with dirname",
            entrypoint: vec!["/bin/bash".to_string(), "-c".to_string()],
            arguments: Some(vec![format!(
                "out={OUTPUT_DIRECTORY}/nested/kept.txt && mkdir -p \"$(dirname \"$out\")\" && \
                 cat {INPUT_DIRECTORY}/b.txt > \"$out\""
            )]),
            status: "Completed",
            uploaded: vec![("nested/kept.txt".to_string(), "world\n".to_string())],
        },
        Row {
            // A pattern the container's storage matches NOTHING for: the word is left as
            // written, so the copy names a path that is not there and the program exits
            // non-zero — which fails the job and uploads nothing.
            case: "a pattern the input directory matches nothing for",
            entrypoint: shell(&format!(
                "cp {INPUT_DIRECTORY}/*.csv {OUTPUT_DIRECTORY}/"
            )),
            arguments: None,
            status: "Failed",
            uploaded: Vec::new(),
        },
    ]
}

/// RULE ONE and RULE TWO: the declared vector is performed by the shell it names whichever
/// member carries the command, the shell idioms a one-line transform is written with are
/// performed, and what the program leaves under the declared `LocalPath` is what the output
/// prefix holds.
#[tokio::test]
async fn a_shell_entrypoint_runs_and_its_files_reach_the_declared_output() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let role = given_job_role(&emulator, &every_s3_action_on(BUCKET)).await;
        emulator.given_bucket(BUCKET).await;
        for (name, bytes) in INPUTS {
            emulator
                .given_object(BUCKET, &format!("{INPUT_PREFIX}{name}"), bytes)
                .await;
        }
        let job = format!("shellentrypoint{index}");
        emulator
            .sagemaker_ok(
                case,
                "CreateProcessingJob",
                &processing_request(&job, &role, &row.entrypoint, row.arguments.as_deref()),
            )
            .await;

        let read = ended(&emulator, case, &job).await;
        assert_eq!(
            str_field(&read, "ProcessingJobStatus"),
            row.status,
            "case {case:?}: expected the status the declared program exits with, got {read}"
        );
        let expected_keys: Vec<String> = row
            .uploaded
            .iter()
            .map(|(name, _)| format!("{OUTPUT_PREFIX}{name}"))
            .collect();
        keys_until(&emulator, case, BUCKET, OUTPUT_PREFIX, &expected_keys).await;
        for (name, bytes) in &row.uploaded {
            let key = format!("{OUTPUT_PREFIX}{name}");
            let held = object_bytes(&emulator, case, BUCKET, &key).await;
            assert_eq!(
                String::from_utf8_lossy(&held),
                *bytes,
                "case {case:?}: expected {key} to hold the bytes the program wrote"
            );
        }
    }
}

/// RULE THREE: a job whose container wrote on its standard error before exiting reports that
/// text as its `ExitMessage`, and one whose container wrote none reports no `ExitMessage` at
/// all — so a `Failed` job always says something about why, in `FailureReason` and, when the
/// container left any, in `ExitMessage` too.
///
/// The rows differ along whether the container wrote on that stream and the status it exited
/// with.
#[tokio::test]
async fn a_processing_job_reports_the_exit_metadata_its_container_left() {
    // (case, the command the container runs, the status the job ends in, the text `ExitMessage`
    // has to carry — `None` for a job whose container left no exit metadata)
    let rows: [(&str, String, &str, Option<&str>); 4] = [
        (
            "a container that wrote a diagnostic and exited non-zero",
            "echo \"the input was not readable\" >&2; exit 3".to_string(),
            "Failed",
            Some("the input was not readable"),
        ),
        (
            "a container whose own utility reported what it could not do",
            format!("cat {OUTPUT_DIRECTORY}/absent.txt"),
            "Failed",
            Some("cat: /opt/ml/processing/output/absent.txt: No such file or directory"),
        ),
        (
            "a container that exited non-zero in silence",
            "exit 4".to_string(),
            "Failed",
            None,
        ),
        (
            "a container that succeeded in silence",
            format!("mkdir -p {OUTPUT_DIRECTORY} && echo done > {OUTPUT_DIRECTORY}/done.txt"),
            "Completed",
            None,
        ),
    ];
    for (index, (case, program, status, expected)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let role = given_job_role(&emulator, &every_s3_action_on(BUCKET)).await;
        emulator.given_bucket(BUCKET).await;
        for (name, bytes) in INPUTS {
            emulator
                .given_object(BUCKET, &format!("{INPUT_PREFIX}{name}"), bytes)
                .await;
        }
        let job = format!("exitmessage{index}");
        let entrypoint = vec!["/bin/sh".to_string(), "-c".to_string(), program];
        emulator
            .sagemaker_ok(
                case,
                "CreateProcessingJob",
                &processing_request(&job, &role, &entrypoint, None),
            )
            .await;

        let read = ended(&emulator, case, &job).await;
        assert_eq!(
            str_field(&read, "ProcessingJobStatus"),
            status,
            "case {case:?}: expected the status the program exited with, got {read}"
        );
        let reported = read.get("ExitMessage").and_then(Value::as_str);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the container's own exit metadata {expected:?}, got {read}"
        );
        // A job that FAILED always says why, whether or not its container left any metadata.
        if status == "Failed" {
            assert!(
                !str_field(&read, "FailureReason").is_empty(),
                "case {case:?}: a failed job carries the reason it failed, got {read}"
            );
        }
    }
}
