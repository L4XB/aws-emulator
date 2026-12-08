// SPDX-License-Identifier: CC0-1.0

//! What a managed node's guest READS BACK about an `aws` command that did not carry out, with
//! Systems Manager, Amazon EC2, IAM, AWS STS and Amazon S3 on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: the AWS CLI reports a command it could not carry out through a diagnostic of
//! its OWN — the program's name, the severity and then the sentence, `aws: [ERROR]: <sentence>` —
//! on standard error, whichever group's command it was and whether what stopped it was a service
//! that refused the call (the sentence the CLI words a refusal in) or something the CLI itself
//! could not do (a local path it was pointed at and could not read). The high-level transfer
//! commands of `aws s3` are outside it: those report a transfer that was not made in their own
//! words (`<verb> failed: <ends> <why>`) with no such prefix, which is why a script can tell the
//! two apart.
//!
//! Why a client cares: an in-guest script is the only observation point inside a machine, and a
//! script that collects what its command wrote compares that text — a probe asserting that a
//! least-privilege policy really refused a write reads the diagnostic line the CLI wrote, so a
//! line missing the program's own prefix is a line no such probe recognises, however right the
//! sentence behind it.
//!
//! The rows differ along what the rule generalises over: WHICH command group's command failed
//! (`s3api`, `ssm`, the high-level `s3`), WHAT stopped it (a service's refusal, a service's
//! not-found answer, a local file the CLI could not read, a transfer that was not made) and the
//! status each exits with.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, AL2023_NAME_PATTERN, REGION,
};
use super::guest_instance_profile_identity::{online, profile_carrying_role, settled_invocation};

/// The bucket the rows address, which the node's role carries no statement for at all.
const BUCKET: &str = "guest-cli-diagnostics";

/// The role the node runs as, and the instance profile carrying it.
const ROLE: &str = "guest-cli-diagnostics-role";
const PROFILE: &str = "guest-cli-diagnostics-profile";

/// What the CLI writes in FRONT of a diagnostic of its own: its program name and the severity of
/// what it is reporting. Written out here rather than read off the implementation's constant, so
/// a wrong prefix in the implementation cannot make this suite pass.
const DIAGNOSTIC_PREFIX: &str = "aws: [ERROR]: ";

/// The statuses the CLI exits with (AWS CLI return codes): "254 -- The command was successfully
/// parsed and a request was made to the specified service but the service returned an error",
/// "255 -- General error" for a command the CLI itself could not carry out, and "1 -- Limited
/// errors … for `s3` commands, this means at least one or more s3 transfers failed".
const SERVICE_REFUSED: i64 = 254;
const COMMAND_FAILED: i64 = 255;
const TRANSFER_FAILED: i64 = 1;

/// The statement the node's role carries, so a read of a parameter is answered by the parameter
/// store's own verdict rather than by IAM's: `AmazonSSMManagedInstanceCore` carries no
/// `ssm:GetParameter`.
const PARAMETER_READ_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["ssm:GetParameter"],"Resource":"*"}]}"#;

/// The local path one row points the CLI's `--body` at, which the guest holds no file at.
const ABSENT_BODY: &str = "/tmp/absent-body";

/// The key one row addresses the object store at, which the bucket holds nothing at.
const ABSENT_KEY: &str = "absent/object";

/// The key the refused write names.
const REFUSED_KEY: &str = "refused/report";

/// What a row expects the guest to have read back on standard error.
enum Diagnostic {
    /// The WHOLE line, for a row whose sentence is fixed by the rule and by the request.
    Whole(String),
    /// What the line must BEGIN with, for a row whose sentence carries words the service chose.
    Opening(String),
}

/// One row: the command line the script runs, the status it exits with, what it writes on
/// standard error, and whether that line is a diagnostic of the CLI's own.
struct Row {
    case: &'static str,
    command: String,
    status: i64,
    diagnostic: Diagnostic,
    /// Whether the CLI reports this as a diagnostic of its own — false for the transfer group,
    /// which reports a transfer that was not made in its own words.
    own: bool,
}

/// The session ARN the guest's calls are made as: a session of the profile's role, named for the
/// instance.
fn session_arn(instance_id: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{instance_id}",
        engine::emulator_account_id()
    )
}

/// The sentence Amazon S3 refuses a write no statement of the caller's own documents allows
/// with, as the CLI words a service's refusal: the fixed text of IAM's default-deny explanation
/// around the session that signed, the action asked for and the object addressed.
fn refused_write(instance_id: &str) -> String {
    format!(
        "An error occurred (AccessDenied) when calling the PutObject operation: User: {} is not \
         authorized to perform: s3:PutObject on resource: \"arn:aws:s3:::{BUCKET}/{REFUSED_KEY}\" \
         because no identity-based policy allows the s3:PutObject action",
        session_arn(instance_id)
    )
}

