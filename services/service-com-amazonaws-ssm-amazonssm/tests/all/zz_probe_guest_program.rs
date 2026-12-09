// SPDX-License-Identifier: CC0-1.0

//! The OBJECT BYTES a child of a guest program carries, driven end to end with Systems Manager,
//! Amazon EC2, IAM and Amazon S3 on one engine.
//!
//! RULE under test: THE FILES A CHILD OF A GUEST PROGRAM READS AND WRITES ARE THE MACHINE'S OWN
//! FILES, AS THE BYTES THEY HOLD — so the object a program fetches with `aws s3api get-object`
//! is the object's own bytes on the machine afterwards, whatever is in them and however many of
//! them there are, and the object a program writes from a file of the machine carries that
//! file's bytes. A seam that carried the text those bytes decode to instead would hand the
//! program a corrupted file and keep a corrupted one: the bytes of an object are not a string.
//!
//! This is what every in-guest job that DIGESTS an object depends on — fetch the object, compute
//! over it, write the answer — so a checksum a client reads back is the checksum of the bytes it
//! stored.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the objects over Amazon S3's
//! `restXml` wire.
//!
//! The rows differ along what the rule generalises over: how many bytes the object holds (a
//! short one, and one far past what one line of text would be) and whether those bytes are text
//! at all.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the objects of this suite live in.
const BUCKET: &str = "guest-child-object-bytes";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// Launch an instance that becomes a managed node, running as a role that may read and write the
/// bucket, and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "guest-child-object-bytes"),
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

/// One row: the bytes the program writes onto the machine, named by the KEY the row stores them
/// under — the program holds the catalog below — and how many bytes that comes to.
struct ObjectCase {
    /// What the row is about.
    case: &'static str,
    /// The key the row's object is stored under, which is also what names its bytes to the
    /// program.
    key: &'static str,
    /// How many bytes those are.
    bytes: usize,
}

/// The program each row runs: it writes the row's bytes onto the machine, hands them to the
/// machine's own AWS CLI as a CHILD process, fetches the object back through another child, and
/// prints what came back — its length and whether it is byte for byte what was written.
const PROGRAM: &str = r#"import json, subprocess, sys

REGION = sys.argv[1]
BUCKET = sys.argv[2]
KEY = sys.argv[3]

# The bytes each row of the suite is about, under the key it is stored at.
HELD = {
    "every-byte": bytes(range(256)) * 16,
    "short-text": b"the first line\nand the second\n",
    "one-mebibyte": bytes(range(256)) * 4096,
}
WRITTEN = HELD[KEY]


def aws(*words):
    return subprocess.run(["aws", *words, "--region", REGION], capture_output=True, text=True)


with open("/tmp/written.bin", "wb") as stream:
    stream.write(WRITTEN)
put = aws("s3api", "put-object", "--bucket", BUCKET, "--key", KEY, "--body", "/tmp/written.bin")
got = aws("s3api", "get-object", "--bucket", BUCKET, "--key", KEY, "/tmp/fetched.bin")
with open("/tmp/fetched.bin", "rb") as stream:
    held = stream.read()
print(json.dumps({
    "put": put.returncode,
    "put_errors": put.stderr[-200:],
    "got": got.returncode,
    "got_errors": got.stderr[-200:],
    "length": len(held),
    "same": held == WRITTEN,
}))
"#;

/// RULE: the bytes of the object a guest program's child fetches are the object's own, whatever
/// is in them and however many there are.
#[tokio::test]
async fn the_object_bytes_a_guest_programs_child_carries_are_the_objects_own() {
    let case = "the object bytes a child carries";
    let emulator = Emulator::new();
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
    let instance = node(&emulator, case, "guest-child-object-bytes-role").await;

    let rows = [
        ObjectCase {
            case: "bytes that are no text at all",
            key: "every-byte",
            bytes: 4096,
        },
        ObjectCase {
            case: "a short text object",
            key: "short-text",
            bytes: 30,
        },
        ObjectCase {
            // Far past what one line of a stream holds, and past what a seam carrying text a
            // line at a time would hand over.
            case: "an object of a mebibyte",
            key: "one-mebibyte",
            bytes: 1024 * 1024,
        },
    ];

    for row in rows {
        let script = [
            "set -uo pipefail".to_string(),
            "cat > /tmp/carry.py <<'CARRYEOF'".to_string(),
            PROGRAM.to_string(),
            "CARRYEOF".to_string(),
            format!("python3 /tmp/carry.py {REGION} {BUCKET} {}", row.key),
        ];
        let lines: Vec<&str> = script.iter().map(String::as_str).collect();
        let command_id = send(&emulator, row.case, &instance, &lines).await;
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
        assert_eq!(
            (
                printed["put"].as_i64(),
                printed["got"].as_i64(),
                printed["length"].as_u64(),
                printed["same"].as_bool(),
            ),
            (Some(0), Some(0), Some(row.bytes as u64), Some(true)),
            "case {:?}: expected the {} bytes the program wrote to come back unchanged, got \
             {printed}",
            row.case,
            row.bytes
        );

        // ... and the object the bucket holds is as long as the bytes the program wrote, read
        // back through the front door rather than through the guest.
        let (status, length, _etag) = emulator.s3_head(&format!("/{BUCKET}/{}", row.key)).await;
        assert_eq!(
            (status, length.as_deref()),
            (200, Some(row.bytes.to_string().as_str())),
            "case {:?}: the bucket must hold the bytes the child wrote",
            row.case
        );
    }
}
