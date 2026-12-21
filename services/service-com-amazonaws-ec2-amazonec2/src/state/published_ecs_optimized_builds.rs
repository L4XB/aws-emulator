// SPDX-License-Identifier: CC0-1.0

//! The BUILDS a published ECS-optimized AMI variant's namespace carries a hierarchy for.
//!
//! A variant of the ECS-optimized catalog publishes its metadata hierarchy twice: under
//! `recommended`, which names whichever build is current, and under the build's OWN AMI name,
//! which names that one build for as long as it is published (Amazon ECS Developer Guide,
//! "Retrieve Amazon ECS-optimized AMI metadata": the metadata of a specific version is read by
//! replacing `recommended` with the version's AMI name, and a read of the variant's path lists
//! one subpath per build). A client that pins a build — so that a fleet it scales out later
//! keeps launching the same image — therefore names the build rather than `recommended`, and
//! the `image_id` leaf under it resolves to that build's AMI.
//!
//! Which builds AWS has published of a variant is service-published data that grows with every
//! release and that no model describes, so this catalog records the builds it has published:
//! the current one ([`super::published_image_metadata`]) and every earlier build of the same
//! variant a client has named. A build is NAMED in the form that variant's own current build
//! carries — the same prefix, a release of the same family dated no later than the current
//! build's, and, for a family whose name pins the kernel, a kernel version of its own — so a
//! name outside that form is a build of no published variant and resolves to nothing, exactly
//! as a variant with no hierarchy of its own does.
//!
//! One source of truth: a build published here is an ordinary row of the published catalog
//! ([`super::published_image_specs`] publishes the current builds the same way), so the id the
//! parameter resolves to is an AMI `DescribeImages` reports and a launch can run, and the
//! hierarchy published under the build's name is projected from that image rather than written
//! beside it. A row published here is Amazon's own ([`super::AMAZON_IMAGE_OWNER_ID`]) and is
//! the only kind of row a build parameter resolves to: an image another account registered
//! under a name of the published form is NOT what a public parameter of AWS's own namespace
//! names, so the lookup is pinned to an Amazon-owned row carrying that very parameter.
//!
//! WHEN a build is recorded: only an operation that MUTATES records one — the launch, which is
//! what runs from a build. A read publishes nothing, so a build nothing has launched yet is a
//! build this catalog does not hold and its parameter resolves to nothing, exactly as a variant
//! with no hierarchy does; once a launch has named it, every later read of the parameter, of the
//! image and of the hierarchy answers from that one record. That ordering is the price of
//! holding no list of AWS's own releases, and it is the only place this namespace departs from
//! one: nothing else about a recorded build depends on who asked first.

use std::collections::BTreeMap;

use super::images_and_zone_facts::published_amazon_image;
use super::published_image_metadata::{
    published_image_metadata_hierarchies, ImageMetadataHierarchy, IMAGE_ID_LEAF, IMAGE_NAME_LEAF,
    IMAGE_VERSION_LEAF,
};
use super::{
    image_payload_bytes, resolved_image_alias_id, AliasResolution, ComAmazonawsEc2Amazonec2State,
    ImageSpec, AMAZON_IMAGE_OWNER_ID, IMDS_SUPPORT_V2,
};
use crate::scaffolded::Scaffolded;

/// The namespace Amazon publishes the ECS-optimized AMI hierarchies under, one variant below
/// it.
const ECS_OPTIMIZED_NAMESPACE: &str = "/aws/service/ecs/optimized-ami/";

/// The path segment a variant publishes its CURRENT build's hierarchy under, beside the
/// per-build ones: "the recommended Amazon ECS-optimized AMI" is read at
/// `<variant>/recommended`.
const RECOMMENDED_SEGMENT: &str = "/recommended";

/// The name segment a family that pins the kernel its build runs carries it under —
/// `…-kernel-<version>-<architecture>`.
const KERNEL_SEGMENT: &str = "-kernel-";

/// How many digits the build DATE of a release carries: `YYYYMMDD`, the last part of a
/// published release (`2.0.20251104`, `2023.8.20251104`).
const BUILD_DATE_DIGITS: usize = 8;

/// The most characters a build NAME may carry, asked BEFORE the name is read apart: far above
/// the longest name a published variant carries (`al2023-ami-ecs-neuron-hvm-<release>-kernel-<version>-x86_64`
/// is 60), and the same bound every echoed value of this crate is cut to
/// ([`super::MAX_ECHOED_RESOURCE_ID_CHARS`]), so a request-sized reference cannot be read apart
/// at all, let alone stored.
const MAX_BUILD_NAME_CHARS: usize = 128;

