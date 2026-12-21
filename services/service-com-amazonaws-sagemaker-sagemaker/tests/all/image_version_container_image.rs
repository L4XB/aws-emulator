// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the REGISTRY PATH an image version reports: the
//! `ContainerImage` `DescribeImageVersion` answers with for a version created from a base
//! image.
//!
//! The RULE under test, over a TABLE of base images rather than one recorded call:
//!
//! > `DescribeImageVersionResponse$ContainerImage` is "The registry path of the container
//! > image that contains this image version" and `CreateImageVersionRequest$BaseImage` is
//! > "The registry path of the container image to use as the starting point for this
//! > version… an Amazon ECR URI in the following format:
//! > `<acct-id>.dkr.ecr.<region>.amazonaws.com/<repo-name[:tag] or [@digest]>`"
//! > (`smithy_query(query="doc",shape="DescribeImageVersionResponse",member="ContainerImage")`
//! > and the same on `CreateImageVersionRequest$BaseImage`). So the reported path is the
//! > base image the version was created from with its REGISTRY and REPOSITORY components
//! > kept byte for byte, and only what qualified the image inside that repository — a tag,
//! > nothing at all, a digest — resolved to the content digest the registry holding the
//! > image reports, in the `registry/repository[@digest]` form a resolved image path takes.
//! > It is a DATA value naming where the version's image lives, read by a client that pins
//! > or audits an image version by comparing its prefix against the base image it supplied,
//! > so no address of this emulator's own is ever substituted into it, and the path one read
//! > reports is the path every later read of that version reports.
//!
//! The rows span what the rule generalises over: how the base image names the image inside
//! the repository (a tag, no tag at all, a digest already pinned), whether the repository is
//! namespaced, which registry the path addresses (this account's Amazon ECR registry in the
//! Region the call is signed for, the address Amazon ECR of this emulator published for the
//! repository, another Region's registry holding nothing, a registry of the caller's own
//! carrying a port, and a bare repository naming no registry at all), and whether the
//! registry holding the image actually holds it.
//!
//! The digest half is asserted against the value Amazon ECR of this emulator ITSELF minted
//! for a pushed manifest, read back over that service's own API on the SAME engine, so this
//! suite states "one image, one digest, whichever service reports it" rather than comparing
//! against a value it composed. That the registry the reported path names is nevertheless
//! ANSWERED here — the pull such a path exists to make possible, which is why no address of
//! this emulator's own has to be substituted into it — is the suite's third test, the same
//! half of the rule `deployed_image_path_resolves_in_the_served_registry.rs` states for a
//! deployed image.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>` and Amazon
//! ECR's own target form, `awsJson1_1`) through the same `MultiServiceRouter` the production
//! router assembles, with the two services mounted on ONE engine. The harness is the one
//! `deployed_image_registry_is_served.rs` states, rather than a second copy of it.

use serde_json::{json, Value};

