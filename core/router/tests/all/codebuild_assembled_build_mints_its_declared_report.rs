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