/// The most characters the RELEASE and the KERNEL VERSION of a build name may carry, asked
/// before either is walked: a release is `<year>.<minor>.<build date>` and a kernel version is
/// `<major>.<minor>`, so both are far inside these.
const MAX_RELEASE_CHARS: usize = 32;
const MAX_KERNEL_VERSION_CHARS: usize = 16;

/// The hierarchies of the published ECS-optimized namespace — one per variant, each
/// publishing the variant's current build.
fn published_variants() -> impl Iterator<Item = &'static ImageMetadataHierarchy> {
    published_image_metadata_hierarchies().filter(|hierarchy| {
        hierarchy.path.starts_with(ECS_OPTIMIZED_NAMESPACE)
            && hierarchy.path.ends_with(RECOMMENDED_SEGMENT)
    })
}

/// The variant's own namespace: its hierarchy path without the `recommended` segment, which
/// is the path every build of it is published under.
fn variant_namespace(hierarchy: &ImageMetadataHierarchy) -> &str {
    hierarchy
        .path
        .strip_suffix(RECOMMENDED_SEGMENT)
        .unwrap_or(hierarchy.path)
}

/// The release the variant's current build is of, as its hierarchy publishes it (the
/// `image_version` leaf, which is the release the build's own name carries).
fn variant_release(hierarchy: &ImageMetadataHierarchy) -> Option<&'static str> {
    hierarchy
        .facts
        .iter()
        .find(|(leaf, _)| *leaf == IMAGE_VERSION_LEAF)
        .map(|(_, release)| *release)
}

/// The FORM the variant's builds are named in, read off its current build's own name: what
/// comes before the release in it, and what comes after.
fn name_form(hierarchy: &ImageMetadataHierarchy) -> Option<(&'static str, &'static str)> {
    hierarchy.image.name.split_once(variant_release(hierarchy)?)
}

/// `name` split at its first `-`: the token the name opens with, and the rest including that
/// separator.
fn split_token(name: &str) -> (&str, &str) {
    name.find('-').map_or((name, ""), |at| name.split_at(at))
}

/// Whether `release` is a release of the same family as `current`, published no later than it:
/// the same number of parts, the same family part, every part a number, and a build date no
/// later than the current build's.
///
/// A release AFTER the variant's current build is a build this catalog has not published, so it
/// names nothing — the same answer a client naming a variant the catalog publishes no
/// hierarchy for is given.
///
/// Walked without allocating, under a length bound taken first, so no request-sized value is
/// read apart here.
fn release_of_the_family(release: &str, current: &str) -> bool {
    if release.len() > MAX_RELEASE_CHARS {
        return false;
    }
    let parts = |release: &str| {
        let mut count = 0usize;
        let mut last = "";
        for part in release.split('.') {
            count += 1;
            last = part;
        }
        (count, last.len())
    };
    let numbers = release
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit()));
    let (named, built) = parts(release);
    let (published, currently) = parts(current);
    numbers
        && named == published
        && named >= 2
        && release.split('.').next() == current.split('.').next()
        && built == BUILD_DATE_DIGITS
        && currently == BUILD_DATE_DIGITS
        && release.rsplit('.').next() <= current.rsplit('.').next()
}

/// Whether `version` is a kernel version a build's name pins: dot-separated numbers, under the
/// bound a version carries.
fn kernel_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= MAX_KERNEL_VERSION_CHARS
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit()))
}

/// Whether `named` is the variant's own name suffix, reading the KERNEL version that suffix
/// pins as the per-build value it is: `Some(kernel)` when it matches, and `None` when it is the
/// suffix of no build of the variant.
///
/// The release and the kernel are what differ between two builds of one variant; every other
/// part of the name — the family, the accelerator and the architecture — is the variant itself,
/// so it has to match exactly.
fn suffix_match(current: &str, named: &str) -> Option<Option<String>> {
    let Some((head, current_tail)) = current.split_once(KERNEL_SEGMENT) else {
        return (current == named).then_some(None);
    };
    let (_, after) = split_token(current_tail);
    let tail = named
        .strip_prefix(head)
        .and_then(|rest| rest.strip_prefix(KERNEL_SEGMENT))?;
    let (version, named_after) = split_token(tail);
    (named_after == after && kernel_version(version)).then(|| Some(version.to_string()))
}

