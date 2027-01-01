// SPDX-License-Identifier: CC0-1.0

//! What a CodeBuild build comes to on the emulator as it is ASSEMBLED — every service on one
//! engine, as `aws_emulator_router::build_router` mounts them.
//!
//! RULE under test: **a build is a terminal-state resource. Whatever its buildspec declares,
//! it leaves its `QUEUED` phase, runs its phases and settles on one of the `StatusType` values
//! `Build$buildStatus` takes, with `buildComplete` true; and a build whose buildspec declares a
//! `reports` section creates one report in the declared group while it runs, which
//! `Build$reportArns` names and `ListReportsForReportGroup` returns — whatever `file-format`
//! the section declares, including the `LCOVINFO` tracefile of a code-coverage group, after
//! which `DescribeCodeCoverages` can page that report's files.**
//!
//! The second suite below pins the same terminal-state rule over the SHAPES a client starts a
//! build with — the overrides it carries, where its output goes and what its buildspec declares
//! — because each of those shapes makes the run reach a different service, and no step of a run
//! may leave the build short of a terminal `buildStatus`.
//!
//! Why this suite is HERE rather than in the CodeBuild crate: a build's run reaches the
//! services that own what it touches — IAM for the service role it runs as, CloudWatch Logs
//! for the stream its output is delivered to, EventBridge for the state changes it publishes —
//! so only the assembled router exercises the run with all of them answering. The crate's own
//! suites pin what the run DOES (`tests/all/lcov_coverage_report.rs` owns the tracefile
//! reading); what this adds is that the same run settles with every service mounted beside it.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on an explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call below is addressed in.
const REGION: &str = "us-west-2";

/// How long a poll waits for the transition the clock owes the build. Far above the span the
/// service allots one, because what is waited for is the CONDITION (the build reporting itself
/// complete), never an elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll pauses before asking again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// Dispatch one request addressed to `signing_name`, the way a signed SDK call is.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Bytes,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = router
        .dispatch(request.body(body).expect("a well-formed request"))
        .await;
    (response.status().as_u16(), response.into_body().to_vec())
}

/// One awsJson1_1 call to CodeBuild, answered with the HTTP status and the JSON body.
async fn codebuild(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let (status, bytes) = send(
        router,
        "codebuild",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1".to_string()),
            ("x-amz-target", format!("CodeBuild_20161006.{operation}")),
        ],
        Bytes::from(serde_json::to_vec(&body).expect("the test body serializes")),
    )
    .await;
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One CodeBuild call that must succeed.
async fn served(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, answer) = codebuild(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation}: expected 200, got {status} / {answer}"
    );
    answer
}

/// Create an IAM role CodeBuild can assume and hand back its ARN: a project's `serviceRole` is
/// resolved against the account's IAM, so the role has to exist and trust the service.
async fn codebuild_role(router: &MultiServiceRouter, name: &str) -> String {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "codebuild.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string();
    let form = format!(
        "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
        form_encode(name),
        form_encode(&document)
    );
    let (status, body) = send(
        router,
        "iam",
        "POST",
        "/",
        &[(
            "content-type",
            "application/x-www-form-urlencoded".to_string(),
        )],
        Bytes::from(form),
    )
    .await;
    let body = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "setup: CreateRole({name:?}) must succeed, got {status} / {body}"
    );
    element(&body, "Arn")
}

