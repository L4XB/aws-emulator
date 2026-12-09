// SPDX-License-Identifier: CC0-1.0

//! The CHILD PROCESSES a program running in a node's guest starts, driven end to end with
//! Systems Manager, Amazon EC2, IAM and Amazon S3 on one engine.
//!
//! RULE under test: A CHILD A PROGRAM OF A GUEST STARTS IS RESOLVED AGAINST THE PROGRAMS THAT
//! GUEST HAS — the same catalog the machine's own shell runs a command line out of. So an
//! in-guest program that shells out to the AWS CLI the image ships makes that CLI's real calls,
//! whichever form it starts it in (the program and its operands, or a command line through the
//! machine's shell), and a name the machine has no program for is still the command search
//! ending with nothing.
//!
//! This is the universal shape of a worker a client ships to a machine it can only reach from
//! inside the VPC: the script writes a program, the program loops, and each pass of that loop
//! runs `aws …` to take its input and to write its result. A guest whose programs are
//! unreachable from its own programs runs none of that — the worker's first call fails with the
//! error the language raises for a program that is not there, and nothing the client ships is
//! ever performed.
//!
//! Every case goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the objects the children write
//! over Amazon S3's `restXml` wire. The node is the managed node the launched instance became
//! (`tests/all/ec2_instance_managed_nodes.rs`), and the send and the read are the shared ones
//! the sibling guest suites drive (`tests/all/run_command_in_the_guest.rs`).
//!
//! The rows differ along what the rule generalises over: the FORM the child is started in (the
//! program and its operands, a command line through the shell, the shell helper of the
//! operating-system module), WHICH program of the machine it names (the AWS CLI, the
//! interpreter itself), what the child's own streams and status carry, and the two names a
//! machine provides no program for.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the children write into.
const BUCKET: &str = "guest-child-programs-bucket";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The bucket the instance's role may NOT write, which is what a refused call of the CLI is
/// made against.
const FORBIDDEN_BUCKET: &str = "guest-child-programs-forbidden";

/// The status the CLI answers when the service refused the call: "254 -- … the service returned
/// an error" (AWS CLI return codes).
const SERVICE_ERROR: i64 = 254;

/// Launch an instance that becomes a managed node, running as a role that may write the one
/// bucket below, and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    // The scoped grant the children need beside the agent's own: the role may read and write
    // the objects of ONE bucket, so a call against any other is refused by Amazon S3 itself.
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "guest-child-programs"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["s3:PutObject", "s3:GetObject"],
                            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Create `name` as a bucket of this Region.
async fn bucket(emulator: &Emulator, case: &str, name: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{name}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
}

/// One row: a program the script hands the guest's interpreter, and the one JSON line it is
/// expected to print.
struct ChildCase {
    /// What the row is about.
    case: &'static str,
    /// The body of the program, as the lines of the here-document the script carries.
    program: String,
    /// The key the row's child writes, when it writes one.
    key: Option<&'static str>,
    /// The members the printed line must carry.
    expected: Value,
}

/// The helper every row's program starts its children through, which keeps each row's own body
/// to the one child it is about: it reports the status, the two streams and whatever the call
/// raised, as one JSON line.
const HELPER: &str = r#"import json, os, subprocess
def started(**asked):
    try:
        done = subprocess.run(capture_output=True, text=True, **asked)
    except OSError as refused:
        return {'raised': type(refused).__name__}
    return {'status': done.returncode, 'out': done.stdout, 'err': done.stderr}
"#;

/// The script that writes the file a transfer carries and then runs `program` in the guest's
/// interpreter, as the lines of one Run Command script.
fn script(program: &str) -> Vec<String> {
    vec![
        "set -uo pipefail".to_string(),
        "printf '%s' body-of-the-child > /tmp/child-body".to_string(),
        "python3 - <<'PYEOF'".to_string(),
        format!("{HELPER}{program}"),
        "PYEOF".to_string(),
    ]
}