/// One build of a published variant: the variant it is a build of, its own AMI name and the
/// release and kernel version that name carries.
struct PublishedBuild {
    hierarchy: &'static ImageMetadataHierarchy,
    name: String,
    release: String,
    kernel: Option<String>,
}

/// The build of `hierarchy`'s variant that `name` names, or `None` when the name is no build
/// of it.
///
/// The name's own LENGTH is the first thing asked ([`MAX_BUILD_NAME_CHARS`]), because `name` is
/// request text wherever a reference brings it here: nothing below reads a value this bound did
/// not admit.
fn build_named(hierarchy: &'static ImageMetadataHierarchy, name: &str) -> Option<PublishedBuild> {
    if name.len() > MAX_BUILD_NAME_CHARS {
        return None;
    }
    let (prefix, suffix) = name_form(hierarchy)?;
    let current = variant_release(hierarchy)?;
    let (release, tail) = split_token(name.strip_prefix(prefix)?);
    if !release_of_the_family(release, current) {
        return None;
    }
    let kernel = suffix_match(suffix, tail)?;
    Some(PublishedBuild {
        hierarchy,
        name: name.to_string(),
        release: release.to_string(),
        kernel,
    })
}

/// The build any published variant's namespace holds `name` as a build of.
fn build_of_any_variant(name: &str) -> Option<PublishedBuild> {
    published_variants().find_map(|hierarchy| build_named(hierarchy, name))
}

/// The build the `image_id` leaf `parameter` is published under, when the parameter is that
/// leaf of a build hierarchy of a published variant.
fn build_of_image_id_parameter(parameter: &str) -> Option<PublishedBuild> {
    let canonical = super::public_ssm_parameter_name_of(parameter);
    let (path, leaf) = canonical.rsplit_once('/')?;
    if leaf != IMAGE_ID_LEAF {
        return None;
    }
    let (namespace, name) = path.rsplit_once('/')?;
    let build = build_of_any_variant(name)?;
    (variant_namespace(build.hierarchy) == namespace).then_some(build)
}

/// The `CreationDate` a build of `hierarchy`'s variant carries: the build date its release
/// names, at the time of day that variant publishes a build at — so the date an image reports
/// and the release its name carries cannot name two different days.
fn build_creation_date(hierarchy: &ImageMetadataHierarchy, release: &str) -> Option<String> {
    let date = release.rsplit('.').next()?;
    if date.len() != BUILD_DATE_DIGITS {
        return None;
    }
    let (_, time) = hierarchy.image.creation_date.split_once('T')?;
    Some(format!(
        "{}-{}-{}T{time}",
        date.get(..4)?,
        date.get(4..6)?,
        date.get(6..8)?
    ))
}

/// The `Image$Description` a build carries: the variant's own, stating the release and the
/// kernel of THIS build.
fn build_description(build: &PublishedBuild) -> String {
    let mut description = build.hierarchy.image.description.to_string();
    if let Some(current) = variant_release(build.hierarchy) {
        description = description.replace(current, &build.release);
    }
    if let (Some(kernel), Some((_, current_suffix))) = (
        build.kernel.as_deref(),
        build.hierarchy.image.name.split_once(KERNEL_SEGMENT),
    ) {
        let (current, _) = split_token(current_suffix);
        description = description.replace(
            &format!("kernel-{current}"),
            &format!("kernel-{kernel}"),
        );
    }
    description
}

/// A build of a published variant as a row of the published catalog: an Amazon-owned public
/// AMI of that variant, published under the build hierarchy's own `image_id` leaf.
fn build_image_spec(build: &PublishedBuild) -> Option<ImageSpec> {
    Some(ImageSpec {
        description: build_description(build),
        boot_mode: Some(build.hierarchy.image.boot_mode.to_string()),
        imds_support: build
            .hierarchy
            .image
            .requires_imdsv2
            .then(|| IMDS_SUPPORT_V2.to_string()),
        public_ssm_parameter_name: Some(format!(
            "{}/{}/{IMAGE_ID_LEAF}",
            variant_namespace(build.hierarchy),
            build.name
        )),
        ..published_amazon_image(
            &build.name,
            build.hierarchy.image.architecture,
            &build_creation_date(build.hierarchy, &build.release)?,
        )
    })
}

