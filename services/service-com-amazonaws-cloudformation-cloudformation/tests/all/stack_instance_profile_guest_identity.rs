// SPDX-License-Identifier: CC0-1.0

//! What the GUEST of a stack's instance learns about the identity that stack gave it: the IAM
//! instance profile the declaration attached, and the ROLE that profile carries.
//!
//! RULE: for a caller that reaches an instance's guest with IAM in reach — a Run Command
//! invocation, an agent, any reader that resolves the machine's identity — the metadata service
//! resolves the IAM instance profile the instance runs as against the account's IAM records at
//! the moment of the read and publishes what it finds: `iam/security-credentials/` listing the
//! NAME of the role the profile holds, `iam/info` carrying that profile's own ARN and unique id,
//! and the credentials of that role under its name — whatever created the profile and whatever
//! the profile and the role are named. So an instance whose profile a CloudFormation stack
//! created and attached serves the stack's role to the agents inside it, exactly as one whose
//! profile a client built call by call does.
//!
//! Why this suite is in THIS crate: the chain the rule spans is CloudFormation's — the stack
//! creates the role, puts it in the instance profile it creates, and names that profile on the
//! launch it performs — and the names it uses are the ones IT chose, not a client's. The guest
//! half of the rule (what a machine publishes when it runs as no profile, when nothing resolved
//! its role, and what the credentials document carries) is the Amazon EC2 crate's
//! `tests/all/instance_guest_iam_profile_metadata.rs` and
//! `tests/all/instance_profile_session_identity.rs`; nothing of that is re-asserted here.
//!
//! The rows differ along what the rule generalises over: whether the stack GENERATES the two
//! names or the template states them, whether the profile and the role are named alike or
//! differently, and whether the two IAM entities are created at the account root or under a PATH
//! — which changes the ARN the profile is held under, and therefore the value the resolution has
//! to read the profile back by.
//!
//! Every expected value is read back from the service that OWNS it: the role inside the profile
//! and the profile's unique id from IAM's own `GetInstanceProfile`, the instance id from the
//! stack's output. Nothing here is compared against a name written into the table.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, GuestIdentity};
use emulator_server::CredentialStore;
use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, ec2 as ec2_call, iam, is_service_assigned_id, output_value,
    router_with_engine, settled_stack, xml_text, xml_texts,
};

/// The public Systems Manager parameter every template resolves its AMI from — a name in AWS's
/// own `/aws/service/` hierarchy, which the published catalog answers for, so no template here
/// names an image id this suite invented.
const IMAGE_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The status a stack that deployed reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How long a row waits for the stack's instance to bring its guest up, and how often it looks.
/// Generous on purpose — many times the span a launch owes its boot — so a row does not depend
/// on how fast the host runs.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);

/// One row: how the template names the two IAM entities it declares.
struct Row {
    case: &'static str,
    /// The stack the row is deployed as, so a failure names which row's stack to read.
    stack: &'static str,
    /// `RoleName` the template states, or `None` to let the stack generate it.
    role_name: Option<&'static str>,
    /// `InstanceProfileName` the template states, or `None` to let the stack generate it.
    profile_name: Option<&'static str>,
    /// The `Path` both declarations state, or `None` for the account root. IAM holds an entity
    /// under a name AND a path, and the path is part of the ARN the profile is held under.
    path: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role and a profile the stack names itself",
            stack: "guest-identity-generated",
            role_name: None,
            profile_name: None,
            path: None,
        },
        Row {
            case: "a profile and a role the template names differently",
            stack: "guest-identity-named",
            role_name: Some("guest-identity-host-role"),
            profile_name: Some("guest-identity-host-profile"),
            path: None,
        },
        Row {
            case: "a role and a profile declared under a path",
            stack: "guest-identity-under-a-path",
            role_name: Some("guest-identity-pathed-role"),
            profile_name: Some("guest-identity-pathed-profile"),
            path: Some("/stack/hosts/"),
        },
    ]
}

