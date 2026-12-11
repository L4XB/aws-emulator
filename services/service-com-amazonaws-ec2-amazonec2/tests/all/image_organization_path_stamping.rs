// SPDX-License-Identifier: CC0-1.0

//! The organization path an AMI records: EC2 and AWS Organizations over ONE shared engine,
//! exactly as the assembled router mounts them, driven over each service's own wire.
//!
//! The rule under test: **"Amazon EC2 records the path when the owning account creates the AMI,
//! if the account's organization has image organization path stamping enabled in that Amazon
//! Web Services Region" (`Image$OwnerOrganizationPaths`), in the form the
//! `aws:PrincipalOrgPaths` condition key uses — "the path starts with the organization ID and
//! the root ID, followed by the organizational units (OUs) from the root down to the account's
//! parent" (`OwnerOrganizationPath$Path`) — and "the path doesn't change if the account later
//! moves to another organizational unit or organization, and Amazon EC2 doesn't add it to AMIs
//! that already exist".**
//!
//! The organization, its id and its root id are AWS Organizations' own records, which EC2 keeps
//! no copy of: it READS them over the emulator's in-process callback when the AMI is created.
//! So the cover needs both services, and it mounts the one that OWNS organizations beside this
//! one on a single engine — the way the KMS, Resource Groups and Amazon S3 suites of this crate
//! mount theirs — rather than growing the router's own test binary, which is at its link
//! ceiling. [`super::aws_organizations_integration`] holds the half that needs EC2 alone: with
//! no organization reachable the owner has no path, so nothing is recorded.
//!
//! The rows differ along what the rule generalises over: which operation creates the AMI (a
//! register, and a copy of an AMI that already exists), the feature set the organization was
//! created with, whether stamping was on when the AMI was created, and whether it was turned on
//! or off AFTER the AMI existed.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_organizations_awsorganizationsv20161128 as organizations;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::{Param, param};

/// The Region every call here is signed for: the integration and its features are per Region,
/// so this is the Region stamping is turned on in and the AMIs are created in.
const REGION: &str = "us-west-2";

/// The feature that makes EC2 record the path: the one member of the modelled
/// `AwsOrganizationsFeature` catalog.
const STAMPING: &str = ec2::state::AWS_ORGANIZATIONS_FEATURE_IMAGE_ORGANIZATION_PATH_STAMPING;

