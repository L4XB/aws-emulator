// SPDX-License-Identifier: CC0-1.0

//! What a script's own CAPTURE of a refused `aws` command holds, in full: the text a probe
//! compares, read back through Run Command with Systems Manager, Amazon EC2, IAM, AWS STS and
//! Amazon S3 on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test, the capture half of
//! [`super::run_command_cli_diagnostics_in_the_guest`]'s: what the CLI writes about a command it
//! could not carry out is ONE line, the CLI's own diagnostic (`aws: [ERROR]: <sentence>`), so a
//! script that collects its command's diagnostics the way a probe does —
//! `ERR=$(… 2>&1 >/dev/null)`, the form that takes the diagnostics alone — holds exactly that
//! line and nothing else, and the status it reads beside it is the one the CLI exited with.
//!
//! Why a client cares: a probe inside a machine does not read the invocation's streams, it reads
//! its OWN variable, and it compares that text against the refusal it expects. A capture that
//! differs from what the CLI writes — by a prefix, by an extra line, by a line it collected from
//! somewhere else — is a comparison no such probe can make.
//!
//! The suite's sibling tables the command groups and the failures the rule generalises over; this
//! one pins the WHOLE captured line for the refusal a least-privilege probe is written around.

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, AL2023_NAME_PATTERN,
};
use super::guest_instance_profile_identity::{online, profile_carrying_role, settled_invocation};

/// The bucket the write addresses, which the node's role carries no statement for.
const BUCKET: &str = "guest-cli-capture";

/// The role the node runs as, and the instance profile carrying it.
const ROLE: &str = "guest-cli-capture-role";
const PROFILE: &str = "guest-cli-capture-profile";

/// The key the refused write names.
const KEY: &str = "refused/report";

/// What the CLI writes in FRONT of a diagnostic of its own, written out rather than read off the
/// implementation's constant so a wrong prefix there cannot make this suite pass.
const DIAGNOSTIC_PREFIX: &str = "aws: [ERROR]: ";

/// The status the CLI exits with when the service refused its request ("254 -- The command was
/// successfully parsed and a request was made to the specified service but the service returned
/// an error", AWS CLI return codes).
const SERVICE_REFUSED: &str = "254";

/// The `name=[value]` lines the script reported, as a map from the name to the value.
fn reported(written: &str) -> std::collections::BTreeMap<String, String> {
    written
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once("=[")?;
            Some((name.to_string(), rest.strip_suffix(']')?.to_string()))
        })
        .collect()
}

/// RULE: the script's capture of the refused command holds the CLI's own diagnostic, whole.
#[tokio::test]
async fn a_scripts_capture_holds_the_whole_diagnostic_the_cli_wrote() {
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
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;

    // The script a probe is written as: the write it expects to be refused, with the command's
    // diagnostics captured ALONE — its own output thrown away — and the status read beside them.
    let commands = vec![
        format!("B={BUCKET}"),
        format!("K={KEY}"),
        "ERR=$(aws s3api put-object --bucket \"$B\" --key \"$K\" 2>&1 >/dev/null)".to_string(),
        "echo \"rc=[$?]\"".to_string(),
        "echo \"err=[$ERR]\"".to_string(),
    ];
    let invocation: Value = settled_invocation(&emulator, case, &instance, &commands).await;
    let written = invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let said = reported(&written);
    let value = |name: &str| said.get(name).cloned().unwrap_or_default();

    assert_eq!(
        value("rc"),
        SERVICE_REFUSED,
        "case {case:?}: expected the status the CLI gives a service error, got {:?} (whole report \
         {written:?})",
        value("rc")
    );
    // The sentence Amazon S3 refuses a write no statement of the caller's documents allows with,
    // behind the CLI's own prefix — the whole of what the script captured.
    let expected = format!(
        "{DIAGNOSTIC_PREFIX}An error occurred (AccessDenied) when calling the PutObject \
         operation: User: arn:aws:sts::{}:assumed-role/{ROLE}/{instance} is not authorized to \
         perform: s3:PutObject on resource: \"arn:aws:s3:::{BUCKET}/{KEY}\" because no \
         identity-based policy allows the s3:PutObject action",
        engine::emulator_account_id()
    );
    assert_eq!(
        value("err"),
        expected,
        "case {case:?}: expected the capture to hold {expected:?}, got {:?}",
        value("err")
    );
}
