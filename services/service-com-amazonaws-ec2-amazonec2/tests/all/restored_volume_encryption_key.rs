// SPDX-License-Identifier: CC0-1.0

//! Which CMK protects a volume `CreateVolume` restores from a snapshot, and how EC2 words
//! the refusal of a key named without the encryption it belongs to. Driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! The rules under test are:
//!
//! 1. A VOLUME IS PROTECTED BY THE KEY THE REQUEST NAMES, AND OTHERWISE BY THE KEY OF THE
//!    SNAPSHOT IT RESTORES: "volumes that are created from encrypted snapshots are also
//!    automatically encrypted" (`CreateVolume`), and `Volume$KmsKeyId` reports "the KMS key
//!    that was used to protect the volume encryption key for the volume" — so a restore that
//!    names no key carries the SOURCE SNAPSHOT's key, a restore that names one carries that
//!    one, and a volume that is not encrypted at all carries no key. The same reading
//!    `CopyVolumes` and `CopySnapshot` give their own source's key.
//! 2. ONE `ClientToken` NAMES ONE RESTORED VOLUME: the token is compared on what the request
//!    DECIDES, and a restore decides its key the same way twice, so a replayed token answers
//!    with the volume it minted rather than `IdempotentParameterMismatch`.
//! 3. A KEY NAMED WITHOUT `Encrypted` IS REFUSED AS A PARAMETER DEPENDENCY, in EC2's own
//!    sentence — "The parameter [KmsKeyId] requires the parameter Encrypted to be set.",
//!    with the member the request GAVE in brackets — and nothing is stored.
//!
//! Each table row is a distinct input along what the rules generalise over: the form the key
//! reference takes (key ARN, key id, alias), whether the source snapshot is encrypted,
//! whether the restore names a key of its own, whether it asks for a size larger than the
//! snapshot, and whether the create restores a snapshot at all — so no row is the
//! specification. The suite sees no AWS KMS: this crate's own tests mount EC2 alone, and the
//! reference a volume reports is the one its record holds either way (the cross-service half
//! — the data-key request EBS makes of KMS for the volume, and its encryption context — is
//! pinned in `core/router/tests/all/ec2_volume_data_key_names_the_volume_in_kms.rs`).

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};
use super::volume_lifecycle::{p, zone_name, REGION};

/// The account every generated emulator presents, which is the account a key ARN of this
/// endpoint names.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// EC2's whole sentence for a parameter that only has a meaning together with another one
/// the request left out — spelled out here rather than imported from the service crate, so a
/// wrong constant in the implementation cannot make this suite pass.
const DEPENDENCY_CODE: &str = "InvalidParameterDependency";
const DEPENDENCY_MESSAGE: &str =
    "The parameter [KmsKeyId] requires the parameter Encrypted to be set.";

/// Two key identifiers of the four forms `CreateVolumeRequest$KmsKeyId` admits ("key ID, key
/// alias, key ARN, alias ARN"), and an alias, so a row can show the volume carries whichever
/// form its key was named by rather than a form the handler assembles.
const FIRST_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";
const SECOND_KEY_ID: &str = "abcd1234-34cd-56ef-12ab-567890ab1234";
const AN_ALIAS: &str = "alias/ExampleAlias";