/// The template one row deploys: the role an instance may assume, the instance profile holding
/// it, and an instance that runs as that profile.
fn row_template(row: &Row) -> String {
    let mut role = json!({
        "AssumeRolePolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "ec2.amazonaws.com" },
                "Action": "sts:AssumeRole",
            }],
        },
        "ManagedPolicyArns": ["arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"],
    });
    let mut profile = json!({ "Roles": [{ "Ref": "HostRole" }] });
    if let Some(name) = row.role_name {
        role["RoleName"] = json!(name);
    }
    if let Some(name) = row.profile_name {
        profile["InstanceProfileName"] = json!(name);
    }
    if let Some(path) = row.path {
        role["Path"] = json!(path);
        profile["Path"] = json!(path);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "HostAmi": {
                "Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                "Default": IMAGE_PARAMETER,
            }
        },
        "Resources": {
            "HostRole": { "Type": "AWS::IAM::Role", "Properties": role },
            "HostProfile": { "Type": "AWS::IAM::InstanceProfile", "Properties": profile },
            "Host": {
                "Type": "AWS::EC2::Instance",
                "Properties": {
                    "ImageId": { "Ref": "HostAmi" },
                    "InstanceType": "t3.micro",
                    "IamInstanceProfile": { "Ref": "HostProfile" },
                }
            }
        },
        "Outputs": {
            "InstanceId": { "Value": { "Ref": "Host" } },
            "RoleName": { "Value": { "Ref": "HostRole" } },
            "ProfileName": { "Value": { "Ref": "HostProfile" } },
        }
    })
    .to_string()
}

/// RULE: the metadata service of a stack's instance serves the role the stack's instance profile
/// carries, and that profile's own ARN and id, read out of IAM.
#[tokio::test]
async fn a_stacks_instance_serves_the_role_its_declared_profile_carries() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let (status, created) = create_stack(
            &router,
            row.stack,
            &row_template(&row),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200 — the stack reports the outcome — got \
             {status} {created}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, CREATE_COMPLETE,
            "case {case:?}: expected {CREATE_COMPLETE}, got {settled:?} in {described}"
        );

        let instance_id = output_value(&described, "InstanceId").unwrap_or_default();
        assert!(
            is_service_assigned_id(&instance_id, "i"),
            "case {case:?}: expected the instance id Amazon EC2 assigned, got {instance_id:?}"
        );
        let declared_role = output_value(&described, "RoleName").unwrap_or_default();
        let declared_profile = output_value(&described, "ProfileName").unwrap_or_default();
        // Both handles are the stack's own: `Ref` on either type returns the NAME the stack
        // created the entity under, which is the handle every IAM call on it takes.
        assert!(
            !declared_role.is_empty() && !declared_profile.is_empty(),
            "case {case:?}: expected the stack to publish the role and profile it created, got \
             {declared_role:?} and {declared_profile:?} in {described}"
        );

        // What the profile really holds, answered by the component that OWNS instance profiles:
        // the role inside it and the unique id it was minted with, which is what the metadata
        // service has to resolve the attachment to.
        let (status, held) = iam(
            &router,
            "GetInstanceProfile",
            &[("InstanceProfileName", declared_profile.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: IAM must hold the profile {declared_profile:?}, got {status}: {held}"
        );
        let held_role = xml_text(&held, "RoleName").unwrap_or_default();
        let held_profile_id = xml_text(&held, "InstanceProfileId").unwrap_or_default();
        // The ARN IAM holds the PROFILE under, told from the role's by the entity its resource
        // names: both are reported inside one answer.
        let held_profile_arn = xml_texts(&held, "Arn")
            .into_iter()
            .find(|arn| arn.contains(":instance-profile/"))
            .unwrap_or_default();
        assert_eq!(
            held_role, declared_role,
            "case {case:?}: expected the profile to hold the role the stack published \
             ({declared_role:?}), got {held_role:?} in {held}"
        );
        assert!(
            !held_profile_id.is_empty(),
            "case {case:?}: expected IAM to report the profile's unique id, got {held}"
        );

        booted(&router, &engine, case, &instance_id).await;

        // ONE credential store for every read of this row, so the listing and the credentials
        // document below are answered out of the same minted session rather than two.
        let credential_store = CredentialStore::default();

        // The role listing: the one line a guest's agent reads to learn which role it runs as.
        let listed = read_in_guest(
            &engine,
            &credential_store,
            case,
            &instance_id,
            "iam/security-credentials/",
        );
        assert_eq!(
            listed,
            vec![held_role.clone()],
            "case {case:?}: expected the metadata service to list the role the stack's profile \
             carries ({held_role:?}), got {listed:?}"
        );

        // The profile document: the ARN and the id IAM holds the attached profile under, under
        // the code AWS's own document carries.
        let document = read_in_guest(&engine, &credential_store, case, &instance_id, "iam/info")
            .join("\n");
        let parsed: Value = serde_json::from_str(&document).unwrap_or_else(|error| {
            panic!("case {case:?}: the profile document must be JSON ({error}): {document:?}")
        });
        assert_eq!(
            parsed["Code"].as_str(),
            Some("Success"),
            "case {case:?}: expected the profile document's own code, got {parsed}"
        );
        let expected_suffix = format!(
            "instance-profile{}{declared_profile}",
            row.path.unwrap_or("/")
        );
        let reported_arn = parsed["InstanceProfileArn"].as_str().unwrap_or_default();
        assert!(
            reported_arn.ends_with(&expected_suffix),
            "case {case:?}: expected an ARN ending {expected_suffix:?}, got {parsed}"
        );
        // ...and it is the whole ARN IAM holds the profile under, so the partition, the account
        // and the path are the owning component's too.
        assert_eq!(
            reported_arn, held_profile_arn,
            "case {case:?}: expected the ARN IAM reports for the profile \
             ({held_profile_arn:?}), got {parsed}"
        );
        assert_eq!(
            parsed["InstanceProfileId"].as_str(),
            Some(held_profile_id.as_str()),
            "case {case:?}: expected the unique id IAM minted for the profile \
             ({held_profile_id:?}), got {parsed}"
        );

        // ...and the identity really is usable from inside the guest: the credentials published
        // UNDER the role's name carry an access key id, which is what an in-guest SDK signs with.
        let credentials = read_in_guest(
            &engine,
            &credential_store,
            case,
            &instance_id,
            &format!("iam/security-credentials/{held_role}"),
        )
        .join("\n");
        let parsed: Value = serde_json::from_str(&credentials).unwrap_or_else(|error| {
            panic!("case {case:?}: the credentials document must be JSON ({error}): {credentials:?}")
        });
        let access_key_id = parsed["AccessKeyId"].as_str().unwrap_or_default();
        assert!(
            !access_key_id.is_empty(),
            "case {case:?}: expected the credentials of {held_role:?} to carry an AccessKeyId, \
             got {parsed}"
        );
    }
}

