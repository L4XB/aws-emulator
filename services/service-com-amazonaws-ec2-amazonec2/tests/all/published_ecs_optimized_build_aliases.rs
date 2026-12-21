// SPDX-License-Identifier: CC0-1.0

//! What the published ECS-optimized AMI namespace resolves a BUILD by, driven over the wire
//! the service speaks: `ec2Query`, an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE under test: a variant of that namespace publishes its metadata hierarchy per BUILD
//! as well as under the `recommended` alias of its current one — the build's own AMI name is
//! the path segment (Amazon ECS Developer Guide, "Retrieve Amazon ECS-optimized AMI metadata":
//! the metadata of a specific version is read by replacing `recommended` with that version's
//! AMI name) — so `resolve:ssm:<variant>/<build name>/image_id` names that build's AMI and a
//! launch from it runs from an image the account can describe. A build is named in the form
//! that variant's own current build carries: the same family, accelerator and architecture, a
//! release of the same family dated no later than the current build's, and the kernel the
//! build runs where the family's names pin one. A name outside that form is a build of no
//! published variant and is refused `SsmInvalidParameter`, naming the reference the request
//! wrote.
//!
//! The rows span the class rather than one recorded launch: every ECS-optimized variant the
//! catalog publishes is a row — the variants are DISCOVERED through `DescribeImages`, so no
//! name of the catalog is written down here — and each is driven on several earlier releases,
//! on the kernel its names pin, and on the names that are no build of it at all.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, instance_type_for_architecture};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The prefix an `ImageId` carries when it names a Systems Manager parameter rather than an
/// AMI ("to reference a public parameter: `resolve:ssm:public-parameter`",
/// `RequestLaunchTemplateData$ImageId`).
const SSM_ALIAS_PREFIX: &str = "resolve:ssm:";

/// The namespace Amazon publishes the ECS-optimized AMI hierarchies under, and the segment a
/// variant publishes its current build under.
const ECS_OPTIMIZED_NAMESPACE: &str = "aws/service/ecs/optimized-ami/";
const RECOMMENDED_LEAF: &str = "/recommended/image_id";

/// The code EC2 refuses a launch whose `ImageId` names a parameter this account resolves no
/// AMI for with.
const SSM_INVALID_PARAMETER: &str = "SsmInvalidParameter";

/// The code a `DryRun` probe of a launch the caller may make is answered with ("if you have
/// the required permissions, the error response is `DryRunOperation`",
/// `RunInstancesRequest$DryRun`).
const DRY_RUN_OPERATION: &str = "DryRunOperation";

/// One published variant of that namespace, as the catalog reports its current build.
#[derive(Debug, Clone)]
struct Variant {
    /// The path every build of the variant is published under, with the leading separator a
    /// parameter name carries.
    namespace: String,
    /// The AMI name of the build `recommended` resolves to.
    build: String,
    /// The release that name carries, as the dotted token whose last part is the build date.
    release: String,
    /// The id of that build's AMI.
    image_id: String,
    /// `Image$Architecture`, which decides the instance type a launch of it must ask for.
    architecture: String,
}

/// The release token of a published build's name: the `-`-separated token whose last
/// `.`-separated part is an eight-digit build date (`2.0.20251104`, `2023.8.20251104`).
fn release_of(name: &str) -> Option<String> {
    name.split('-')
        .find(|token| {
            token.contains('.')
                && token.rsplit('.').next().is_some_and(|date| {
                    date.len() == 8 && date.bytes().all(|digit| digit.is_ascii_digit())
                })
        })
        .map(str::to_string)
}

/// `release` with its build date replaced by `date` — an earlier build of the same release
/// line.
fn released_on(release: &str, date: &str) -> String {
    let (line, _) = release.rsplit_once('.').unwrap_or((release, ""));
    format!("{line}.{date}")
}

/// Every ECS-optimized variant the published catalog carries, read off the images it
/// publishes rather than written down here.
async fn published_variants(router: &MultiServiceRouter) -> Vec<Variant> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImages",
        &[
            ("Owner.1".to_string(), "amazon".to_string()),
            ("Filter.1.Name".to_string(), "name".to_string()),
            ("Filter.1.Value.1".to_string(), "*-ecs-*".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: DescribeImages must report the published catalog, got {status}: {body}"
    );
    let document = roxmltree::Document::parse(&body)
        .unwrap_or_else(|error| panic!("the response body must be XML ({error}): {body}"));
    let mut variants = Vec::new();
    for item in document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
    {
        let child = |name: &str| {
            item.children()
                .find(|node| node.is_element() && node.tag_name().name() == name)
                .map(|node| node.text().unwrap_or_default().to_string())
        };
        let (Some(parameter), Some(build), Some(image_id), Some(architecture)) = (
            child("publicSsmParameterName"),
            child("name"),
            child("imageId"),
            child("architecture"),
        ) else {
            continue;
        };
        if !parameter.starts_with(ECS_OPTIMIZED_NAMESPACE) || !parameter.ends_with(RECOMMENDED_LEAF)
        {
            continue;
        }
        let Some(release) = release_of(&build) else {
            continue;
        };
        let namespace = format!(
            "/{}",
            parameter
                .strip_suffix(RECOMMENDED_LEAF)
                .unwrap_or(&parameter)
        );
        variants.push(Variant {
            namespace,
            build,
            release,
            image_id,
            architecture,
        });
    }
    assert!(
        !variants.is_empty(),
        "setup: the catalog must publish at least one ECS-optimized variant, got {body}"
    );
    variants
}