/// One build hierarchy the published namespace carries: the path it is published at and every
/// leaf published under it.
pub(super) struct BuildHierarchy {
    /// The path of the build's own hierarchy, `<variant>/<build name>`.
    pub(super) path: String,
    /// Every leaf published under it, by leaf name — the id of the build's image, its name and
    /// the facts the variant publishes, with the release THIS build is of.
    pub(super) leaves: BTreeMap<&'static str, String>,
    /// The `CreationDate` of the image, which is the instant that publication last changed.
    pub(super) published_at: Option<String>,
    /// Whether the path itself resolves to the JSON manifest of those leaves, as the variant's
    /// own hierarchy does.
    pub(super) publishes_manifest: bool,
}

/// Every build hierarchy of the published ECS-optimized namespace this account can read: one
/// per image of the catalog that is a build of a published variant, the current builds
/// included — so a variant's current build is reachable under its own name as well as under
/// `recommended`.
///
/// Only AWS's OWN published rows populate that namespace: an image is a build of a variant here
/// when Amazon's publishing account owns it ([`AMAZON_IMAGE_OWNER_ID`]) and the public parameter
/// it is published under lies in that variant's own namespace. An image another account
/// registered under a name of the same form publishes nothing in AWS's namespace.
pub(super) fn published_build_hierarchies(
    store: &ComAmazonawsEc2Amazonec2State,
    account: &str,
) -> Vec<BuildHierarchy> {
    let mut hierarchies = Vec::new();
    for image in store.images.values() {
        if !super::image_is_visible(image, account)
            || image.owner_id.as_deref() != Some(AMAZON_IMAGE_OWNER_ID)
        {
            continue;
        }
        let (Some(name), Some(image_id)) = (image.name.as_deref(), image.image_id.as_deref())
        else {
            continue;
        };
        let Some(build) = build_of_any_variant(name) else {
            continue;
        };
        let namespace = variant_namespace(build.hierarchy);
        if !image
            .public_ssm_parameter_name
            .as_deref()
            .is_some_and(|reported| {
                super::public_ssm_parameter_name_of(reported).starts_with(&format!("{namespace}/"))
            })
        {
            continue;
        }
        let mut leaves: BTreeMap<&'static str, String> = BTreeMap::new();
        leaves.insert(IMAGE_ID_LEAF, image_id.to_string());
        if build.hierarchy.publishes_image_name {
            leaves.insert(IMAGE_NAME_LEAF, name.to_string());
        }
        for (leaf, value) in build.hierarchy.facts {
            leaves.insert(leaf, (*value).to_string());
        }
        // The release is the one THIS build is of rather than the variant's current one, so
        // the leaf and the build's own name cannot name two different releases.
        leaves.insert(IMAGE_VERSION_LEAF, build.release.clone());
        hierarchies.push(BuildHierarchy {
            path: format!("{namespace}/{name}"),
            leaves,
            published_at: image.creation_date.clone(),
            publishes_manifest: build.hierarchy.publishes_manifest,
        });
    }
    hierarchies
}

/// The `image_id` leaf of every one of those hierarchies, as `(parameter name, AMI id)`.
///
/// What makes a build's own name resolve to its AMI wherever a public parameter is resolved —
/// a `resolve:ssm:` reference of a launch, a `GetParameter` of Parameter Store and the
/// describe's own filter alike.
pub(super) fn published_build_image_ids(
    store: &ComAmazonawsEc2Amazonec2State,
    account: &str,
) -> Vec<(String, String)> {
    published_build_hierarchies(store, account)
        .into_iter()
        .filter_map(|hierarchy| {
            let image_id = hierarchy.leaves.get(IMAGE_ID_LEAF)?.clone();
            Some((format!("{}/{IMAGE_ID_LEAF}", hierarchy.path), image_id))
        })
        .collect()
}

/// The parameter name the `image_id` leaf of a build's own hierarchy lies under.
fn build_image_id_parameter(build: &PublishedBuild) -> String {
    format!(
        "{}/{}/{IMAGE_ID_LEAF}",
        variant_namespace(build.hierarchy),
        build.name
    )
}