/// Look at the instance through Amazon EC2's own API until its guest has booted — the write a
/// launch owes the clock, which a read materialises for any caller.
async fn booted(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) =
            ec2_call(router, "DescribeInstances", &[("InstanceId.1", instance_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeInstances must be served, got {status}: {body}"
        );
        let up = {
            let store = engine.state::<Ec2State>();
            let guard = store.lock();
            guard.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the guest of {instance_id} to come up with nothing but the \
             clock running"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// What the machine's metadata service answers a program of its guest that reads `category`, as
/// the lines the read wrote.
///
/// The identity the guest runs under is resolved the way the caller that reaches a guest resolves
/// it — the role's name out of IAM's records and the credentials minted for that role out of the
/// emulator's credential store — so the read is answered by the same machine a Run Command
/// invocation reads. The read itself is IMDSv2: a session token is taken first, which an instance
/// that requires one needs and one that does not accepts.
fn read_in_guest(
    engine: &Arc<engine::InMemoryEngine>,
    credentials: &CredentialStore,
    case: &str,
    instance_id: &str,
    category: &str,
) -> Vec<String> {
    let identity = GuestIdentity {
        iam_role_name: ec2::state::instance_profile_role_name(&**engine, instance_id),
        iam_role_credentials: ec2::state::instance_role_credentials(
            &**engine,
            credentials,
            instance_id,
            SystemTime::now(),
        ),
    };
    let address = ec2::state::metadata_address();
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let run = guard
        .run_in_instance_guest_with(
            instance_id,
            &[
                format!(
                    "TOKEN=$(curl -X PUT http://{address}/latest/api/token \
                     -H \"X-aws-ec2-metadata-token-ttl-seconds: 21600\")"
                ),
                format!(
                    "curl -s -H \"X-aws-ec2-metadata-token: $TOKEN\" \
                     http://{address}/latest/meta-data/{category}"
                ),
            ],
            None,
            &identity,
        )
        .unwrap_or_else(|| {
            panic!("case {case:?}: the booted guest of {instance_id} must perform the read")
        });
    assert_eq!(
        run.status, 0,
        "case {case:?}: the read of {category:?} must run to success, got {} and {:?}",
        run.status, run.output
    );
    run.output
}
