// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the STORAGE a SageMaker Studio space is provisioned with: the
//! EBS volume `SpaceSettings$SpaceStorageSettings` reports, and the defaults a space that
//! named none inherits.
//!
//! `EbsStorageSettings$EbsVolumeSizeInGb` is "the size of an EBS storage volume for a space"
//! and the two `DefaultEbsStorageSettings` above a space — the owner user profile's
//! `UserSettings$SpaceStorageSettings` and the domain's
//! `DefaultSpaceSettings$SpaceStorageSettings` — are each "a collection of default EBS
//! storage settings that apply to spaces created within a domain or user profile". So the
//! rule under test is that EVERY space carries a volume size, the nearest default decides it
//! where the create named none, and both readers of a space report it: `DescribeSpace` inside
//! `SpaceSettings` and `ListSpaces` inside each summary's `SpaceSettingsSummary`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, driving the
//! real `CreateDomain` -> `CreateUserProfile` -> `CreateSpace` chain, so the defaults a space
//! inherits are the ones its own domain and owner were created with.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    DOMAIN_STATUS_IN_SERVICE, SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB,
};

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::studio_user_profiles::{EXECUTION_ROLE, POLL_INTERVAL, SETTLE_DEADLINE};

/// The Region every case signs for.
const REGION: &str = "us-east-1";

/// The largest EBS volume a space may be given, i.e. `SpaceEbsVolumeSizeInGb`'s modelled
/// `range 5..16384` ceiling. Used as one row's own size, so the table spans that range's
/// whole width.
const LARGEST_SPACE_EBS_VOLUME_SIZE_IN_GB: i64 = 16_384;

/// The `DefaultEbsStorageSettings` naming `size` as the volume spaces inherit. Both members
/// are modelled required, so both travel.
fn storage_defaults(size: i64) -> Value {
    json!({
        "DefaultEbsStorageSettings": {
            "DefaultEbsVolumeSizeInGb": size,
            "MaximumEbsVolumeSizeInGb": LARGEST_SPACE_EBS_VOLUME_SIZE_IN_GB
        }
    })
}