/// The rows, which need the launched instance's id for the session their refusals name.
fn rows(instance_id: &str) -> Vec<Row> {
    vec![
        Row {
            case: "a write the object store refused, which is the sentence a least-privilege \
                   probe reads",
            command: format!("aws s3api put-object --bucket {BUCKET} --key {REFUSED_KEY}"),
            status: SERVICE_REFUSED,
            diagnostic: Diagnostic::Whole(format!(
                "{DIAGNOSTIC_PREFIX}{}",
                refused_write(instance_id)
            )),
            own: true,
        },
        Row {
            case: "another group's command, refused by the service it addressed",
            command: "aws ssm get-parameter --name /fleet/absent --query Parameter.Value \
                      --output text"
                .to_string(),
            status: SERVICE_REFUSED,
            diagnostic: Diagnostic::Opening(format!(
                "{DIAGNOSTIC_PREFIX}An error occurred (ParameterNotFound) when calling the \
                 GetParameter operation:"
            )),
            own: true,
        },
        Row {
            case: "a command the CLI itself could not carry out, pointed at a file the guest \
                   holds nothing at",
            command: format!(
                "aws s3api put-object --bucket {BUCKET} --key {REFUSED_KEY} --body {ABSENT_BODY}"
            ),
            status: COMMAND_FAILED,
            diagnostic: Diagnostic::Whole(format!(
                "{DIAGNOSTIC_PREFIX}The user-provided path {ABSENT_BODY} does not exist."
            )),
            own: true,
        },
        Row {
            case: "a high-level transfer that was not made, which the CLI reports in its own \
                   words",
            command: format!("aws s3 cp s3://{BUCKET}/{ABSENT_KEY} /tmp/fetched"),
            status: TRANSFER_FAILED,
            diagnostic: Diagnostic::Opening(format!(
                "download failed: s3://{BUCKET}/{ABSENT_KEY} to /tmp/fetched "
            )),
            own: false,
        },
    ]
}

/// RULE: every command of the guest's CLI that did not carry out writes the CLI's own diagnostic,
/// behind the CLI's own prefix — except the transfer group, which reports a transfer that was not
/// made in its own words.
#[tokio::test]
async fn a_guest_reads_the_cli_s_own_diagnostic_of_a_command_that_failed() {
    let case = "a node whose role carries no statement for the object store";
    let emulator = Emulator::new();
    let location = "<CreateBucketConfiguration \
                    xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                    <LocationConstraint>us-west-2</LocationConstraint>\
                    </CreateBucketConfiguration>";
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = profile_carrying_role(&emulator, case, PROFILE, ROLE).await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", ROLE),
                ("PolicyName", "read-fleet-parameters"),
                ("PolicyDocument", PARAMETER_READ_POLICY),
            ],
        )
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;

    for row in rows(&instance) {
        let invocation: Value = settled_invocation(
            &emulator,
            row.case,
            &instance,
            std::slice::from_ref(&row.command),
        )
        .await;
        assert_eq!(
            invocation["ResponseCode"].as_i64(),
            Some(row.status),
            "case {:?}: {:?} must exit {}, got {invocation}",
            row.case,
            row.command,
            row.status
        );
        let written = invocation["StandardOutputContent"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            written, "",
            "case {:?}: a command that did not carry out writes nothing on standard output, got \
             {written:?}",
            row.case
        );
        let said = invocation["StandardErrorContent"]
            .as_str()
            .unwrap_or_default()
            .trim_end()
            .to_string();
        match &row.diagnostic {
            Diagnostic::Whole(expected) => assert_eq!(
                &said, expected,
                "case {:?}: expected the diagnostic {expected:?}, got {said:?}",
                row.case
            ),
            Diagnostic::Opening(opening) => assert!(
                said.starts_with(opening.as_str()),
                "case {:?}: expected a diagnostic beginning {opening:?}, got {said:?}",
                row.case
            ),
        }
        if row.own {
            assert!(
                said.starts_with(DIAGNOSTIC_PREFIX),
                "case {:?}: expected the CLI's own prefix in front of its diagnostic, got \
                 {said:?}",
                row.case
            );
        } else {
            assert!(
                !said.contains(DIAGNOSTIC_PREFIX),
                "case {:?}: expected the transfer command's own words, with no diagnostic prefix \
                 of the CLI's, got {said:?}",
                row.case
            );
        }
    }

    // The refused write landed nothing, and the parameter read was answered by the store the row
    // addressed rather than refused by IAM: both are what make the rows above about the
    // DIAGNOSTIC's wording rather than about which component answered.
    let (status, length, _) = emulator.s3_head(&format!("/{BUCKET}/{REFUSED_KEY}")).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected no object at {REFUSED_KEY}, the write the role withheld, got \
         {status} (content length {length:?})"
    );
    let (status, answered) = emulator
        .ssm(
            REGION,
            "PutParameter",
            &json!({"Name": "/fleet/present", "Type": "String", "Value": "on"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter must be served, got {status}: {answered}"
    );
    let invocation: Value = settled_invocation(
        &emulator,
        case,
        &instance,
        &["aws ssm get-parameter --name /fleet/present --query Parameter.Value --output text"
            .to_string()],
    )
    .await;
    assert_eq!(
        invocation["StandardOutputContent"].as_str().map(str::trim),
        Some("on"),
        "case {case:?}: the role's own read must be answered the value, got {invocation}"
    );
    assert_eq!(
        invocation["StandardErrorContent"].as_str(),
        Some(""),
        "case {case:?}: a command that carried out writes no diagnostic, got {invocation}"
    );
}