impl ComAmazonawsEc2Amazonec2State {
    /// The AMI the `image_id` leaf of a build hierarchy names, PUBLISHING that build of the
    /// variant when this catalog does not hold it yet — and `None` for a parameter that is no
    /// build hierarchy of a published variant at all, which names no image.
    ///
    /// Called where a reference is resolved by the operation that RUNS a build — the launch, a
    /// `DryRun` probe of one included, because the probe resolves the launch exactly as the
    /// launch does and has to reach the same verdict. A read publishes nothing: it reports the
    /// builds the catalog holds, and a writer that only KEEPS the reference asks
    /// [`admitted_image_alias_reference`] instead.
    ///
    /// A build this catalog already holds is answered from that row, which is pinned to the
    /// published row of this very parameter: Amazon's own account, that build's name and the
    /// parameter it is published under. An image another account registered under a name of the
    /// same form is no build of AWS's published namespace and cannot be answered here.
    ///
    /// Publishing one is held to the two bounds every writer of an image is held to — the
    /// store's record ceiling and its byte budget — so a reference it cannot be stored for is
    /// refused exactly as a reference naming no build is.
    pub fn published_ecs_optimized_build_image_id(&mut self, parameter: &str) -> Option<String> {
        let build = build_of_image_id_parameter(parameter)?;
        let published_as = build_image_id_parameter(&build);
        if let Some(image_id) = self
            .images
            .values()
            .find(|image| {
                image.name.as_deref() == Some(build.name.as_str())
                    && image.owner_id.as_deref() == Some(AMAZON_IMAGE_OWNER_ID)
                    && image
                        .public_ssm_parameter_name
                        .as_deref()
                        .is_some_and(|reported| {
                            super::public_ssm_parameter_name_of(reported) == published_as
                        })
            })
            .and_then(|image| image.image_id.clone())
        {
            return Some(image_id);
        }
        if !self.has_image_capacity() {
            return None;
        }
        let spec = build_image_spec(&build)?;
        if self.would_exceed_stored_bytes(image_payload_bytes(&spec)) {
            return None;
        }
        Some(self.insert_image(spec))
    }
}

/// The AMI id the `resolve:ssm:` reference `reference` names, for the LAUNCH — the operation
/// that runs from a build.
///
/// [`resolved_image_alias_id`]'s reading, and then the one thing only the operation that runs a
/// build can do: a reference naming a BUILD of a published ECS-optimized variant that this
/// catalog does not hold yet publishes that build
/// ([`ComAmazonawsEc2Amazonec2State::published_ecs_optimized_build_image_id`]) and resolves to
/// it, because a variant publishes a hierarchy per build and not only the `recommended` alias
/// of its current one. A reference naming no build of a published variant is refused exactly as
/// before — HTTP 400 `SsmInvalidParameter` naming the reference the request wrote — so this
/// widens WHICH references resolve and nothing else.
pub fn resolved_or_published_image_alias_id<E>(
    store: &mut ComAmazonawsEc2Amazonec2State,
    reference: &str,
    resolution: AliasResolution,
) -> Result<String, Scaffolded<E>> {
    match resolved_image_alias_id(store, reference, resolution) {
        Ok(image_id) => Ok(image_id),
        Err(refusal) => store
            .published_ecs_optimized_build_image_id(reference)
            .ok_or(refusal),
    }
}

/// Whether `parameter` names a BUILD of a published ECS-optimized variant at all — the
/// question a caller that publishes NOTHING asks: a writer that keeps the reference, and a
/// `DryRun` probe, which both have to admit what a launch can resolve without recording a
/// build nothing ran.
pub fn names_a_published_ecs_optimized_build(parameter: &str) -> bool {
    build_of_image_id_parameter(parameter).is_some()
}

