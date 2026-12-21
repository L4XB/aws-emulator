// SPDX-License-Identifier: CC0-1.0

//! WHICH KEY an encrypted EBS volume reports, over every FORM the reference that named it can
//! take — end to end over the wire.
//!
//! The rule: a `KmsKeyId` is a REFERENCE to a key, "Key ID … Key alias … Key ARN … Alias ARN"
//! (`smithy_query(query="doc",shape="CreateVolumeRequest",member="KmsKeyId")`), so a read of
//! the volume names the KEY — the ARN the service that owns the key answers for that reference
//! (`kms:DescribeKey`'s `KeyMetadata$Arn`) — whichever form the request used. WHICH form it was
//! decides nothing; the key it names does. The CREATE's own answer names the reference it was
//! given, the key not having been resolved at the instant the request was accepted: "Amazon Web
//! Services authenticates the KMS key asynchronously" (the same member).
//!
//! The rows span what the rule generalises over: the four reference forms the member
//! publishes, the kind of key behind them (a customer managed key this suite mints and the
//! Amazon Web Services managed key behind the predefined `alias/aws/ebs` alias), an encrypted
//! volume that names no key at all, and HOW the volume came into being — one a caller created,
//! one a LAUNCH created for the instance's root device, and one COPIED from another volume,
//! because all three are volumes of the same account.
//!
//! No row writes the expected ARN out: each reads it back from AWS KMS, which is where a key's
//! own name comes from, so a wrong ARN built in the implementation cannot make a case pass.
//!
//! Every call drives the real HTTP path: an `ec2Query` form POST through the router's
//! `dispatch` for Amazon EC2 and an `awsJson1_1` POST for AWS KMS, with the two mounted on ONE
//! shared engine exactly as the assembled router mounts them. Nothing reaches into either
//! service's state struct.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, indexed};
use super::launch_volume_encryption_key::{
    emulator, key, kms_ok, launch, request_mapping, root_device, Params, POLL_DEADLINE,
    POLL_INTERVAL, REGION,
};

/// The zone every created volume of this suite is placed in: one of the Region every call is
/// signed for.
const ZONE: &str = "us-west-2a";

/// The predefined Amazon Web Services alias of the managed key Amazon EBS encrypts with when a
/// volume names no key of its own — "alias/aws/ebs" as KMS publishes it.
const AWS_MANAGED_EBS_ALIAS: &str = "alias/aws/ebs";

/// The state a volume whose key served it settles in.
const AVAILABLE: &str = "available";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// The ARN AWS KMS reports for the reference `reference` — the key's own name, read from the
/// service that owns it rather than built here.
async fn key_arn_of(router: &MultiServiceRouter, case: &str, reference: &str) -> String {
    let described = kms_ok(router, case, "DescribeKey", json!({ "KeyId": reference })).await;
    described["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeKey must name the key's ARN, got {described}")
        })
        .to_string()
}

/// One alias of this account for the key `target_key_id`, answering the alias name.
async fn alias(router: &MultiServiceRouter, case: &str, name: &str, target_key_id: &str) -> String {
    let alias_name = format!("alias/{name}");
    kms_ok(
        router,
        case,
        "CreateAlias",
        json!({ "AliasName": alias_name.clone(), "TargetKeyId": target_key_id }),
    )
    .await;
    alias_name
}

/// The `(partition, account)` of an ARN AWS KMS itself minted, so the alias ARN built below
/// carries this emulator's own partition and account rather than values written out here.
fn partition_and_account(case: &str, key_arn: &str) -> (String, String) {
    let segments: Vec<&str> = key_arn.split(':').collect();
    assert!(
        segments.len() >= 6 && segments[0] == "arn" && segments[2] == "kms",
        "case {case:?}: expected a KMS key ARN, got {key_arn:?}"
    );
    (segments[1].to_string(), segments[4].to_string())
}

/// One `CreateVolume` in [`ZONE`] with `extra` beside the members every row carries, answering
/// its status and body.
async fn create_volume(router: &MultiServiceRouter, extra: Params) -> (u16, String) {
    let mut params = vec![
        p("AvailabilityZone", ZONE),
        p("VolumeType", "gp3"),
        p("Size", "4"),
    ];
    params.extend(extra);
    call(router, REGION, "CreateVolume", &params).await
}

