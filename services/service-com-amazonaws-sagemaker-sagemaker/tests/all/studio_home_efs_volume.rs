// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the HOME EFS VOLUME a SageMaker Studio domain is provisioned
//! with, and for the POSIX identity each of its user profiles holds in that volume.
//!
//! `DescribeDomain$HomeEfsFileSystemId` is "the ID of the Amazon Elastic File System managed
//! by this Domain" and `CreateDomain$HomeEfsFileSystemCreation` "indicates whether to create
//! a home EFS file system for the domain. Defaults to Enabled" — so the rule under test is
//! that a domain whose create asked for a volume HAS one and reports the id that addresses
//! it, and a domain that asked for none reports nothing. The volume is a file system of
//! Amazon EFS, so this suite mounts SageMaker and Amazon EFS on ONE shared engine and
//! resolves the reported id THERE, through `DescribeFileSystems`: what the domain reports is
//! a handle the owning service answers for, not an id this emulator invented.
//!
//! `DescribeUserProfile$HomeEfsFileSystemUid` is "the ID of the user's profile in the Amazon
//! Elastic File System volume", and `UserSettings$AutoMountHomeEFS`'s `DefaultAsDomain` "is
//! only supported for user profiles" — so a profile of a domain with a volume is given its
//! own numeric identity in it, and one whose create named no auto-mount setting follows its
//! domain.
//!
//! Every SageMaker call goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, and every
//! Amazon EFS call goes through that same router over its own in-process callback — the very
//! seam `CreateDomain` provisions the volume through.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    DOMAIN_STATUS_IN_SERVICE, FIRST_HOME_EFS_UID, USER_PROFILE_STATUS_IN_SERVICE,
};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::inference_deployment_lifecycle::{str_field, ACCOUNT};
use crate::studio_user_profiles::{POLL_INTERVAL, SETTLE_DEADLINE};

/// The Region every case signs for; a domain's volume is created in the Region the caller
/// addressed, so that is where this suite resolves it too.
const REGION: &str = "us-east-1";

/// An execution role inside `RoleArn`'s modelled pattern, for the `DefaultUserSettings`
/// every `CreateDomain` must carry.
const EXECUTION_ROLE: &str = "arn:aws:iam::123456789012:role/service-role/StudioRole";

/// The modelled bounds a POSIX identity of this service lies between
/// (`CustomPosixUserConfig$Uid` is `range 10000..4000000`), which is the space both a
/// caller-configured identity and a service-allocated one take their values from.
const POSIX_UID_FLOOR: u64 = 10_000;
/// See [`POSIX_UID_FLOOR`].
const POSIX_UID_CEILING: u64 = 4_000_000;

/// SageMaker and Amazon EFS on ONE shared engine, plus an Amazon EFS client over the
/// router's own in-process callback — the seam a domain's volume is created through.
struct Wired {
    router: MultiServiceRouter,
    efs: ::aws_sdk_efs::Client,
}