/// Poll `BatchGetBuilds` for `id` until the build reports itself complete, answering the
/// settled record.
async fn settled(router: &MultiServiceRouter, id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let read = served(router, "BatchGetBuilds", json!({"ids": [id]})).await;
        last = read["builds"][0].clone();
        if last["buildComplete"] == json!(true) {
            return last;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
    panic!(
        "build {id} never reported itself complete within {SETTLE_DEADLINE:?}; last read {last}"
    )
}

/// RULE: a build of the assembled emulator settles on a terminal status and mints the report
/// its buildspec's `reports` section declared, whose files a coverage read can then page.
#[test]
fn a_build_settles_and_mints_the_report_its_buildspec_declares() {
    std::thread::Builder::new()
        .name("codebuild-assembled-build".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build the suite's runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The whole rule, against ONE assembled router.
async fn drive() {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    // Every call below carries a credential scope (which names the Region and the service)
    // without a computed signature, as the other suites of this crate drive the emulator.
    router.set_request_authentication(false);

    let role = codebuild_role(&router, "assembled-build-role").await;
    let group = served(
        &router,
        "CreateReportGroup",
        json!({
            "name": "assembled-coverage",
            "type": "CODE_COVERAGE",
            "exportConfig": {"exportConfigType": "NO_EXPORT"},
        }),
    )
    .await;
    let group_arn = group["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the group carries an ARN, got {group}"))
        .to_string();

    // The build writes an LCOV tracefile covering two source files and declares it as the
    // group's raw data, in the `LCOVINFO` format the buildspec reference lists for a
    // code-coverage section.
    let buildspec = format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - \"mkdir -p coverage\"\n      \
         - \"printf 'SF:src/a.js\\\\nDA:1,1\\\\nDA:2,0\\\\nend_of_record\\\\nSF:src/b.js\\\\n\
         DA:1,2\\\\nend_of_record\\\\n' > coverage/lcov.info\"\n\
         reports:\n  \"{group_arn}\":\n    files:\n      - \"lcov.info\"\n    \
         base-directory: coverage\n    file-format: LCOVINFO\n"
    );
    served(
        &router,
        "CreateProject",
        json!({
            "name": "assembled-build",
            "source": {"type": "NO_SOURCE", "buildspec": buildspec},
            "artifacts": {"type": "NO_ARTIFACTS"},
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/amazonlinux-x86_64-standard:5.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role,
        }),
    )
    .await;

    let started = served(
        &router,
        "StartBuild",
        json!({"projectName": "assembled-build"}),
    )
    .await;
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("StartBuild must mint a build, got {started}"))
        .to_string();

    let build = settled(&router, &id).await;
    // The published `StatusType` catalogue, less the one value that is not terminal.
    let terminal = ["SUCCEEDED", "FAILED", "FAULT", "TIMED_OUT", "STOPPED"];
    let status = build["buildStatus"].as_str().unwrap_or_default().to_string();
    assert!(
        terminal.contains(&status.as_str()),
        "expected a terminal buildStatus out of {terminal:?}, got {status:?} ({build})"
    );
    assert_eq!(
        status, "SUCCEEDED",
        "every command of this build exits zero, so it must have succeeded, got {build}"
    );

    let listed = served(
        &router,
        "ListReportsForReportGroup",
        json!({"reportGroupArn": group_arn}),
    )
    .await;
    let arns: Vec<String> = listed["reports"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        arns.len(),
        1,
        "the declared group must hold the one run the build minted, got {listed}"
    );
    assert_eq!(
        build["reportArns"],
        json!(arns),
        "the build must name the run it minted, got {build}"
    );

    let described = served(
        &router,
        "DescribeCodeCoverages",
        json!({"reportArn": arns[0]}),
    )
    .await;
    let files: Vec<(String, i64, i64)> = described["codeCoverages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["filePath"].as_str().unwrap_or_default().to_string(),
                entry["linesCovered"].as_i64().unwrap_or_default(),
                entry["linesMissed"].as_i64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        files,
        vec![
            ("src/a.js".to_string(), 1, 1),
            ("src/b.js".to_string(), 1, 0),
        ],
        "expected one entry per source file the tracefile named, got {described}"
    );
}

/// The phase a build is in before it is placed on a machine, and the one it reports once it has
/// ended (`smithy_query(query="shape",shape="BuildPhaseType")`: SUBMITTED, QUEUED,
/// PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS,
/// FINALIZING, COMPLETED).
const QUEUED_PHASE: &str = "QUEUED";
/// See [`QUEUED_PHASE`].
const COMPLETED_PHASE: &str = "COMPLETED";