/// EC2 and AWS Organizations over ONE shared engine, exactly as the assembled router mounts
/// them, over the state of an account that belongs to NO organization: Organizations is opt-in
/// per account, so mounting its control plane records no membership and a case creates one
/// through its own API.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about these services' behaviour.
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(organizations::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// One EC2 call that must be served, answering its body.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One awsJson1_1 call to AWS Organizations, as that service's own wire, answering the parsed
/// body of a call that must be served.
async fn organizations_call(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &::serde_json::Value,
) -> ::serde_json::Value {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("organizations.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDTEST/20260101/{REGION}/organizations/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSOrganizationsV20161128.{operation}"),
        )
        .body(::bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Organizations request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: ::serde_json::Value =
        ::serde_json::from_slice(response.body()).unwrap_or(::serde_json::Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to be served, got {status} with body {parsed}"
    );
    parsed
}

/// Create the account's organization through Organizations' own API and answer the path its
/// management account has, built the way the condition key words it: the organization id and
/// the root id, both read back out of that service's own answers, and a trailing separator.
async fn organization_path(
    router: &MultiServiceRouter,
    case: &str,
    feature_set: Option<&str>,
) -> String {
    let request = match feature_set {
        None => ::serde_json::json!({}),
        Some(value) => ::serde_json::json!({ "FeatureSet": value }),
    };
    let created = organizations_call(router, case, "CreateOrganization", &request).await;
    let organization_id = created["Organization"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Organization.Id in {created}"))
        .to_string();
    let roots = organizations_call(router, case, "ListRoots", &::serde_json::json!({})).await;
    let root_id = roots["Roots"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Roots[0].Id in {roots}"))
        .to_string();
    format!("{organization_id}/{root_id}/")
}

/// Turn the EC2 integration on for the Region, with the features the call names.
async fn enable_integration(router: &MultiServiceRouter, case: &str, features: &[&str]) {
    let params: Vec<Param> = features
        .iter()
        .enumerate()
        .map(|(index, feature)| param(&format!("Feature.{}", index + 1), feature))
        .collect();
    served(router, case, "EnableAwsOrganizationsManagement", &params).await;
}

/// The AMI id a `RegisterImage` of an instance store-backed AMI named `name` minted.
async fn register_image(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let body = served(
        router,
        case,
        "RegisterImage",
        &[param("Name", name), param("RootDeviceName", "/dev/sda1")],
    )
    .await;
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: no imageId in {body}"))
}

/// The AMI id a `CopyImage` of `source_image_id` named `name` minted.
async fn copy_image(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source_image_id: &str,
) -> String {
    let body = served(
        router,
        case,
        "CopyImage",
        &[
            param("Name", name),
            param("SourceImageId", source_image_id),
            param("SourceRegion", REGION),
        ],
    )
    .await;
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: no imageId in {body}"))
}

/// The organization paths `DescribeImages` reports for `image_id` — none at all for an AMI that
/// recorded none.
async fn reported_paths(router: &MultiServiceRouter, case: &str, image_id: &str) -> Vec<String> {
    let body = served(
        router,
        case,
        "DescribeImages",
        &[param("ImageId.1", image_id)],
    )
    .await;
    assert_eq!(
        element(&body, "imageId").as_deref(),
        Some(image_id),
        "case {case:?}: expected the describe to report {image_id}, got {body}"
    );
    elements(&body, "path")
}

/// An AMI the account creates while stamping is on records its owner's organization path,
/// whichever operation created it; one created with stamping off records none, and neither
/// enabling nor disabling the feature changes an AMI that already exists.
#[tokio::test]
async fn an_ami_records_the_owners_organization_path_while_stamping_is_on() {
    // The feature set the organization is created with, which has no part in the path: the
    // member's own value set, plus the request that omits it.
    for feature_set in [None, Some("ALL"), Some("CONSOLIDATED_BILLING")] {
        let world = match feature_set {
            None => "an organization created with no FeatureSet".to_string(),
            Some(value) => format!("an organization created with FeatureSet={value}"),
        };
        let router = emulator();
        let expected = organization_path(&router, &world, feature_set).await;

        // An AMI created BEFORE stamping was turned on: the integration is off, so nothing is
        // recorded on it.
        let case = format!("{world}: registered before stamping was enabled");
        let before = register_image(&router, &case, "ami-before-stamping").await;
        let paths = reported_paths(&router, &case, &before).await;
        assert!(
            paths.is_empty(),
            "case {case:?}: expected no organization path, got {paths:?}"
        );

        // Stamping on, and an AMI created by each of the two operations that mint one from a
        // caller's request.
        enable_integration(&router, &world, &[STAMPING]).await;
        let case = format!("{world}: registered while stamping was enabled");
        let registered = register_image(&router, &case, "ami-while-stamping").await;
        assert_eq!(
            reported_paths(&router, &case, &registered).await,
            vec![expected.clone()],
            "case {case:?}: expected the register to stamp {expected}"
        );
        let case = format!("{world}: copied while stamping was enabled");
        let copied = copy_image(&router, &case, "ami-copied-while-stamping", &registered).await;
        assert_eq!(
            reported_paths(&router, &case, &copied).await,
            vec![expected.clone()],
            "case {case:?}: expected the copy to stamp {expected}"
        );

        // "Amazon EC2 doesn't add it to AMIs that already exist": turning the feature on
        // changed nothing about the AMI registered before it.
        let case = format!("{world}: the earlier AMI after stamping was enabled");
        let paths = reported_paths(&router, &case, &before).await;
        assert!(
            paths.is_empty(),
            "case {case:?}: expected the earlier AMI to stay unstamped, got {paths:?}"
        );

        // "Disabling image organization path stamping stops Amazon EC2 from recording the
        // organization path on new AMIs. AMIs that already have an organization path keep it."
        served(
            &router,
            &world,
            "DisableAwsOrganizationsFeature",
            &[param("Feature", STAMPING)],
        )
        .await;
        let case = format!("{world}: the stamped AMI after stamping was disabled");
        assert_eq!(
            reported_paths(&router, &case, &registered).await,
            vec![expected.clone()],
            "case {case:?}: expected the stamped AMI to keep {expected}"
        );
        let case = format!("{world}: registered after stamping was disabled");
        let after = register_image(&router, &case, "ami-after-stamping").await;
        let paths = reported_paths(&router, &case, &after).await;
        assert!(
            paths.is_empty(),
            "case {case:?}: expected no organization path on a later AMI, got {paths:?}"
        );
    }
}

/// The path is the ORGANIZATION's, so an account this emulator holds no organization for
/// records nothing however the EC2 side is configured — and the same AMI-creating call records
/// the path once the organization exists.
#[tokio::test]
async fn without_an_organization_there_is_no_path_to_record() {
    let router = emulator();
    let case = "stamping enabled with no organization";
    enable_integration(&router, case, &[STAMPING]).await;

    let unstamped = register_image(&router, case, "ami-with-no-organization").await;
    let paths = reported_paths(&router, case, &unstamped).await;
    assert!(
        paths.is_empty(),
        "case {case:?}: expected no path for an account in no organization, got {paths:?}"
    );

    // The organization, created through its own service by the account that owns the AMIs: the
    // next AMI records the path, which is what makes the answer above about the organization
    // rather than about the feature.
    let case = "stamping enabled, organization created afterwards";
    let expected = organization_path(&router, case, None).await;
    let stamped = register_image(&router, case, "ami-after-the-organization").await;
    assert_eq!(
        reported_paths(&router, case, &stamped).await,
        vec![expected.clone()],
        "case {case:?}: expected the AMI to record {expected}"
    );
    let paths = reported_paths(&router, case, &unstamped).await;
    assert!(
        paths.is_empty(),
        "case {case:?}: expected the earlier AMI to stay unstamped, got {paths:?}"
    );
}