/// One launch from the reference `reference`, as its status and body.
async fn launch(
    router: &MultiServiceRouter,
    reference: &str,
    architecture: &str,
) -> (u16, String) {
    let instance_type = instance_type_for_architecture(architecture)
        .unwrap_or_else(|| panic!("the catalog's {architecture} builds have an instance type"));
    call(
        router,
        REGION,
        "RunInstances",
        &[
            (
                "ImageId".to_string(),
                format!("{SSM_ALIAS_PREFIX}{reference}"),
            ),
            ("InstanceType".to_string(), instance_type.to_string()),
            ("MinCount".to_string(), "1".to_string()),
            ("MaxCount".to_string(), "1".to_string()),
        ],
    )
    .await
}

/// The `name` and `creationDate` `DescribeImages` reports for `image_id`.
async fn described_image(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImages",
        &[("ImageId.1".to_string(), image_id.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages({image_id}) must be served, got {status}: {body}"
    );
    let document = roxmltree::Document::parse(&body)
        .unwrap_or_else(|error| panic!("the response body must be XML ({error}): {body}"));
    let item = document
        .descendants()
        .find(|node| {
            node.is_element()
                && node.tag_name().name() == "item"
                && node
                    .children()
                    .any(|child| child.is_element() && child.tag_name().name() == "imageId")
        })
        .unwrap_or_else(|| panic!("case {case:?}: the answer must report the image: {body}"));
    let child = |name: &str| {
        item.children()
            .find(|node| node.is_element() && node.tag_name().name() == name)
            .map(|node| node.text().unwrap_or_default().to_string())
            .unwrap_or_default()
    };
    (child("name"), child("creationDate"))
}

/// How many images of the catalog carry the name `name`.
async fn images_named(router: &MultiServiceRouter, case: &str, name: &str) -> usize {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImages",
        &[
            ("Filter.1.Name".to_string(), "name".to_string()),
            ("Filter.1.Value.1".to_string(), name.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages must be served, got {status}: {body}"
    );
    elements(&body, "imageId").len()
}

/// RULE: every build of a published variant resolves under its own name, and the launch runs
/// from an AMI the account can describe.
#[tokio::test]
async fn a_build_of_a_published_variant_resolves_under_its_own_name() {
    let (router, _engine) = super::ec2_query::emulator();
    for variant in published_variants(&router).await {
        // The current build is reachable under its own name as well as under `recommended`,
        // and both name the one AMI.
        let case = format!("{} under its own name", variant.build);
        let reference = format!("{}/{}/image_id", variant.namespace, variant.build);
        let (status, body) = launch(&router, &reference, &variant.architecture).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the launch to be served, got {status} with {body}"
        );
        assert_eq!(
            element(&body, "imageId").as_deref(),
            Some(variant.image_id.as_str()),
            "case {case:?}: expected the AMI the variant's own alias resolves to, got {body}"
        );

        // Earlier builds of the same release line: each resolves to an AMI of that build,
        // named as the reference named it and dated on the build date its release carries.
        for date in ["20231016", "20240611", "20250102"] {
            let build = variant
                .build
                .replace(&variant.release, &released_on(&variant.release, date));
            let case = format!("{build} of {}", variant.namespace);
            let reference = format!("{}/{build}/image_id", variant.namespace);
            // Before any launch names it, the catalog holds no build of that name: a READ
            // publishes nothing, which is the one ordering this namespace has.
            assert_eq!(
                images_named(&router, &case, &build).await,
                0,
                "case {case:?}: a build nothing has launched yet is held by no read"
            );
            // Nor does a launch TEMPLATE naming it publish one: the template keeps the
            // reference and the launch is what runs from the build.
            let (status, body) = call(
                &router,
                REGION,
                "CreateLaunchTemplate",
                &[
                    ("LaunchTemplateName".to_string(), build.clone()),
                    (
                        "LaunchTemplateData.ImageId".to_string(),
                        format!("{SSM_ALIAS_PREFIX}{reference}"),
                    ),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a template may keep a reference the launch resolves, got \
                 {status} with {body}"
            );
            assert_eq!(
                images_named(&router, &case, &build).await,
                0,
                "case {case:?}: creating a template must publish no image"
            );
            // Nor does a DRY RUN: "checks whether you have the required permissions for the
            // operation, without actually making the request" (`RunInstancesRequest$DryRun`),
            // so the probe is answered its own verdict and records no build.
            let probe: Vec<(String, String)> = vec![
                (
                    "ImageId".to_string(),
                    format!("{SSM_ALIAS_PREFIX}{reference}"),
                ),
                (
                    "InstanceType".to_string(),
                    instance_type_for_architecture(&variant.architecture)
                        .unwrap_or_default()
                        .to_string(),
                ),
                ("MinCount".to_string(), "1".to_string()),
                ("MaxCount".to_string(), "1".to_string()),
                ("DryRun".to_string(), "true".to_string()),
            ];
            let (status, body) = call(&router, REGION, "RunInstances", &probe).await;
            assert_eq!(
                (status >= 400, error_code(&body).as_str()),
                (true, DRY_RUN_OPERATION),
                "case {case:?}: a probe of a resolvable launch is answered its own verdict, got \
                 {status} with {body}"
            );
            assert_eq!(
                images_named(&router, &case, &build).await,
                0,
                "case {case:?}: a probe must publish no image"
            );
            let (status, body) = launch(&router, &reference, &variant.architecture).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the launch to be served, got {status} with {body}"
            );
            let image_id = element(&body, "imageId")
                .unwrap_or_else(|| panic!("case {case:?}: the launch reports its AMI: {body}"));
            assert_ne!(
                image_id, variant.image_id,
                "case {case:?}: an earlier build is an AMI of its own"
            );
            // ROUND TRIP: the AMI the launch ran from is one the account describes, under the
            // name the reference named and dated on the day its release states.
            let (name, created) = described_image(&router, &case, &image_id).await;
            assert_eq!(
                name, build,
                "case {case:?}: expected the build's own name, got {name:?}"
            );
            assert_eq!(
                created.get(..10),
                Some(
                    format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..8]).as_str()
                ),
                "case {case:?}: expected the build date the release names, got {created:?}"
            );
            // And naming it again answers the same AMI: the build is recorded once.
            let (status, body) = launch(&router, &reference, &variant.architecture).await;
            assert_eq!(
                (status, element(&body, "imageId").as_deref()),
                (200, Some(image_id.as_str())),
                "case {case:?}: naming the build again must answer the same AMI, got {body}"
            );
            assert_eq!(
                images_named(&router, &case, &build).await,
                1,
                "case {case:?}: the build is recorded once, however often it is named"
            );
        }
    }
}