/// Create a domain carrying `default_space_settings` and answer the `DomainId` SageMaker
/// minted, once the domain reports `InService` — a domain admits members only then.
async fn settled_domain(
    emulator: &Emulator,
    case: &str,
    domain_name: &str,
    default_space_settings: Option<Value>,
) -> String {
    let mut request = json!({
        "DomainName": domain_name,
        "AuthMode": "IAM",
        "DefaultUserSettings": { "ExecutionRole": EXECUTION_ROLE },
        "VpcId": "vpc-0a1b2c3d",
        "SubnetIds": ["subnet-0a1b2c3d"]
    });
    if let Some(settings) = default_space_settings {
        request["DefaultSpaceSettings"] = settings;
    }
    let (status, created) = emulator.call_in(REGION, "CreateDomain", &request).await;
    assert!(
        status == 200,
        "case {case:?}: expected HTTP 200 from CreateDomain, got {status} with {created}"
    );
    let domain_id = str_field(&created, "DomainId");

    let read = json!({ "DomainId": domain_id });
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) = emulator.call_in(REGION, "DescribeDomain", &read).await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from DescribeDomain, got {status} with {described}"
        );
        if str_field(&described, "Status") == DOMAIN_STATUS_IN_SERVICE {
            return domain_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the domain must reach {DOMAIN_STATUS_IN_SERVICE} on the clock, last \
             read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a user profile carrying `user_settings` in `domain_id`.
async fn user_profile(
    emulator: &Emulator,
    case: &str,
    domain_id: &str,
    name: &str,
    user_settings: Option<Value>,
) {
    let mut request = json!({ "DomainId": domain_id, "UserProfileName": name });
    if let Some(settings) = user_settings {
        request["UserSettings"] = settings;
    }
    let (status, created) = emulator
        .call_in(REGION, "CreateUserProfile", &request)
        .await;
    assert!(
        status == 200,
        "case {case:?}: expected HTTP 200 from CreateUserProfile, got {status} with {created}"
    );
}

/// The `EbsVolumeSizeInGb` a reader reports inside `settings`, wherever that settings
/// document came from — a describe's `SpaceSettings` or a listing's `SpaceSettingsSummary`.
fn reported_volume_size(settings: Option<&Value>) -> Option<i64> {
    settings?
        .get("SpaceStorageSettings")?
        .get("EbsStorageSettings")?
        .get("EbsVolumeSizeInGb")?
        .as_i64()
}

/// One row of the storage table: whose defaults are above the space, what its own create
/// names, and the size it is therefore provisioned with.
struct StorageRow {
    case: &'static str,
    /// Whether the space's domain carries `DefaultSpaceSettings` storage defaults.
    domain_has_defaults: bool,
    /// Whether the space names an owner user profile that carries its own storage defaults.
    owner_has_defaults: Option<bool>,
    /// The `SpaceSettings` the create carries, if any.
    space_settings: Option<Value>,
    expected: i64,
}

/// The volume size the DOMAIN of a row that has defaults hands its spaces.
const DOMAIN_DEFAULT_SIZE: i64 = 100;

/// The volume size the OWNER PROFILE of a row that has defaults hands the spaces it creates:
/// a different value from the domain's, so a row shows WHICH default was read.
const OWNER_DEFAULT_SIZE: i64 = 40;

/// RULE: a space is always provisioned an EBS volume, whose size is the one its own create
/// named, else the one the nearest defaults above it give it — the owner user profile's over
/// the domain's — else the smallest the model admits; and `DescribeSpace` and `ListSpaces`
/// both report that size.
#[tokio::test]
async fn a_space_reports_the_storage_it_was_provisioned_with() {
    let emulator = Emulator::new();

    let rows = [
        StorageRow {
            case: "nothing above it and nothing of its own",
            domain_has_defaults: false,
            owner_has_defaults: None,
            space_settings: None,
            expected: SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB.into(),
        },
        StorageRow {
            case: "a size of its own",
            domain_has_defaults: false,
            owner_has_defaults: None,
            space_settings: Some(json!({
                "SpaceStorageSettings": { "EbsStorageSettings": { "EbsVolumeSizeInGb": 20 } }
            })),
            expected: 20,
        },
        StorageRow {
            case: "settings of its own that name no storage",
            domain_has_defaults: false,
            owner_has_defaults: None,
            space_settings: Some(json!({ "AppType": "JupyterLab" })),
            expected: SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB.into(),
        },
        StorageRow {
            case: "an owner that carries no storage defaults",
            domain_has_defaults: false,
            owner_has_defaults: Some(false),
            space_settings: None,
            expected: SMALLEST_SPACE_EBS_VOLUME_SIZE_IN_GB.into(),
        },
        StorageRow {
            case: "the domain's defaults",
            domain_has_defaults: true,
            owner_has_defaults: None,
            space_settings: None,
            expected: DOMAIN_DEFAULT_SIZE,
        },
        StorageRow {
            case: "its own size over the domain's defaults",
            domain_has_defaults: true,
            owner_has_defaults: None,
            space_settings: Some(json!({
                "SpaceStorageSettings": {
                    "EbsStorageSettings": {
                        "EbsVolumeSizeInGb": LARGEST_SPACE_EBS_VOLUME_SIZE_IN_GB
                    }
                }
            })),
            expected: LARGEST_SPACE_EBS_VOLUME_SIZE_IN_GB,
        },
        StorageRow {
            case: "the owner's defaults over the domain's",
            domain_has_defaults: true,
            owner_has_defaults: Some(true),
            space_settings: None,
            expected: OWNER_DEFAULT_SIZE,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let domain_id = settled_domain(
            &emulator,
            case,
            &format!("space-storage-{index}"),
            row.domain_has_defaults
                .then(|| json!({ "SpaceStorageSettings": storage_defaults(DOMAIN_DEFAULT_SIZE) })),
        )
        .await;

        let space_name = format!("space{index}");
        let mut request = json!({ "DomainId": domain_id, "SpaceName": space_name });
        if let Some(settings) = &row.space_settings {
            request["SpaceSettings"] = settings.clone();
        }
        if let Some(owner_has_defaults) = row.owner_has_defaults {
            let owner = format!("owner{index}");
            let settings = owner_has_defaults
                .then(|| json!({ "SpaceStorageSettings": storage_defaults(OWNER_DEFAULT_SIZE) }));
            user_profile(&emulator, case, &domain_id, &owner, settings).await;
            request["OwnershipSettings"] = json!({ "OwnerUserProfileName": owner });
            // A space an owner owns is that owner's private space.
            request["SpaceSharingSettings"] = json!({ "SharingType": "Private" });
        }

        let (status, created) = emulator.call_in(REGION, "CreateSpace", &request).await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from CreateSpace, got {status} with {created}"
        );

        let read = json!({ "DomainId": domain_id, "SpaceName": space_name });
        let (status, described) = emulator.call_in(REGION, "DescribeSpace", &read).await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from DescribeSpace, got {status} with {described}"
        );
        let size = reported_volume_size(described.get("SpaceSettings"));
        assert!(
            size == Some(row.expected),
            "case {case:?}: expected a {} GiB volume from DescribeSpace, got {described}",
            row.expected
        );
        // The settings the create named are still reported beside the resolved storage.
        if let Some(app_type) = row.space_settings.as_ref().and_then(|settings| settings.get("AppType")) {
            assert!(
                described
                    .get("SpaceSettings")
                    .and_then(|settings| settings.get("AppType"))
                    == Some(app_type),
                "case {case:?}: expected AppType {app_type} to be replayed, got {described}"
            );
        }

        // The listing is how a client inventories storage across a domain's spaces, so the
        // summary reports the same volume the describe does.
        let (status, listed) = emulator
            .call_in(REGION, "ListSpaces", &json!({ "DomainIdEquals": domain_id }))
            .await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from ListSpaces, got {status} with {listed}"
        );
        let summarised: Vec<Option<i64>> = listed
            .get("Spaces")
            .and_then(Value::as_array)
            .map(|spaces| {
                spaces
                    .iter()
                    .map(|space| reported_volume_size(space.get("SpaceSettingsSummary")))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            summarised == vec![Some(row.expected)],
            "case {case:?}: expected the listing to summarise one {} GiB volume, got {listed}",
            row.expected
        );
    }
}