/// The reading a writer that KEEPS the reference makes — the launch-template writers, which
/// store the reference and resolve it on launch rather than running from an AMI now.
///
/// It ADMITS what the launch can resolve and publishes nothing: a reference the catalog
/// resolves today, and one naming a build of a published variant, which the launch publishes
/// when it runs. So a reference such a create admits is one a launch resolves and one it
/// refuses is refused in the same words, while creating a template adds no image to the
/// catalog.
pub fn admitted_image_alias_reference<E>(
    store: &ComAmazonawsEc2Amazonec2State,
    reference: &str,
    resolution: AliasResolution,
) -> Result<(), Scaffolded<E>> {
    match resolved_image_alias_id::<E>(store, reference, resolution) {
        Ok(_) => Ok(()),
        Err(refusal) => {
            if names_a_published_ecs_optimized_build(reference) {
                Ok(())
            } else {
                Err(refusal)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The variant whose builds every row below names, and its current build.
    fn al2023_x86_64() -> &'static ImageMetadataHierarchy {
        published_variants()
            .find(|hierarchy| {
                hierarchy.path == "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended"
            })
            .expect("the catalog publishes the Amazon Linux 2023 ECS-optimized variant")
    }

    /// A build of a variant is named in that variant's own form: the release and the kernel
    /// differ between builds, everything else is the variant itself.
    #[test]
    fn a_build_of_a_variant_is_named_in_that_variants_form() {
        let hierarchy = al2023_x86_64();
        let current = hierarchy.image.name;
        // Rows: (the name, whether it is a build of this variant, why).
        let rows: &[(&str, bool, &str)] = &[
            (current, true, "the variant's own current build"),
            (
                "al2023-ami-ecs-hvm-2023.0.20231016-kernel-6.1-x86_64",
                true,
                "an earlier release on an earlier kernel",
            ),
            (
                "al2023-ami-ecs-hvm-2023.4.20240611-kernel-6.1-x86_64",
                true,
                "an earlier release of the same family",
            ),
            (
                "al2023-ami-ecs-hvm-2023.8.20991231-kernel-6.18-x86_64",
                false,
                "a release after the current build, which nothing has published",
            ),
            (
                "al2023-ami-ecs-hvm-2023.0.20231016-kernel-6.1-arm64",
                false,
                "another architecture's name under this variant",
            ),
            (
                "al2023-ami-ecs-gpu-hvm-2023.0.20231016-kernel-6.1-x86_64",
                false,
                "an accelerator build, which is a variant of its own",
            ),
            (
                "al2023-ami-ecs-hvm-latest-kernel-6.1-x86_64",
                false,
                "a release that is no release at all",
            ),
            (
                "al2023-ami-ecs-hvm-2023.0.2023-kernel-6.1-x86_64",
                false,
                "a release carrying no build date",
            ),
        ];
        for (name, is_build, why) in rows {
            let case = format!("{name} ({why})");
            assert_eq!(
                build_named(hierarchy, name).is_some(),
                *is_build,
                "case {case:?}: expected a build of the variant to be {is_build}"
            );
        }
    }

    /// The `image_id` leaf of a build hierarchy names that build; any other leaf of the
    /// namespace, and a name under another path, name no build.
    #[test]
    fn the_image_id_leaf_of_a_build_hierarchy_names_that_build() {
        let namespace = "/aws/service/ecs/optimized-ami/amazon-linux-2023";
        let name = "al2023-ami-ecs-hvm-2023.0.20231016-kernel-6.1-x86_64";
        // Rows: (the parameter, whether it names a build, why).
        let rows: &[(String, bool, &str)] = &[
            (
                format!("{namespace}/{name}/image_id"),
                true,
                "the id leaf of the build's own hierarchy",
            ),
            (
                format!("{}/{name}/image_id", namespace.trim_start_matches('/')),
                true,
                "the same name as the image member spells it",
            ),
            (
                format!("{namespace}/{name}/os"),
                false,
                "another leaf of the same hierarchy",
            ),
            (
                format!("{namespace}/recommended/image_id"),
                false,
                "the alias of the current build, which is not a build name",
            ),
            (
                format!("/aws/service/ami-amazon-linux-latest/{name}/image_id"),
                false,
                "a build name under another publisher's namespace",
            ),
        ];
        for (parameter, names_a_build, why) in rows {
            let case = format!("{parameter} ({why})");
            assert_eq!(
                build_of_image_id_parameter(parameter).is_some(),
                *names_a_build,
                "case {case:?}: expected it to name a build: {names_a_build}"
            );
        }
    }

    /// A build's image carries the release its name states: its description, its creation date
    /// and the hierarchy's `image_version` leaf all name that build.
    #[test]
    fn a_published_build_reports_the_release_its_name_states() {
        let hierarchy = al2023_x86_64();
        let name = "al2023-ami-ecs-hvm-2023.0.20231016-kernel-6.1-x86_64";
        let build = build_named(hierarchy, name).expect("a build of the variant");
        let spec = build_image_spec(&build).expect("a row of the published catalog");
        assert_eq!(
            spec.creation_date.get(..10),
            Some("2023-10-16"),
            "expected the build date the release names, got {:?}",
            spec.creation_date
        );
        assert!(
            spec.description.contains("2023.0.20231016") && spec.description.contains("kernel-6.1"),
            "expected the release and kernel of this build, got {:?}",
            spec.description
        );
        assert_eq!(
            spec.public_ssm_parameter_name.as_deref(),
            Some(
                format!(
                    "/aws/service/ecs/optimized-ami/amazon-linux-2023/{name}/image_id"
                )
                .as_str()
            ),
            "expected the build's own hierarchy to publish the id"
        );
    }
}