/// A key ARN of this endpoint's Region and account naming `key_id`.
fn key_arn(key_id: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{key_id}")
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call signed for the Region this suite works in.
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Seed one snapshot of `size` GiB, taken from a volume encrypted under `key` (or from a
/// plain volume when `key` is `None`), and answer its id.
async fn seed_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    size: i32,
    key: Option<&str>,
) -> String {
    let mut params = vec![
        p("AvailabilityZone", zone_name(0)),
        p("Size", size.to_string()),
    ];
    if let Some(key) = key {
        params.push(p("Encrypted", "true"));
        params.push(p("KmsKeyId", key));
    }
    let (status, created) = op(router, "CreateVolume", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: seeding the source volume must be served, got {status} with {created}"
    );
    let source_id = element(&created, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports an id, got {created}"));
    assert_eq!(
        element(&created, "kmsKeyId").as_deref(),
        key,
        "case {case:?}: the source volume is protected by the key it named, got {created}"
    );

    let (status, snapshot) = op(router, "CreateSnapshot", &[p("VolumeId", &source_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: snapshotting the source must be served, got {status} with {snapshot}"
    );
    assert_eq!(
        element(&snapshot, "kmsKeyId").as_deref(),
        key,
        "case {case:?}: a snapshot of an encrypted volume carries that volume's key, got \
         {snapshot}"
    );
    element(&snapshot, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSnapshot reports an id, got {snapshot}"))
}

/// One row of the restore table.
struct RestoreRow {
    case: &'static str,
    /// The key the SOURCE snapshot is encrypted under, and `None` for a plain source.
    snapshot_key: Option<String>,
    /// The size of the source snapshot, in GiB.
    snapshot_size: i32,
    /// The key the restore names, and `None` for a restore that names none.
    restore_key: Option<String>,
    /// Whether the restore asks for encryption itself.
    restore_encrypted: bool,
    /// The size the restore asks for, and `None` for one that takes the snapshot's.
    restore_size: Option<i32>,
    /// The key the restored volume must be protected by.
    expected_key: Option<String>,
    /// The encryption state it must report.
    expected_encrypted: bool,
}

/// RULE 1: the restored volume is encrypted under the key the request names, and otherwise
/// under the key of the snapshot it restores — reported by the create and by a later read.
#[tokio::test]
async fn a_restored_volume_carries_the_snapshots_key_unless_the_request_names_another() {
    let rows = vec![
        RestoreRow {
            case: "an encrypted snapshot under a key ARN, restored naming no key",
            snapshot_key: Some(key_arn(FIRST_KEY_ID)),
            snapshot_size: 8,
            restore_key: None,
            restore_encrypted: false,
            restore_size: None,
            expected_key: Some(key_arn(FIRST_KEY_ID)),
            expected_encrypted: true,
        },
        RestoreRow {
            case: "an encrypted snapshot under a bare key id, restored naming no key",
            snapshot_key: Some(FIRST_KEY_ID.to_string()),
            snapshot_size: 1,
            restore_key: None,
            restore_encrypted: false,
            restore_size: None,
            expected_key: Some(FIRST_KEY_ID.to_string()),
            expected_encrypted: true,
        },
        RestoreRow {
            case: "an encrypted snapshot under an alias, restored larger than itself",
            snapshot_key: Some(AN_ALIAS.to_string()),
            snapshot_size: 4,
            restore_key: None,
            restore_encrypted: false,
            restore_size: Some(40),
            expected_key: Some(AN_ALIAS.to_string()),
            expected_encrypted: true,
        },
        RestoreRow {
            case: "an encrypted snapshot restored under a second key",
            snapshot_key: Some(key_arn(FIRST_KEY_ID)),
            snapshot_size: 8,
            restore_key: Some(key_arn(SECOND_KEY_ID)),
            restore_encrypted: true,
            restore_size: None,
            expected_key: Some(key_arn(SECOND_KEY_ID)),
            expected_encrypted: true,
        },
        RestoreRow {
            case: "a plain snapshot restored as it stands",
            snapshot_key: None,
            snapshot_size: 2,
            restore_key: None,
            restore_encrypted: false,
            restore_size: None,
            expected_key: None,
            expected_encrypted: false,
        },
        RestoreRow {
            case: "a plain snapshot restored encrypted under a named key",
            snapshot_key: None,
            snapshot_size: 2,
            restore_key: Some(key_arn(SECOND_KEY_ID)),
            restore_encrypted: true,
            restore_size: Some(6),
            expected_key: Some(key_arn(SECOND_KEY_ID)),
            expected_encrypted: true,
        },
        RestoreRow {
            case: "a plain snapshot restored encrypted under no named key",
            snapshot_key: None,
            snapshot_size: 2,
            restore_key: None,
            restore_encrypted: true,
            restore_size: None,
            expected_key: None,
            expected_encrypted: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let snapshot_id = seed_snapshot(
            &router,
            case,
            row.snapshot_size,
            row.snapshot_key.as_deref(),
        )
        .await;

        let mut params = vec![
            p("AvailabilityZone", zone_name(0)),
            p("SnapshotId", &snapshot_id),
        ];
        if let Some(size) = row.restore_size {
            params.push(p("Size", size.to_string()));
        }
        if row.restore_encrypted {
            params.push(p("Encrypted", "true"));
        }
        if let Some(key) = row.restore_key.as_deref() {
            params.push(p("KmsKeyId", key));
        }
        let (status, restored) = op(&router, "CreateVolume", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the restore must be served, got {status} with {restored}"
        );
        assert_eq!(
            element(&restored, "kmsKeyId"),
            row.expected_key,
            "case {case:?}: expected the restored volume under {:?}, got {restored}",
            row.expected_key
        );
        assert_eq!(
            element(&restored, "encrypted").as_deref(),
            Some(if row.expected_encrypted { "true" } else { "false" }),
            "case {case:?}: expected encrypted {}, got {restored}",
            row.expected_encrypted
        );
        assert_eq!(
            element(&restored, "snapshotId").as_deref(),
            Some(snapshot_id.as_str()),
            "case {case:?}: the volume names the snapshot it restores, got {restored}"
        );
        assert_eq!(
            element(&restored, "size").as_deref(),
            Some(
                row.restore_size
                    .unwrap_or(row.snapshot_size)
                    .to_string()
                    .as_str()
            ),
            "case {case:?}: expected the restored size, got {restored}"
        );

        // ROUND TRIP: the key is STORED, not just answered — a later read reports the same
        // one.
        let volume_id = element(&restored, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: the restore reports an id, got {restored}"));
        let (status, described) = op(
            &router,
            "DescribeVolumes",
            &indexed("VolumeId", &[&volume_id]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeVolumes must be served, got {status} with {described}"
        );
        assert_eq!(
            element(&described, "kmsKeyId"),
            row.expected_key,
            "case {case:?}: expected the stored key {:?}, got {described}",
            row.expected_key
        );
        assert_eq!(
            element(&described, "encrypted").as_deref(),
            Some(if row.expected_encrypted { "true" } else { "false" }),
            "case {case:?}: expected the stored encryption state, got {described}"
        );
    }
}

/// RULE 2: one `ClientToken` names one restored volume — the key a restore inherits is
/// decided the same way on a replay, so the replay answers with the volume the token minted.
#[tokio::test]
async fn one_client_token_names_one_restored_volume() {
    let rows: [(&str, Option<String>, Option<String>); 3] = [
        (
            "a restore inheriting its snapshot's key",
            Some(key_arn(FIRST_KEY_ID)),
            None,
        ),
        (
            "a restore naming a key of its own",
            Some(key_arn(FIRST_KEY_ID)),
            Some(key_arn(SECOND_KEY_ID)),
        ),
        ("a restore of a plain snapshot", None, None),
    ];

    for (case, snapshot_key, restore_key) in rows {
        let router = emulator();
        let snapshot_id = seed_snapshot(&router, case, 4, snapshot_key.as_deref()).await;
        let mut params = vec![
            p("AvailabilityZone", zone_name(0)),
            p("SnapshotId", &snapshot_id),
            p("ClientToken", "one-token-one-restore"),
        ];
        if let Some(key) = restore_key.as_deref() {
            params.push(p("Encrypted", "true"));
            params.push(p("KmsKeyId", key));
        }

        let (first_status, first) = op(&router, "CreateVolume", &params).await;
        assert_eq!(
            first_status, 200,
            "case {case:?}: the first restore must be served, got {first_status} with {first}"
        );
        let (second_status, second) = op(&router, "CreateVolume", &params).await;
        assert_eq!(
            second_status, 200,
            "case {case:?}: the replay must be served, got {second_status} with {second}"
        );
        assert_eq!(
            element(&second, "volumeId"),
            element(&first, "volumeId"),
            "case {case:?}: one token names one volume, got {first} then {second}"
        );

        let (_, described) = op(&router, "DescribeVolumes", &[]).await;
        assert_eq!(
            elements(&described, "volumeId").len(),
            2,
            "case {case:?}: the replay creates no second volume beside the source, got \
             {described}"
        );
    }
}

/// RULE 3: a key named without the request's own `Encrypted` is the parameter DEPENDENCY EC2
/// answers its own code and sentence for, and nothing is created.
///
/// The rows differ along the form the key reference takes and along whether the create
/// restores a snapshot at all, so neither is what the refusal turns on.
#[tokio::test]
async fn a_key_without_encrypted_is_refused_with_ec2s_bracketed_dependency_sentence() {
    let rows: [(&str, String, bool); 4] = [
        ("a key ARN on an empty create", key_arn(FIRST_KEY_ID), false),
        ("a bare key id on an empty create", FIRST_KEY_ID.to_string(), false),
        ("an alias on an empty create", AN_ALIAS.to_string(), false),
        ("a key ARN on a restore", key_arn(SECOND_KEY_ID), true),
    ];

    for (case, key, restores) in rows {
        let router = emulator();
        let mut params = vec![p("AvailabilityZone", zone_name(0)), p("KmsKeyId", &key)];
        let mut expected_volumes = 0;
        if restores {
            let snapshot_id = seed_snapshot(&router, case, 4, None).await;
            params.push(p("SnapshotId", snapshot_id));
            // The volume the source snapshot was taken of.
            expected_volumes = 1;
        } else {
            params.push(p("Size", "4"));
        }

        let (status, body) = op(&router, "CreateVolume", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a key without Encrypted is refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            DEPENDENCY_CODE,
            "case {case:?}: expected {DEPENDENCY_CODE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            DEPENDENCY_MESSAGE,
            "case {case:?}: expected {DEPENDENCY_MESSAGE:?}, got {body}"
        );

        let (_, described) = op(&router, "DescribeVolumes", &[]).await;
        assert_eq!(
            elements(&described, "volumeId").len(),
            expected_volumes,
            "case {case:?}: the refused create stores no volume, got {described}"
        );
    }
}