/// The file every build of the table below writes, and what it holds.
const PRODUCED_FILE: &str = "built.txt";
/// See [`PRODUCED_FILE`].
const PRODUCED_CONTENTS: &str = "produced";

/// One shape a client starts a build with, and what the settled build must then show.
struct Shape {
    /// The case, named in every assertion.
    case: &'static str,
    /// The buildspec the project carries.
    buildspec: String,
    /// The members `CreateProject` carries beyond the common ones.
    project: Value,
    /// The members `StartBuild` carries beyond the project it names.
    start: Value,
    /// The report group one report must land in, for a shape whose buildspec declares one.
    reports_in: Option<String>,
    /// The key the destination bucket must then hold, for a shape that sends its output there.
    object_key: Option<String>,
    /// The `queuedTimeoutInMinutes` the settled build must report.
    queued_timeout: i64,
    /// The environment variable the settled build must report, for a shape that overrides one.
    variable: Option<(&'static str, &'static str)>,
}

/// RULE: a build of the assembled emulator is a terminal-state resource WHATEVER it is started
/// with — it leaves its `QUEUED` phase, walks its phases and settles on a terminal
/// `StatusType` with `buildComplete` true, `endTime` set and `currentPhase` `COMPLETED`, and
/// what its run put in another service's store is really there.
///
/// The rows differ along what the rule generalises over: the overrides the start carries (none,
/// a queued timeout, an environment variable), what the buildspec declares (nothing, a report
/// group), and where the build's output goes (nowhere, a bucket key, a second destination of
/// its own).
#[test]
fn a_build_of_any_shape_settles_on_the_assembled_emulator() {
    std::thread::Builder::new()
        .name("codebuild-assembled-shapes".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build the suite's runtime");
            runtime.block_on(drive_shapes());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The whole rule, against ONE assembled router.
async fn drive_shapes() {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    router.set_request_authentication(false);
    let role = codebuild_role(&router, "assembled-shapes-role").await;

    // The bucket the rows that send their output somewhere write to, created in the service
    // that OWNS buckets — so what those rows read back is what the build really put there.
    let bucket = "assembled-shapes-output";
    let (status, body) = send(
        &router,
        "s3",
        "PUT",
        &format!("/{bucket}"),
        &[],
        Bytes::from(format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        )),
    )
    .await;
    assert_eq!(
        status,
        200,
        "setup: CreateBucket({bucket:?}) must succeed, got {status} / {}",
        String::from_utf8_lossy(&body)
    );

    let group = served(
        &router,
        "CreateReportGroup",
        json!({
            "name": "assembled-shapes-tests",
            "type": "TEST",
            "exportConfig": {"exportConfigType": "NO_EXPORT"},
        }),
    )
    .await;
    let group_arn = group["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the group carries an ARN, got {group}"))
        .to_string();

    // A buildspec whose build phase writes the one file the rows declare as their output.
    let writes = format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - \"printf \
         {PRODUCED_CONTENTS} > {PRODUCED_FILE}\"\n"
    );
    let shapes = [
        Shape {
            case: "a build with nothing overridden, delivering its log where a project does by \
                   default",
            buildspec: writes.clone(),
            project: json!({}),
            start: json!({}),
            reports_in: None,
            object_key: None,
            // The wait CodeBuild resolves an unset `queuedTimeoutInMinutes` to: eight hours.
            queued_timeout: 480,
            variable: None,
        },
        Shape {
            case: "a build whose queued timeout is overridden",
            buildspec: writes.clone(),
            project: json!({}),
            start: json!({"queuedTimeoutInMinutesOverride": 10}),
            reports_in: None,
            object_key: None,
            queued_timeout: 10,
            variable: None,
        },
        Shape {
            case: "a build given an environment variable its project carries none of",
            buildspec: writes.clone(),
            project: json!({}),
            start: json!({"environmentVariablesOverride": [
                {"name": "ONLY_ON_THE_BUILD", "value": "from-the-start", "type": "PLAINTEXT"},
            ]}),
            reports_in: None,
            object_key: None,
            queued_timeout: 480,
            variable: Some(("ONLY_ON_THE_BUILD", "from-the-start")),
        },
        Shape {
            case: "a build whose buildspec declares a test report group",
            buildspec: format!(
                "version: 0.2\nphases:\n  build:\n    commands:\n      - \"printf '<testsuite \
                 name=\\\"s\\\" tests=\\\"1\\\"><testcase name=\\\"t\\\"/></testsuite>' > \
                 results.xml\"\nreports:\n  \"{group_arn}\":\n    files:\n      - \
                 \"results.xml\"\n    file-format: JUNITXML\n"
            ),
            project: json!({}),
            start: json!({}),
            reports_in: Some(group_arn.clone()),
            object_key: None,
            queued_timeout: 480,
            variable: None,
        },
        Shape {
            case: "a build whose output goes to a bucket, unzipped at one key",
            buildspec: format!(
                "{writes}artifacts:\n  files:\n    - \"{PRODUCED_FILE}\"\n"
            ),
            project: json!({}),
            start: json!({"artifactsOverride": {
                "type": "S3",
                "location": bucket,
                "name": "bundle",
                "packaging": "NONE",
                "namespaceType": "NONE",
            }}),
            reports_in: None,
            object_key: Some(format!("bundle/{PRODUCED_FILE}")),
            queued_timeout: 480,
            variable: None,
        },
        Shape {
            case: "a build carrying a second output destination of its own",
            buildspec: format!(
                "{writes}artifacts:\n  files:\n    - \"{PRODUCED_FILE}\"\n  \
                 secondary-artifacts:\n    second:\n      files:\n        - \
                 \"{PRODUCED_FILE}\"\n"
            ),
            project: json!({"secondaryArtifacts": [{
                "type": "NO_ARTIFACTS",
                "artifactIdentifier": "second",
            }]}),
            start: json!({"secondaryArtifactsOverride": [{
                "type": "S3",
                "location": bucket,
                "path": "secondary",
                "name": "two",
                "packaging": "NONE",
                "namespaceType": "NONE",
                "artifactIdentifier": "second",
            }]}),
            reports_in: None,
            object_key: Some(format!("secondary/two/{PRODUCED_FILE}")),
            queued_timeout: 480,
            variable: None,
        },
    ];

    for (index, shape) in shapes.iter().enumerate() {
        let case = shape.case;
        let project = format!("assembled-shape-{index}");
        let mut body = json!({
            "name": project,
            "source": {"type": "NO_SOURCE", "buildspec": shape.buildspec},
            "artifacts": {"type": "NO_ARTIFACTS"},
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/amazonlinux-x86_64-standard:5.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role,
        });
        if let (Value::Object(target), Value::Object(extra)) = (&mut body, shape.project.clone()) {
            target.extend(extra);
        }
        served(&router, "CreateProject", body).await;

        let mut start = json!({"projectName": project});
        if let (Value::Object(target), Value::Object(extra)) = (&mut start, shape.start.clone()) {
            target.extend(extra);
        }
        let started = served(&router, "StartBuild", start).await;
        let begun = started["build"].clone();
        let id = begun["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartBuild must mint a build, got {started}"))
            .to_string();
        // A build is announced in flight: the phase it is in before a machine takes it is the
        // one every client that waits on a build polls out of.
        assert_eq!(
            (
                begun["buildStatus"].as_str(),
                begun["currentPhase"].as_str(),
                begun["buildComplete"].as_bool(),
            ),
            (Some("IN_PROGRESS"), Some(QUEUED_PHASE), Some(false)),
            "case {case:?}: a minted build is in flight in its {QUEUED_PHASE} phase, got {begun}"
        );

        // THE RULE: it leaves that phase and settles, whatever it was started with.
        let build = settled(&router, &id).await;
        assert_eq!(
            (
                build["buildStatus"].as_str(),
                build["currentPhase"].as_str(),
                build["buildComplete"].as_bool(),
                build["endTime"].is_number(),
            ),
            (Some("SUCCEEDED"), Some(COMPLETED_PHASE), Some(true), true),
            "case {case:?}: every command of this build exits zero, so it settles SUCCEEDED at \
             {COMPLETED_PHASE} with an end instant, got {build}"
        );
        let reached: Vec<&str> = build["phases"]
            .as_array()
            .map(|phases| {
                phases
                    .iter()
                    .filter_map(|phase| phase["phaseType"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            (reached.first().copied(), reached.last().copied()),
            (Some("SUBMITTED"), Some(COMPLETED_PHASE)),
            "case {case:?}: a settled build reports the phases it walked, got {reached:?}"
        );
        assert_eq!(
            build["queuedTimeoutInMinutes"].as_i64(),
            Some(shape.queued_timeout),
            "case {case:?}: the settled build reports the queue wait it ran with, got {build}"
        );

        if let Some((name, value)) = shape.variable {
            let held: Vec<(String, String)> = build["environment"]["environmentVariables"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|entry| {
                    (
                        entry["name"].as_str().unwrap_or_default().to_string(),
                        entry["value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert!(
                held.contains(&(name.to_string(), value.to_string())),
                "case {case:?}: the build runs with the variable it was given, got {held:?}"
            );
            let kept = served(&router, "BatchGetProjects", json!({"names": [project]})).await;
            let project_variables = kept["projects"][0]["environment"]["environmentVariables"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert!(
                project_variables.is_empty(),
                "case {case:?}: an override never mutates the project, got {kept}"
            );
        }

        if let Some(group) = shape.reports_in.as_deref() {
            let listed = served(
                &router,
                "ListReportsForReportGroup",
                json!({"reportGroupArn": group}),
            )
            .await;
            let arns: Vec<String> = listed["reports"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                build["reportArns"],
                json!(arns),
                "case {case:?}: the group holds the run the build minted, got {listed}"
            );
            assert_eq!(
                arns.len(),
                1,
                "case {case:?}: the declared group holds one run, got {listed}"
            );
        }

        if let Some(key) = shape.object_key.as_deref() {
            // Read through Amazon S3's own listing rather than out of the build record: a
            // build reports an artifact only if the object store really holds it.
            let (status, body) = send(
                &router,
                "s3",
                "GET",
                &format!("/{bucket}?list-type=2"),
                &[],
                Bytes::new(),
            )
            .await;
            let body = String::from_utf8_lossy(&body).to_string();
            assert_eq!(
                status, 200,
                "case {case:?}: ListObjectsV2({bucket:?}) answered {status}: {body}"
            );
            let keys = crate::query_wire::elements(&body, "Key");
            assert!(
                keys.contains(&key.to_string()),
                "case {case:?}: expected the bucket to hold {key:?}, got {keys:?}"
            );
        }
    }
}

// The same terminal-state rule over the shape whose run reaches a KEY and a bucket POLICY — a
// build whose report group exports its raw data to Amazon S3 under a customer CMK, into a bucket
// whose policy admits only the build's own service role — is pinned by the CodeBuild crate's own
// `tests/all/claimed_run_is_a_lease.rs`, which mounts IAM, CloudWatch Logs, Amazon S3 and KMS
// beside CodeBuild on one engine the way the assembled emulator does. It is NOT driven here as
// well: this target links every service crate of the workspace, and the x86-64 release refuses to
// link a binary whose code reaches further than the limit the merge gate measures, which this
// suite's share of that reach is already at.