impl Wired {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; the request below carries a
        // credential scope only so the Region resolved is the one the caller signed for.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_efs_magnolioapiservice_v20150201::EmulatedService::new(engine),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        let efs = ::aws_sdk_efs::Client::from_conf(
            ::aws_sdk_efs::Config::builder()
                .behavior_version(::aws_sdk_efs::config::BehaviorVersion::latest())
                .region(::aws_sdk_efs::config::Region::new(REGION.to_string()))
                .endpoint_url(format!("https://elasticfilesystem.{REGION}.amazonaws.com"))
                .credentials_provider(callback.aws_credentials_provider())
                .http_client(callback.http_client())
                .retry_config(::aws_sdk_efs::config::retry::RetryConfig::disabled())
                .timeout_config(::aws_sdk_efs::config::timeout::TimeoutConfig::disabled())
                .identity_cache(::aws_sdk_efs::config::IdentityCache::no_cache())
                .stalled_stream_protection(
                    ::aws_sdk_efs::config::StalledStreamProtectionConfig::disabled(),
                )
                .build(),
        );
        Self { router, efs }
    }

    /// One SageMaker call over its awsJson1_1 wire, signed for [`REGION`].
    async fn call(&self, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One SageMaker call that must be served.
    async fn ok(&self, case: &str, target: &str, body: &Value) -> Value {
        let (status, answered) = self.call(target, body).await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from {target}, got {status} with {answered}"
        );
        answered
    }

    /// Create the domain `domain_name` with `extra` added to the smallest well-formed create,
    /// and answer the `DomainId` SageMaker minted for it.
    async fn create_domain(&self, case: &str, domain_name: &str, extra: &Value) -> String {
        let mut request = json!({
            "DomainName": domain_name,
            "AuthMode": "IAM",
            "DefaultUserSettings": { "ExecutionRole": EXECUTION_ROLE },
            "VpcId": "vpc-0a1b2c3d",
            "SubnetIds": ["subnet-0a1b2c3d"]
        });
        for (member, value) in extra.as_object().expect("the extra members form an object") {
            request[member.as_str()] = value.clone();
        }
        let created = self.ok(case, "CreateDomain", &request).await;
        str_field(&created, "DomainId")
    }

    /// `DescribeDomain` once the domain has reached `InService`, polled for the CONDITION
    /// rather than for a fixed time.
    async fn settled_domain(&self, case: &str, domain_id: &str) -> Value {
        let read = json!({ "DomainId": domain_id });
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let described = self.ok(case, "DescribeDomain", &read).await;
            if str_field(&described, "Status") == DOMAIN_STATUS_IN_SERVICE {
                return described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the domain must reach {DOMAIN_STATUS_IN_SERVICE} on the clock, \
                 last read {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// `DescribeUserProfile` once the profile has reached `InService`, polled the same way.
    async fn settled_user_profile(&self, case: &str, domain_id: &str, name: &str) -> Value {
        let read = json!({ "DomainId": domain_id, "UserProfileName": name });
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let described = self.ok(case, "DescribeUserProfile", &read).await;
            if str_field(&described, "Status") == USER_PROFILE_STATUS_IN_SERVICE {
                return described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the profile must reach {USER_PROFILE_STATUS_IN_SERVICE} on the \
                 clock, last read {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// What Amazon EFS reports for the file system `file_system_id`, asked through that
    /// service's own API: `None` where it holds none.
    async fn file_system(&self, file_system_id: &str) -> Option<::aws_sdk_efs::types::FileSystemDescription> {
        self.efs
            .describe_file_systems()
            .file_system_id(file_system_id)
            .send()
            .await
            .ok()?
            .file_systems
            .into_iter()
            .flatten()
            .next()
    }
}

/// One row of the home-volume table: what the create asks for, and whether the domain is
/// therefore provisioned a volume.
struct VolumeRow {
    case: &'static str,
    extra: Value,
    has_volume: bool,
}

/// RULE: a domain whose `HomeEfsFileSystemCreation` resolves to `Enabled` — named or
/// defaulted — is provisioned ONE home EFS file system, reports the id Amazon EFS assigned it
/// on every read, and that id resolves to a file system of this account in Amazon EFS; a
/// domain created with `Disabled` is provisioned none and reports none.
#[tokio::test]
async fn a_domains_home_volume_is_a_file_system_amazon_efs_holds() {
    let wired = Wired::new();

    let rows = [
        VolumeRow {
            // "Defaults to Enabled": a create that names nothing still gets a volume.
            case: "the documented default",
            extra: json!({}),
            has_volume: true,
        },
        VolumeRow {
            case: "Enabled named outright",
            extra: json!({ "HomeEfsFileSystemCreation": "Enabled" }),
            has_volume: true,
        },
        VolumeRow {
            // `HomeEfsFileSystemCreation`'s other modelled value
            // (`smithy_query(query="shape", shape="HomeEfsFileSystemCreation")`).
            case: "Disabled named outright",
            extra: json!({ "HomeEfsFileSystemCreation": "Disabled" }),
            has_volume: false,
        },
    ];

    let mut reported: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let domain_name = format!("volume-{}", reported.len());
        let domain_id = wired.create_domain(case, &domain_name, &row.extra).await;
        let described = wired.settled_domain(case, &domain_id).await;
        let file_system_id = described
            .get("HomeEfsFileSystemId")
            .and_then(Value::as_str)
            .map(str::to_string);

        if !row.has_volume {
            assert!(
                file_system_id.is_none(),
                "case {case:?}: a domain provisioned no volume reports no file system, got \
                 {described}"
            );
            continue;
        }

        let Some(file_system_id) = file_system_id else {
            panic!("case {case:?}: the domain must report its home file system, got {described}");
        };
        // The id addresses a file system the OWNING service holds, which is what makes it a
        // handle a client can back up, mount or delete.
        let Some(held) = wired.file_system(&file_system_id).await else {
            panic!(
                "case {case:?}: Amazon EFS must hold the file system {file_system_id:?} the \
                 domain reports"
            );
        };
        assert!(
            held.file_system_id() == file_system_id,
            "case {case:?}: expected Amazon EFS to answer for {file_system_id:?}, got {:?}",
            held.file_system_id()
        );
        assert!(
            held.owner_id() == ACCOUNT,
            "case {case:?}: expected the file system to belong to {ACCOUNT}, got {:?}",
            held.owner_id()
        );
        // Two domains never share one volume, and a read never changes the one a domain has.
        assert!(
            !reported.contains(&file_system_id),
            "case {case:?}: expected a volume no other domain holds, got {file_system_id:?} \
             among {reported:?}"
        );
        let again = wired.settled_domain(case, &domain_id).await;
        assert!(
            again.get("HomeEfsFileSystemId") == described.get("HomeEfsFileSystemId"),
            "case {case:?}: expected the same file system on every read, got {:?} then {:?}",
            described.get("HomeEfsFileSystemId"),
            again.get("HomeEfsFileSystemId")
        );
        reported.push(file_system_id);
    }
    assert!(
        reported.len() == 2,
        "expected the two domains that asked for a volume to report one each, got {reported:?}"
    );
}

/// One row of the user-profile table: what the create carries as `UserSettings`, and the
/// `AutoMountHomeEFS` the profile therefore reports.
struct ProfileRow {
    case: &'static str,
    user_settings: Option<Value>,
    auto_mount: &'static str,
}

/// RULE: every user profile of a domain that has a home volume is allocated its OWN numeric
/// POSIX identity in it — distinct per profile, stable across reads, inside `EfsUid`'s
/// modelled shape and below the floor a caller's own `CustomPosixUserConfig$Uid` must be at —
/// and reports `UserSettings.AutoMountHomeEFS`, which is `DefaultAsDomain` for a profile
/// whose create named no setting of its own.
#[tokio::test]
async fn every_user_profile_holds_its_own_identity_in_the_domains_volume() {
    let wired = Wired::new();

    let rows = [
        ProfileRow {
            case: "no settings at all",
            user_settings: None,
            // "The DefaultAsDomain value is only supported for user profiles": a profile
            // given no setting follows its domain's.
            auto_mount: "DefaultAsDomain",
        },
        ProfileRow {
            case: "settings without an auto-mount value",
            user_settings: Some(json!({ "ExecutionRole": EXECUTION_ROLE })),
            auto_mount: "DefaultAsDomain",
        },
        ProfileRow {
            // `AutoMountHomeEFS`'s other modelled values
            // (`smithy_query(query="shape", shape="AutoMountHomeEFS")`).
            case: "auto-mount named Enabled",
            user_settings: Some(json!({ "AutoMountHomeEFS": "Enabled" })),
            auto_mount: "Enabled",
        },
        ProfileRow {
            case: "auto-mount named Disabled",
            user_settings: Some(json!({
                "ExecutionRole": EXECUTION_ROLE,
                "AutoMountHomeEFS": "Disabled"
            })),
            auto_mount: "Disabled",
        },
    ];

    let domain_id = wired.create_domain("with a volume", "profile-identities", &json!({})).await;
    let described = wired.settled_domain("with a volume", &domain_id).await;
    assert!(
        described.get("HomeEfsFileSystemId").is_some(),
        "setup: the domain must hold a home volume, got {described}"
    );

    let mut allocated: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("user-{index}");
        let mut request = json!({ "DomainId": domain_id, "UserProfileName": name });
        if let Some(settings) = &row.user_settings {
            request["UserSettings"] = settings.clone();
        }
        wired.ok(case, "CreateUserProfile", &request).await;
        let profile = wired.settled_user_profile(case, &domain_id, &name).await;

        let uid = profile
            .get("HomeEfsFileSystemUid")
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some(uid) = uid else {
            panic!("case {case:?}: the profile must report its identity, got {profile}");
        };
        // `EfsUid` is `^\d+$` with `length 0..10`.
        assert!(
            !uid.is_empty() && uid.len() <= 10 && uid.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected a uid `EfsUid` admits, got {uid:?}"
        );
        let value: u64 = uid.parse().expect("the uid is decimal");
        assert!(
            (POSIX_UID_FLOOR..POSIX_UID_CEILING).contains(&value)
                && value >= u64::from(FIRST_HOME_EFS_UID),
            "case {case:?}: expected a uid at {FIRST_HOME_EFS_UID} or above and inside \
             {POSIX_UID_FLOOR}..{POSIX_UID_CEILING}, got {value}"
        );
        assert!(
            !allocated.contains(&uid),
            "case {case:?}: expected an identity no other profile holds, got {uid:?} among \
             {allocated:?}"
        );
        // A read never reallocates it.
        let again = wired.settled_user_profile(case, &domain_id, &name).await;
        assert!(
            again.get("HomeEfsFileSystemUid") == profile.get("HomeEfsFileSystemUid"),
            "case {case:?}: expected the same identity on every read, got {:?} then {:?}",
            profile.get("HomeEfsFileSystemUid"),
            again.get("HomeEfsFileSystemUid")
        );
        allocated.push(uid);

        let reported = profile
            .get("UserSettings")
            .and_then(|settings| settings.get("AutoMountHomeEFS"))
            .and_then(Value::as_str);
        assert!(
            reported == Some(row.auto_mount),
            "case {case:?}: expected AutoMountHomeEFS {:?}, got {profile}",
            row.auto_mount
        );
    }
}

/// RULE: a profile of a domain that was created with NO home volume holds no identity in one,
/// and still reports the auto-mount setting every profile carries.
#[tokio::test]
async fn a_profile_of_a_domain_without_a_volume_holds_no_identity() {
    let wired = Wired::new();
    let case = "no volume";

    let domain_id = wired
        .create_domain(
            case,
            "no-volume",
            &json!({ "HomeEfsFileSystemCreation": "Disabled" }),
        )
        .await;
    wired.settled_domain(case, &domain_id).await;
    let name = "user-without-a-volume";
    wired
        .ok(
            case,
            "CreateUserProfile",
            &json!({ "DomainId": domain_id, "UserProfileName": name }),
        )
        .await;
    let profile = wired.settled_user_profile(case, &domain_id, name).await;

    assert!(
        profile.get("HomeEfsFileSystemUid").is_none(),
        "case {case:?}: a profile with no volume holds no identity in one, got {profile}"
    );
    let reported = profile
        .get("UserSettings")
        .and_then(|settings| settings.get("AutoMountHomeEFS"))
        .and_then(Value::as_str);
    assert!(
        reported == Some("DefaultAsDomain"),
        "case {case:?}: expected AutoMountHomeEFS DefaultAsDomain, got {profile}"
    );
}

/// RULE: `DeleteDomain`'s `RetentionPolicy.HomeEfsFileSystem` decides what becomes of the
/// domain's volume — `Delete` takes the file system away in the service that holds it, and
/// `Retain` (the documented default) leaves it resolvable there.
#[tokio::test]
async fn the_retention_policy_decides_whether_the_volume_outlives_the_domain() {
    let wired = Wired::new();

    // `RetentionType`'s modelled values, plus the request that names no policy at all —
    // "the default is Retain" (`smithy_query(query="shape", shape="RetentionPolicy")`).
    let rows: [(&str, Value, bool); 3] = [
        ("no policy at all", json!({}), true),
        (
            "Retain",
            json!({ "RetentionPolicy": { "HomeEfsFileSystem": "Retain" } }),
            true,
        ),
        (
            "Delete",
            json!({ "RetentionPolicy": { "HomeEfsFileSystem": "Delete" } }),
            false,
        ),
    ];

    for (index, (case, policy, outlives)) in rows.iter().enumerate() {
        let domain_id = wired
            .create_domain(case, &format!("retention-{index}"), &json!({}))
            .await;
        let described = wired.settled_domain(case, &domain_id).await;
        let file_system_id = str_field(&described, "HomeEfsFileSystemId");
        assert!(
            !file_system_id.is_empty(),
            "setup: the domain must hold a home volume, got {described}"
        );

        let mut request = json!({ "DomainId": domain_id });
        for (member, value) in policy.as_object().expect("the policy forms an object") {
            request[member.as_str()] = value.clone();
        }
        wired.ok(case, "DeleteDomain", &request).await;

        let held = wired.file_system(&file_system_id).await;
        assert!(
            held.is_some() == *outlives,
            "case {case:?}: expected the file system {file_system_id:?} to be {} in Amazon EFS, \
             got {:?}",
            if *outlives { "kept" } else { "gone" },
            held.map(|description| description.life_cycle_state().to_string())
        );
    }
}