/// One `DescribeVolumes` narrowed to `volume_id`, as its body.
async fn described(router: &MultiServiceRouter, case: &str, volume_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeVolumes",
        &indexed("VolumeId", &[volume_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeVolumes must answer 200, got {status} with {body}"
    );
    body
}

/// The body `DescribeVolumes` answers for `volume_id` once the clock-owed `creating` ->
/// `available` move has fallen due.
///
/// Looked for until [`POLL_DEADLINE`] passes rather than waited out, so the answer is the one
/// the clock settled on however fast the host runs.
async fn until_available(router: &MultiServiceRouter, case: &str, volume_id: &str) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let body = described(router, case, volume_id).await;
        if element(&body, "status").as_deref() == Some(AVAILABLE) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {volume_id} must reach {AVAILABLE}, last answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the case, the `KmsKeyId` the create carries, and the key the volume must report —
/// `None` for a row that must report no key at all.
type KeyRow = (String, Option<String>, Option<String>);

/// RULE: every READ of a created volume names the ARN of the KEY its `KmsKeyId` resolved to,
/// whichever of the four reference forms the request used, while the CREATE's own answer names
/// the supplied reference. An encrypted disk with no explicit reference inherits the EBS default.
#[tokio::test]
async fn a_created_volume_reports_the_key_its_reference_resolved_to() {
    let router = emulator();
    let case = "the key the rows name";

    // One customer managed key KMS minted, with an alias of its own, and the Amazon Web
    // Services managed key behind the predefined EBS alias: each key's own name comes from KMS.
    let key_id = key(&router, case).await;
    let key_arn = key_arn_of(&router, case, &key_id).await;
    let alias_name = alias(&router, case, "volume-key-reference-forms", &key_id).await;
    let (partition, account) = partition_and_account(case, &key_arn);
    let alias_arn = format!("arn:{partition}:kms:{REGION}:{account}:{alias_name}");
    let managed_arn = key_arn_of(
        &router,
        "the Amazon Web Services managed EBS key",
        AWS_MANAGED_EBS_ALIAS,
    )
    .await;

    let rows: Vec<KeyRow> = vec![
        (
            "the key named by its key id".to_string(),
            Some(key_id.clone()),
            Some(key_arn.clone()),
        ),
        (
            "the same key named by its key ARN".to_string(),
            Some(key_arn.clone()),
            Some(key_arn.clone()),
        ),
        (
            "the same key named by an alias of it".to_string(),
            Some(alias_name.clone()),
            Some(key_arn.clone()),
        ),
        (
            "the same key named by that alias's ARN".to_string(),
            Some(alias_arn.clone()),
            Some(key_arn.clone()),
        ),
        (
            "the Amazon Web Services managed EBS key named by its predefined alias".to_string(),
            Some(AWS_MANAGED_EBS_ALIAS.to_string()),
            Some(managed_arn.clone()),
        ),
        (
            "an encrypted volume naming no key of its own".to_string(),
            None,
            Some(managed_arn.clone()),
        ),
    ];

    for (case, reference, expected) in rows {
        let mut extra = vec![p("Encrypted", "true")];
        if let Some(reference) = reference.as_deref() {
            extra.push(p("KmsKeyId", reference));
        }
        let (status, body) = create_volume(&router, extra).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateVolume must answer 200, got {status} with {body}"
        );
        let volume_id = element(&body, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeId, got {body}"));

        // An explicit reference is echoed on creation. Without one, the regional EBS
        // selection has already been resolved before the volume was accepted.
        let on_create = reference.as_ref().unwrap_or(&managed_arn);
        assert_eq!(
            element(&body, "kmsKeyId").as_ref(),
            Some(on_create),
            "case {case:?}: unexpected creation key in {body}"
        );

        // ROUND TRIP: the KEY is stored, so every later read of the volume answers it — and the
        // key served the volume, which therefore comes into being rather than being taken back.
        let described = until_available(&router, &case, &volume_id).await;
        assert_eq!(
            element(&described, "kmsKeyId"),
            expected,
            "case {case:?}: expected {volume_id} to report the key {expected:?} for the \
             reference {reference:?}, got {described}"
        );
        assert_eq!(
            element(&described, "encrypted").as_deref(),
            Some("true"),
            "case {case:?}: {volume_id} is encrypted, got {described}"
        );
    }
}

/// The volume id the instance `instance_id` holds at `device`, looked for until it is reported:
/// a launch mints the volumes it creates for the instance it answered with.
async fn launched_volume(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    device: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            REGION,
            "DescribeVolumes",
            &[
                p("Filter.1.Name", "attachment.instance-id"),
                p("Filter.1.Value.1", instance_id),
                p("Filter.2.Name", "attachment.device"),
                p("Filter.2.Value.1", device),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeVolumes must answer 200, got {status} with {body}"
        );
        if let Some(volume_id) = element(&body, "volumeId") {
            return volume_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} must hold a volume at {device}, last answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE SAME RULE where the volume was created by a LAUNCH rather than by a caller: the root
/// volume of an instance whose block device mapping names a key by an alias reports that key's
/// ARN too.
#[tokio::test]
async fn a_launched_volume_reports_the_key_its_reference_resolved_to() {
    let router = emulator();
    let case = "the key the launch names";
    let device = root_device(&router, case).await;
    let key_id = key(&router, case).await;
    let key_arn = key_arn_of(&router, case, &key_id).await;
    let alias_name = alias(&router, case, "launched-volume-key-form", &key_id).await;

    // The two forms a launch's mapping may spell the SAME key by that are not the key's own
    // name: its id and an alias of it.
    for (case, reference) in [
        ("the launch names the key by its id", key_id.clone()),
        ("the launch names the key by an alias", alias_name.clone()),
    ] {
        let mapping = request_mapping(&device, &[("Encrypted", "true"), ("KmsKeyId", &reference)]);
        let (status, body) = launch(&router, &mapping).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the launch must be served, got {status} with {body}"
        );
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch reports its instance: {body}"));
        let volume_id = launched_volume(&router, case, &instance_id, &device).await;
        let described = described(&router, case, &volume_id).await;
        assert_eq!(
            element(&described, "kmsKeyId").as_deref(),
            Some(key_arn.as_str()),
            "case {case:?}: expected {volume_id} to report the key {key_arn:?} for the \
             reference {reference:?}, got {described}"
        );
    }
}

/// THE SAME RULE where the volume is a COPY of another: a copy encrypted under a key its
/// request names by a reference reports that key, and a copy that takes its SOURCE's key
/// reports the key the source is under.
#[tokio::test]
async fn a_volume_copy_reports_the_key_its_reference_resolved_to() {
    let router = emulator();
    let case = "the key the copies name";
    let key_id = key(&router, case).await;
    let key_arn = key_arn_of(&router, case, &key_id).await;
    let alias_name = alias(&router, case, "volume-copy-key-form", &key_id).await;

    // (the case, the KmsKeyId the copy names, whether the SOURCE is encrypted under the key)
    let rows = [
        (
            "the copy names the key by an alias",
            Some(alias_name.clone()),
            false,
        ),
        (
            "the copy names the key by its id",
            Some(key_id.clone()),
            false,
        ),
        ("the copy takes the key its source is under", None, true),
    ];

    for (case, reference, encrypted_source) in rows {
        let mut source_extra = vec![p("Encrypted", "true")];
        if encrypted_source {
            source_extra.push(p("KmsKeyId", alias_name.clone()));
        }
        let (status, body) = create_volume(&router, source_extra).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the source volume must be created, got {status} with {body}"
        );
        let source_id = element(&body, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: the source reports its id, got {body}"));
        // The source must exist as a volume of the account before it can be copied.
        until_available(&router, case, &source_id).await;

        let mut params = vec![p("SourceVolumeId", source_id.clone())];
        if let Some(reference) = reference.as_deref() {
            params.push(p("Encrypted", "true"));
            params.push(p("KmsKeyId", reference));
        }
        let (status, body) = call(&router, REGION, "CopyVolumes", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CopyVolumes must answer 200, got {status} with {body}"
        );
        let copy_id = element(&body, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: the copy reports its id, got {body}"));
        let described = described(&router, case, &copy_id).await;
        assert_eq!(
            element(&described, "kmsKeyId").as_deref(),
            Some(key_arn.as_str()),
            "case {case:?}: expected the copy {copy_id} to report the key {key_arn:?} for the \
             reference {reference:?}, got {described}"
        );
    }
}