use crate::deployed_image_path_resolves_in_the_served_registry::{docker_login, registry_get};
use crate::deployed_image_registry_is_served::{is_image_digest, Emulator};

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`), which
/// is the account whose Amazon ECR registry this emulator serves.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The host AWS publishes this account's registry in `region` under — the spelling
/// `CreateImageVersionRequest$BaseImage` documents a base image in
/// (`<acct-id>.dkr.ecr.<region>.amazonaws.com/<repo-name[:tag] or [@digest]>`).
fn registry_host(region: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{region}.amazonaws.com")
}

/// One row of the table: the base image a version is created from, and what the member it is
/// reported as has to carry.
struct Case {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The base image the version is created from.
    base_image: String,
    /// `<registry>/<repository>` the reported path has to keep byte for byte — the base
    /// image without whatever qualified the image inside the repository.
    prefix: String,
    /// The digest the reported path has to pin, where Amazon ECR of this emulator holds the
    /// image; `None` where nothing here holds it, and then only the FORM of the digest is
    /// held to.
    digest: Option<String>,
    /// The authority Amazon ECR of this emulator PUBLISHES this Region's repositories at —
    /// the address a host substitution would have written into the reported path — read off
    /// `Repository$repositoryUri` over that service's own API ([`published_authority`]).
    served_registry: String,
}

/// The authority Amazon ECR of this emulator publishes `repository` of `region`'s registry
/// at: the part of `Repository$repositoryUri` ahead of the repository's own name, which is
/// the address a client that pushed an image here was handed.
async fn published_authority(
    emulator: &Emulator,
    case: &str,
    region: &str,
    repository: &str,
) -> String {
    let uri = emulator.published_repository_uri(case, region, repository).await;
    uri.split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}"))
        .0
        .to_string()
}

/// The rows the rule is asserted over (the module docs state what they span), each with the
/// image it needs pushed to Amazon ECR of this emulator already.
async fn cases(emulator: &Emulator) -> Vec<Case> {
    let tagged = emulator
        .push_image("a tagged path", "us-west-2", "inference", "1")
        .await;
    let untagged = emulator
        .push_image("no tag at all", "eu-west-1", "team/inference", "latest")
        .await;
    let pinned = emulator
        .push_image("a pinned digest", "ap-southeast-2", "pinned-inference", "3")
        .await;
    let published = emulator
        .push_image("the published address", "us-east-1", "published-inference", "2")
        .await;
    let published_uri = emulator
        .published_repository_uri("the published address", "us-east-1", "published-inference")
        .await;
    // The address Amazon ECR of this emulator publishes each of those Regions' repositories
    // at, read off that service's own API: the address a host substitution would have written
    // into the reported path.
    let west = published_authority(emulator, "a tagged path", "us-west-2", "inference").await;
    let ireland =
        published_authority(emulator, "no tag at all", "eu-west-1", "team/inference").await;
    let sydney =
        published_authority(emulator, "a pinned digest", "ap-southeast-2", "pinned-inference")
            .await;
    let virginia = published_authority(
        emulator,
        "the published address",
        "us-east-1",
        "published-inference",
    )
    .await;

    vec![
        Case {
            case: "the registry host AWS publishes, named by tag",
            region: "us-west-2",
            base_image: format!("{}/inference:1", registry_host("us-west-2")),
            prefix: format!("{}/inference", registry_host("us-west-2")),
            digest: Some(tagged.digest),
            served_registry: west.clone(),
        },
        Case {
            case: "a namespaced repository named with no tag at all",
            region: "eu-west-1",
            base_image: format!("{}/team/inference", registry_host("eu-west-1")),
            prefix: format!("{}/team/inference", registry_host("eu-west-1")),
            digest: Some(untagged.digest),
            served_registry: ireland,
        },
        Case {
            case: "a base image that already pins the digest the registry minted",
            region: "ap-southeast-2",
            base_image: format!(
                "{}/pinned-inference@{}",
                registry_host("ap-southeast-2"),
                pinned.digest
            ),
            prefix: format!("{}/pinned-inference", registry_host("ap-southeast-2")),
            digest: Some(pinned.digest),
            served_registry: sydney,
        },
        Case {
            case: "the address Amazon ECR of this emulator published for the repository",
            region: "us-east-1",
            base_image: format!("{published_uri}:2"),
            prefix: published_uri,
            digest: Some(published.digest),
            served_registry: virginia,
        },
        Case {
            case: "another Region's registry, which holds no such repository",
            region: "us-west-2",
            base_image: format!("{}/absent-inference:1", registry_host("eu-central-1")),
            prefix: format!("{}/absent-inference", registry_host("eu-central-1")),
            digest: None,
            served_registry: west.clone(),
        },
        Case {
            case: "a registry of the caller's own, carrying a port",
            region: "us-west-2",
            base_image: "registry.example.com:5000/team/inference:v1.2".to_string(),
            prefix: "registry.example.com:5000/team/inference".to_string(),
            digest: None,
            served_registry: west.clone(),
        },
        Case {
            case: "a bare repository naming no registry at all",
            region: "us-west-2",
            base_image: "inference:7".to_string(),
            prefix: "inference".to_string(),
            digest: None,
            served_registry: west,
        },
    ]
}

/// An image and its first version, created from `base_image` in `region`: the resource every
/// row of this suite reads back.
async fn create_version(emulator: &Emulator, case: &Case, image_name: &str, token: &str) {
    emulator
        .sagemaker(
            case.case,
            case.region,
            "CreateImage",
            &json!({
                "ImageName": image_name,
                "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerRole"),
            }),
        )
        .await;
    emulator
        .sagemaker(
            case.case,
            case.region,
            "CreateImageVersion",
            &json!({
                "ImageName": image_name,
                "BaseImage": case.base_image,
                "ClientToken": token,
            }),
        )
        .await;
}

/// What `DescribeImageVersion` answers for the first version of `image_name`.
async fn describe(emulator: &Emulator, case: &str, region: &str, image_name: &str) -> Value {
    emulator
        .sagemaker(
            case,
            region,
            "DescribeImageVersion",
            &json!({ "ImageName": image_name, "Version": 1 }),
        )
        .await
}

/// The `ContainerImage` of a described version.
fn container_image(case: &str, described: &Value) -> String {
    described
        .get("ContainerImage")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a ContainerImage, got {described}"))
        .to_string()
}

/// RULE: the registry path an image version is reported with is the base image it was created
/// from — registry and repository byte for byte — with only what qualified the image inside
/// that repository resolved to the digest the registry holding it reports, and the base image
/// itself echoed as the caller wrote it.
#[tokio::test]
async fn an_image_version_reports_its_base_image_at_the_digest_it_resolved_to() {
    let emulator = Emulator::new();
    for (index, case) in cases(&emulator).await.into_iter().enumerate() {
        let image_name = format!("probeimage{index}");
        create_version(&emulator, &case, &image_name, &format!("token-{index}")).await;

        let described = describe(&emulator, case.case, case.region, &image_name).await;
        // The path the caller supplied is reported as the caller wrote it: `BaseImage` is
        // "The registry path of the container image to use as the starting point for this
        // version", not a value the service composes.
        assert_eq!(
            described.get("BaseImage").and_then(Value::as_str),
            Some(case.base_image.as_str()),
            "case {:?}: expected BaseImage {:?} echoed verbatim, got {described}",
            case.case,
            case.base_image
        );

        let reported = container_image(case.case, &described);
        let (prefix, digest) = reported.rsplit_once('@').unwrap_or_else(|| {
            panic!(
                "case {:?}: expected <registry>/<repository>@<digest>, got {reported:?}",
                case.case
            )
        });
        assert_eq!(
            prefix, case.prefix,
            "case {:?}: expected the base image's registry and repository {:?} kept byte for \
             byte, got {prefix:?} in {reported:?}",
            case.case, case.prefix
        );
        assert!(
            is_image_digest(digest),
            "case {:?}: expected a sha256 digest of 64 hex digits, got {digest:?} in \
             {reported:?}",
            case.case
        );
        if let Some(minted) = case.digest.as_deref() {
            assert_eq!(
                digest, minted,
                "case {:?}: expected the digest Amazon ECR minted for the pushed image \
                 ({minted:?}), got {digest:?}",
                case.case
            );
        }
    }
}

/// RULE: no address of this emulator's own is substituted into the reported path — the
/// registry component is the one the base image carried — and the path one read reports is
/// the path every later read of that version reports.
///
/// The registry a substitution would have written is read out of Amazon ECR's OWN record of
/// the address it publishes that registry's repositories at, so this asserts against the
/// address that service announces rather than against an address this suite composed.
#[tokio::test]
async fn an_image_versions_registry_is_the_base_images_and_not_an_address_of_this_emulator() {
    let emulator = Emulator::new();
    for (index, case) in cases(&emulator).await.into_iter().enumerate() {
        let image_name = format!("stableimage{index}");
        create_version(&emulator, &case, &image_name, &format!("stable-token-{index}")).await;

        let described = describe(&emulator, case.case, case.region, &image_name).await;
        let reported = container_image(case.case, &described);
        // The REGISTRY component of a reference, and `None` for one naming no registry at all
        // (a bare repository, which addresses a registry client's own default registry): there
        // is no authority in such a value to keep or to replace.
        let registry = reported.split_once('/').map(|(authority, _)| authority);
        let specified = case.base_image.split_once('/').map(|(authority, _)| authority);
        assert_eq!(
            registry, specified,
            "case {:?}: expected the registry the base image names ({specified:?}), got \
             {registry:?} in {reported:?}",
            case.case
        );
        // The address Amazon ECR of this emulator publishes that Region's repositories at:
        // the one a host substitution would have written, which belongs to the image-pull
        // path and not to this projection. A base image that NAMED that address keeps it,
        // which the equality above already states.
        if specified != Some(case.served_registry.as_str()) {
            assert_ne!(
                registry,
                Some(case.served_registry.as_str()),
                "case {:?}: expected no address of this emulator in the reported path, got \
                 {reported:?}",
                case.case
            );
        }

        // One resolution, replayed: a second read of the same version reports the same path.
        let again = describe(&emulator, case.case, case.region, &image_name).await;
        let again = container_image(case.case, &again);
        assert_eq!(
            again, reported,
            "case {:?}: expected every read of the version to report {reported:?}, got \
             {again:?}",
            case.case
        );
    }
}

/// RULE: the registry the reported path names is nevertheless one this emulator ANSWERS — the
/// other half of the rule, which is why the registry component does not have to be replaced by
/// an address of this emulator's own: read the way a container client reads it, the authority
/// the path names serves the repository's manifest at the digest the path pins, for the
/// registry host AWS publishes a registry under among them, which this emulator's `/v2` plane
/// answers whatever host a request arrives with.
///
/// The rows are this suite's own, restricted to the ones whose image Amazon ECR of this
/// emulator holds — for every such row the registry holding it is the one the call is signed
/// for, which is the Region the `docker login` credential that plane authorises itself with is
/// minted in.
#[tokio::test]
async fn the_reported_path_is_pulled_back_at_the_registry_it_names() {
    let emulator = Emulator::new();
    for (index, case) in cases(&emulator)
        .await
        .into_iter()
        .filter(|case| case.digest.is_some())
        .enumerate()
    {
        let image_name = format!("pulledimage{index}");
        create_version(&emulator, &case, &image_name, &format!("pulled-token-{index}")).await;

        let described = describe(&emulator, case.case, case.region, &image_name).await;
        let reported = container_image(case.case, &described);
        let (authority, held) = reported.split_once('/').unwrap_or_else(|| {
            panic!(
                "case {:?}: expected <registry>/<repository>@<digest>, got {reported:?}",
                case.case
            )
        });
        let (repository, digest) = held.rsplit_once('@').unwrap_or_else(|| {
            panic!(
                "case {:?}: expected <repository>@<digest>, got {held:?}",
                case.case
            )
        });

        let credential = docker_login(&emulator, case.case, case.region).await;
        let path = format!("/v2/{repository}/manifests/{digest}");
        let served = registry_get(&emulator, authority, &path, Some(&credential)).await;
        assert_eq!(
            served.status, 200,
            "case {:?}: expected the registry at {authority:?} to serve {path:?}, got {} with \
             {:?}",
            case.case, served.status, served.body
        );
        assert_eq!(
            served.content_digest, digest,
            "case {:?}: expected the manifest the path pins ({digest:?}) from {path:?}, got \
             {:?}",
            case.case, served.content_digest
        );
    }
}