/// RULE, the other half: a name that is no build of a published variant resolves to nothing,
/// and the launch is refused `SsmInvalidParameter` with no image published for it.
#[tokio::test]
async fn a_name_that_is_no_build_of_a_published_variant_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let variants = published_variants(&router).await;
    let variant = variants
        .first()
        .cloned()
        .expect("the catalog publishes a variant");
    let later = released_on(&variant.release, "20991231");
    // Rows: one per way a name can fail to be a build of the variant.
    let rows: Vec<(String, String)> = vec![
        (
            "a release after the variant's current build".to_string(),
            variant.build.replace(&variant.release, &later),
        ),
        (
            "a release that is no release".to_string(),
            variant.build.replace(&variant.release, "latest"),
        ),
        (
            "a release carrying no build date".to_string(),
            variant.build.replace(&variant.release, "2.0.2023"),
        ),
        (
            "a name of no family at all".to_string(),
            "no-such-ecs-optimized-build".to_string(),
        ),
        (
            "the variant's own path with no build under it".to_string(),
            String::new(),
        ),
    ];
    for (why, build) in rows {
        let case = format!("{why}: {build:?}");
        let reference = if build.is_empty() {
            format!("{}/image_id", variant.namespace)
        } else {
            format!("{}/{build}/image_id", variant.namespace)
        };
        let (status, body) = launch(&router, &reference, &variant.architecture).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, SSM_INVALID_PARAMETER),
            "case {case:?}: expected the reference to resolve to no AMI, got {status} with {body}"
        );
        if build.is_empty() {
            continue;
        }
        // Nothing was published for it: the catalog holds no image of that name.
        assert_eq!(
            images_named(&router, &case, &build).await,
            0,
            "case {case:?}: a refused reference publishes no image"
        );
    }
}