/// RULE: a child a program of the guest starts is resolved against the machine's own programs,
/// so the AWS CLI the image ships is reachable from inside an in-guest program — in either form
/// a child is started in — and a name the machine has no program for is not.
#[tokio::test]
async fn a_guest_programs_child_runs_the_machines_own_programs() {
    let case = "the children of a guest program";
    let emulator = Emulator::new();
    bucket(&emulator, case, BUCKET).await;
    bucket(&emulator, case, FORBIDDEN_BUCKET).await;
    let instance = node(&emulator, case, "guest-child-programs-role").await;

    let rows = [
        ChildCase {
            case: "the CLI as the program and its operands",
            program: format!(
                "print(json.dumps(started(args=['aws', 's3api', 'put-object', '--bucket', \
                 '{BUCKET}', '--key', 'argv-form', '--body', '/tmp/child-body', '--region', \
                 '{REGION}'])))\n"
            ),
            key: Some("argv-form"),
            expected: json!({"status": 0}),
        },
        ChildCase {
            case: "the CLI as a command line through the machine's shell",
            program: format!(
                "print(json.dumps(started(args='aws s3api put-object --bucket {BUCKET} --key \
                 shell-form --body /tmp/child-body --region {REGION}', shell=True)))\n"
            ),
            key: Some("shell-form"),
            expected: json!({"status": 0}),
        },
        ChildCase {
            case: "the CLI through the shell helper of the operating-system module",
            program: format!(
                "print(json.dumps({{'status': os.waitstatus_to_exitcode(os.system('aws s3api \
                 put-object --bucket {BUCKET} --key system-form --body /tmp/child-body \
                 --region {REGION} > /dev/null'))}}))\n"
            ),
            key: Some("system-form"),
            expected: json!({"status": 0}),
        },
        ChildCase {
            case: "a call the service refuses, reported on the child's own streams",
            program: format!(
                "done = started(args=['aws', 's3api', 'put-object', '--bucket', \
                 '{FORBIDDEN_BUCKET}', '--key', 'refused', '--body', '/tmp/child-body', \
                 '--region', '{REGION}'])\n\
                 print(json.dumps({{'status': done['status'], 'said': 'An error occurred' in \
                 done['err'], 'out': done['out']}}))\n"
            ),
            key: None,
            expected: json!({"status": SERVICE_ERROR, "said": true, "out": ""}),
        },
        ChildCase {
            case: "the interpreter itself, which is a program of the machine too",
            program: "print(json.dumps(started(args=['python3', '-c', 'print(6 * 7)'])))\n"
                .to_string(),
            key: None,
            expected: json!({"status": 0, "out": "42\n", "err": ""}),
        },
        ChildCase {
            case: "a name the machine has no program for",
            program: "print(json.dumps(started(args=['definitely-not-a-program'])))\n"
                .to_string(),
            key: None,
            expected: json!({"raised": "FileNotFoundError"}),
        },
        ChildCase {
            case: "the same name as a command line, which the shell answers for itself",
            program: "done = started(args='definitely-not-a-program', shell=True)\n\
                      print(json.dumps({'status': done['status'], 'said': 'command not found' \
                      in done['err']}))\n"
                .to_string(),
            key: None,
            expected: json!({"status": 127, "said": true}),
        },
    ];

    for row in rows {
        let lines = script(&row.program);
        let commands: Vec<&str> = lines.iter().map(String::as_str).collect();
        let command_id = send(&emulator, row.case, &instance, &commands).await;
        finish_due(&emulator, &command_id);
        let answered = finished(&emulator, row.case, &command_id, &instance).await;
        assert_eq!(
            (
                answered["Status"].as_str(),
                answered["ResponseCode"].as_i64(),
            ),
            (Some("Success"), Some(0)),
            "case {:?}: the program must run in the guest, got {answered}",
            row.case
        );
        let printed: Value = answered["StandardOutputContent"]
            .as_str()
            .and_then(|text| serde_json::from_str(text.trim()).ok())
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the one line the program prints, got {answered}",
                    row.case
                )
            });
        for (member, expected) in row.expected.as_object().expect("an object of members") {
            assert_eq!(
                &printed[member],
                expected,
                "case {:?}: expected {member} {expected}, got {printed}",
                row.case
            );
        }
        if let Some(key) = row.key {
            let (status, length, _etag) = emulator.s3_head(&format!("/{BUCKET}/{key}")).await;
            assert_eq!(
                (status, length.as_deref()),
                (200, Some("body-of-the-child".len().to_string().as_str())),
                "case {:?}: the child's own call must have written {key}",
                row.case
            );
        }
    }
}
