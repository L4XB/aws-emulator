// SPDX-License-Identifier: CC0-1.0

//! The image catalog this service's store holds, and the record form it is written in.
//!
//! An AppStream image is either one AWS publishes for every account to launch fleets and
//! image builders from — a base image — or a private one an account mints in its own
//! Region (an image builder's snapshot, an imported image, a copy, a managed update). No
//! account creates a base image, so the published ones are SEEDED into this service's
//! store ([`seed_image_catalog`]) and only read from, while every image an operation of
//! this API mints is written into the SAME map: `DescribeImages` reads one catalog, so a
//! private image and a published one are addressed, filtered and paged by exactly the
//! same rules.
//!
//! The shipped table below is a fixed snapshot of the images AWS publishes, written with
//! AWS's own base-image naming
//! (`AppStream-[Graphics-<accelerator>-]<operating system>-<MM-DD-YYYY>`, the release date
//! of the published image) and, for the sample image, the name AWS publishes that one
//! under. What it carries is PER FAMILY: for every operating system this API models an
//! image platform for, the days AWS publishes that family's general-purpose image on, the
//! days it publishes each of that family's accelerated images on, and the days it publishes
//! its sample image on ([`PublishedOs`]). The rows are therefore NOT the cross product of a
//! publication list and the families: AWS refreshes each family on its own days and ships a
//! family's accelerated image from the publication it first supported that accelerator in,
//! so a name one family publishes on a day is not a name another family publishes at all —
//! and a read that addresses a family's published names is answered from the catalog rather
//! than refused for a name no cross product produces. What each PUBLICATION states about
//! the images released in it — the recipe revision they were built from, the day that
//! revision was released, the GPU driver its accelerated images carry — is carried per
//! publication ([`PUBLISHED_RELEASE_BATCHES`]). The platform tokens are `PlatformType`'s
//! (`PLATFORM_TYPE_VALUES` in `ops/types/shared_types.rs`), and the supported instance
//! families are the ones the model's `Image$SupportedInstanceFamilies` doc enumerates
//! (`smithy_query(query="doc", shape="Image", member="SupportedInstanceFamilies")`:
//! General Purpose, Compute Optimized, Memory Optimized, Graphics G4, Graphics G5,
//! Graphics G6).
//!
//! What the catalog PUBLISHES about an image is carried in the table rather than rendered
//! from the row's name or accelerator: the description AWS words per operating system and
//! per accelerator, the agent version its family reports, the recipe the image was built
//! from (its name, its revision and the build service that owns it), the day the recipe
//! revision it was built from was released and the GPU driver the publication's accelerated
//! images carry are each published data, and no two of them can be derived from one another.
//! The instants a published image states are its OWN as well: a publication is cut on the
//! day its images' names carry and its images are built one after another afterwards, so
//! each image carries its own publish instant ([`PublishedImage::publish_instants`]) rather
//! than the publication's date, and the recipe revision it came out of was released before
//! any of them.
//!
//! A row carries only what the published image states: the members an account's own
//! activity fills — the image builder that produced it, the base image it was created
//! from, its applications, its sharing permissions, its errors — are ABSENT on a base
//! image, and a private image record fills them.

use std::collections::BTreeMap;

use crate::ops::types::{
    Application, Image, ImagePermissions, ImageSoftwareMetadata, ImageStateChangeReason,
    ImageVolumeConfig, ResourceError,
};

use super::{
    arn_resource, reported, reported_text, ComAmazonawsAppstreamPhotonadminproxyserviceState,
    ARN_NAMESPACE,
};

/// The ARN `resource-type` segment of an image, the segment before the image's name in
/// `arn:aws:appstream:<region>:<account>:image/<name>`.
pub const IMAGE_ARN_RESOURCE_TYPE: &str = "image";

/// The word AWS's refusal sentences use for an image, the `<kind>` slot of
/// [`super::resource_not_found_message`].
pub const IMAGE_KIND: &str = "image";

/// The `ImageState` an image that can be launched from carries
/// (`IMAGE_STATE_VALUES` in `ops/types/shared_types.rs`). The model's `Image$State` doc:
/// "The image starts in the `PENDING` state. If image creation succeeds, the state is
/// `AVAILABLE`." A published base image was created long before any request reaches this
/// emulator, so it is a terminal `AVAILABLE` the clock owes no transition out of.
pub const IMAGE_STATE_AVAILABLE: &str = "AVAILABLE";

/// The `VisibilityType` of an image AWS publishes to every account
/// (`VISIBILITY_TYPE_VALUES` in `ops/types/shared_types.rs`).
pub const VISIBILITY_PUBLIC: &str = "PUBLIC";

/// The `ImageType` of an AWS-published image. The model's `Image$ImageType` doc:
/// "Images created through AMI import have type \"custom\", while WorkSpaces Applications
/// provided images have type \"native\"" (`IMAGE_TYPE_VALUES` in
/// `ops/types/shared_types.rs`).
pub const IMAGE_TYPE_NATIVE: &str = "NATIVE";

/// The `DynamicAppProvidersEnabled` of an image that serves its applications from the
/// image itself (`DYNAMIC_APP_PROVIDERS_ENABLED_VALUES` in `ops/types/shared_types.rs`).
/// A published base image carries no dynamic app provider, so dynamic app providers are
/// not enabled within it.
pub const DYNAMIC_APP_PROVIDERS_DISABLED: &str = "DISABLED";

/// The `ImageSharedWithOthers` of an image that is shared with no other account
/// (`IMAGE_SHARED_WITH_OTHERS_VALUES` in `ops/types/shared_types.rs`). Only an account's
/// own private image can be shared, so a published base image is never shared by one.
pub const IMAGE_SHARED_WITH_OTHERS_FALSE: &str = "FALSE";

/// The `LatestAppstreamAgentVersion` of an image that does not carry the newest agent
/// (`LATEST_APPSTREAM_AGENT_VERSION_VALUES` in `ops/types/shared_types.rs`). An image that
/// carries the agent of the publication it was released in, rather than one that moves as
/// agents are released, reports that it is not on the latest; an image whose
/// `AppstreamAgentVersion` IS the newest agent ([`AGENT_VERSION_LATEST`]) reports the other
/// value of that type, [`super::LATEST_APPSTREAM_AGENT_VERSION_TRUE`].
pub const LATEST_APPSTREAM_AGENT_VERSION_FALSE: &str = "FALSE";

/// How many images one `DescribeImages` page carries.
///
/// The operation's `MaxResults` is `DescribeImagesMaxResults`, which the model bounds at
/// 25 (`smithy_query(query="operation", operation="DescribeImages")`: `range 0..25`), so
/// no page of this read is larger than that whatever a request asks for.
pub const DESCRIBE_IMAGES_PAGE_SIZE: usize = 25;

/// `arn:aws:appstream:<region>:<account>:image/<name>` — the ARN of an image an account
/// minted in `region`.
///
/// Nothing calls it yet: every operation that mints an image (a builder's snapshot, an
/// import, a copy, a managed update) is still a scaffold, so every image the store holds
/// today is a published one and takes [`published_image_arn`] instead. It states the owned
/// form for the create that fills `ImageRecord::arn`.
pub fn image_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{IMAGE_ARN_RESOURCE_TYPE}/{name}"),
    )
}

/// `arn:aws:appstream:<region>::image/<name>` — the ARN of an image AWS publishes.
///
/// No account owns a published base image: AWS publishes the same image to every account,
/// so the ARN's account field is EMPTY, the way the ARN of any resource the service itself
/// owns names no account. An image an account minted in a Region carries that account
/// ([`image_arn`], the owned counterpart of this builder) — which is why the shared
/// `emulator_server::emulator_arn` helper cannot build this form: it always stamps the
/// emulator's account into the ARN it returns, so only the owned builder goes through it.
pub fn published_image_arn(region: &str, name: &str) -> String {
    format!("arn:aws:{ARN_NAMESPACE}:{region}::{IMAGE_ARN_RESOURCE_TYPE}/{name}")
}

/// The ARN `resource-type` segment of an image recipe, the segment before the recipe's
/// name in the ARN of the published build an image was made from.
pub const RECIPE_ARN_RESOURCE_TYPE: &str = "recipe";

/// The ARN `service` segment of a published image recipe.
///
/// A recipe is NOT an AppStream resource: it is the image-build recipe of the AWS service
/// that builds the published AMIs this API's base images are, so the provenance ARN an
/// image reports names that service rather than this one — an `appstream` ARN built from
/// the image's own name names no resource at all and tells a client the wrong owning
/// service.
pub const RECIPE_ARN_NAMESPACE: &str = "amifarm";

/// The account the published recipes belong to: AWS builds its base images in its own
/// account, so the recipe ARN names that account and not the one the request is signed for
/// (which owns nothing of the build).
pub const RECIPE_PUBLISHER_ACCOUNT: &str = "121014824124";

/// `arn:aws:amifarm:<region>:<publisher>:recipe/<name>/<version>` — the ARN of the recipe
/// revision a published image was built from.
///
/// The recipe is named per operating system and accelerator and is shared by every image
/// built from it, so the revision the image came out of is the ARN's trailing segment: two
/// images of one operating system from two release batches name the same recipe under two
/// versions. The Region is the one the request asks about, the way the published image's own
/// ARN is ([`published_image_arn`]).
pub fn published_recipe_arn(region: &str, name: &str, version: u32) -> String {
    format!(
        "arn:aws:{RECIPE_ARN_NAMESPACE}:{region}:{RECIPE_PUBLISHER_ACCOUNT}:\
         {RECIPE_ARN_RESOURCE_TYPE}/{name}/{version}"
    )
}

/// The instance family of an image written as the TOKEN the `InstanceFamily` member
/// carries, given the family's display name as `Image$SupportedInstanceFamilies` enumerates
/// it ("General Purpose", "Graphics G4"): the same words in upper case, joined by
/// underscores.
fn instance_family_token(family: &str) -> String {
    family.to_uppercase().replace(' ', "_")
}

/// The size of an image's root volume in GB. The model's `VolumeConfig$VolumeSizeInGb`
/// doc: "Valid range is 200-500 GB. The default is 200 GB, which is included in the hourly
/// instance rate", so an image nobody has grown the volume of reports the default.
const ROOT_VOLUME_SIZE_IN_GB: i32 = 200;

/// The volume type an image's root volume is provisioned as, the member of the volume
/// configuration the on-disk model does not declare (`ops/types/image_wire.rs`).
const ROOT_VOLUME_TYPE: &str = "gp2";

/// An RFC 3339 instant as the modelled timestamp; the epoch for text that is not one, so
/// a mis-written table row cannot panic a read.
fn instant(rfc3339: &str) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_str(
        rfc3339,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|_| ::aws_smithy_types::DateTime::from_secs(0))
}

/// A stored AppStream image: a published base image the catalog ships, or one an
/// operation of this API minted for this account.
#[derive(Debug, Clone)]
pub struct ImageRecord {
    pub name: String,
    /// The ARN of an image minted in one Region, and `None` for a published base image.
    ///
    /// AWS publishes the same base images in every Region, each addressed by that
    /// Region's own ARN, so a base image has no one stored ARN: it reports the ARN of the
    /// Region the request addresses ([`ImageRecord::arn`]). An image this account minted
    /// belongs to the Region it was created in, so it carries the ARN the create stamped.
    pub arn: Option<String>,
    pub base_image_arn: Option<String>,
    pub display_name: Option<String>,
    pub description: Option<String>,
    /// One of `IMAGE_STATE_VALUES`.
    pub state: String,
    /// One of `VISIBILITY_TYPE_VALUES`.
    pub visibility: String,
    pub image_builder_supported: bool,
    pub image_builder_name: Option<String>,
    /// One of `PLATFORM_TYPE_VALUES`.
    pub platform: String,
    pub state_change_reason: Option<ImageStateChangeReason>,
    /// The applications the image carries; empty for an image that advertises none.
    pub applications: Vec<Application>,
    pub created_time: ::aws_smithy_types::DateTime,
    pub public_base_image_released_date: Option<::aws_smithy_types::DateTime>,
    pub appstream_agent_version: Option<String>,
    pub image_permissions: Option<ImagePermissions>,
    /// The errors of the image; empty for one nothing has gone wrong with.
    pub image_errors: Vec<ResourceError>,
    /// One of `LATEST_APPSTREAM_AGENT_VERSION_VALUES`.
    pub latest_appstream_agent_version: Option<String>,
    /// The instance families a fleet or image builder may launch this image on; empty for
    /// an image that states none.
    pub supported_instance_families: Vec<String>,
    /// The instance type groups the image serves, which an image that serves none reports
    /// as an EMPTY list rather than by leaving the member out: the groups are a property
    /// every image states, not a configuration an image can be without, so a client that
    /// walks them sees a list on every image.
    pub supported_instance_type_groups: Vec<String>,
    /// One of `DYNAMIC_APP_PROVIDERS_ENABLED_VALUES`.
    pub dynamic_app_providers_enabled: Option<String>,
    /// One of `IMAGE_SHARED_WITH_OTHERS_VALUES`.
    pub image_shared_with_others: Option<String>,
    pub managed_software_included: Option<bool>,
    /// One of `IMAGE_TYPE_VALUES`.
    pub image_type: Option<String>,
    pub image_software_metadata: Option<ImageSoftwareMetadata>,
    /// The one instance family the image runs on, as the member of that name states it:
    /// the family of [`Self::supported_instance_families`] written as a token
    /// ([`instance_family_token`]).
    pub instance_family: Option<String>,
    /// Whether the account brings the licence of the operating system the image runs.
    pub byol: Option<bool>,
    /// The configuration of the image's root volume.
    pub root_volume_config: Option<ImageVolumeConfig>,
    /// Whether the image serves a dynamic application catalog.
    pub dynamic_application_catalog_enabled: Option<bool>,
    /// The name of the published recipe the image was built from, and `None` for an image
    /// built from no published recipe. A recipe is addressed by the ARN of the Region the
    /// request asks about, the way the published image itself is ([`ImageRecord::arn`]), so
    /// the record keeps the recipe's NAME and REVISION and the read builds the ARN
    /// ([`published_recipe_arn`]).
    pub appstream_recipe_name: Option<String>,
    /// The revision of that recipe the image was built from, the trailing segment of the
    /// recipe ARN; `None` for an image built from no published recipe.
    pub appstream_recipe_version: Option<u32>,
    /// When that recipe revision was released.
    pub appstream_recipe_released: Option<::aws_smithy_types::DateTime>,
}

impl ImageRecord {
    /// The ARN this image reports to a request addressing `region`: the one its create
    /// stamped, or — for a published base image, which every Region and every account
    /// carries — that Region's accountless published ARN.
    pub fn arn(&self, region: &str) -> String {
        self.arn
            .clone()
            .unwrap_or_else(|| published_image_arn(region, &self.name))
    }

    /// Render the stored record as the modelled `Image` every reader returns.
    pub fn to_image(&self, region: &str) -> Image {
        Image {
            name: self.name.clone(),
            arn: Some(self.arn(region)),
            base_image_arn: self.base_image_arn.clone(),
            display_name: reported_text(self.display_name.as_deref()),
            state: Some(self.state.clone()),
            visibility: Some(self.visibility.clone()),
            image_builder_supported: Some(self.image_builder_supported),
            image_builder_name: self.image_builder_name.clone(),
            platform: Some(self.platform.clone()),
            description: reported_text(self.description.as_deref()),
            state_change_reason: self.state_change_reason.clone(),
            // An image reports the applications it carries and the errors it has, both as
            // a list that is PRESENT and empty when there are none: unlike a stack's
            // cleared attributes, neither list is a configuration an image can be without
            // — an image with no application catalog and nothing wrong with it reports two
            // empty lists.
            applications: Some(self.applications.clone()),
            created_time: Some(self.created_time),
            public_base_image_released_date: self.public_base_image_released_date,
            appstream_agent_version: self.appstream_agent_version.clone(),
            image_permissions: self.image_permissions.clone(),
            image_errors: Some(self.image_errors.clone()),
            latest_appstream_agent_version: self.latest_appstream_agent_version.clone(),
            supported_instance_families: reported(&self.supported_instance_families),
            // PRESENT and empty when the image serves no instance type group, so code that
            // iterates the groups of every reported image never meets a missing member.
            supported_instance_type_groups: Some(self.supported_instance_type_groups.clone()),
            dynamic_app_providers_enabled: self.dynamic_app_providers_enabled.clone(),
            image_shared_with_others: self.image_shared_with_others.clone(),
            managed_software_included: self.managed_software_included,
            image_type: self.image_type.clone(),
            image_software_metadata: self.image_software_metadata.clone(),
            instance_family: self.instance_family.clone(),
            byol: self.byol,
            root_volume_config: self.root_volume_config.clone(),
            dynamic_application_catalog_enabled: self.dynamic_application_catalog_enabled,
            appstream_recipe_arn: match (
                self.appstream_recipe_name.as_deref(),
                self.appstream_recipe_version,
            ) {
                (Some(recipe), Some(version)) => {
                    Some(published_recipe_arn(region, recipe, version))
                }
                _ => None,
            },
            appstream_recipe_release_timestamp: self.appstream_recipe_released,
        }
    }
}

/// The instance families a general-purpose base image supports: the non-graphics families
/// the model's `Image$SupportedInstanceFamilies` doc enumerates.
const GENERAL_INSTANCE_FAMILIES: &[&str] =
    &["General Purpose", "Compute Optimized", "Memory Optimized"];

/// The accelerator a published graphics base image is built for.
#[derive(Debug, Clone, Copy)]
struct Accelerator {
    /// The token the published image's name carries after `Graphics-`.
    token: &'static str,
    /// The `InstanceFamily` TOKEN such an image reports: the family of the accelerated
    /// hardware it was built for, which is the image's own family whatever set of families
    /// a fleet may launch it on.
    instance_family: &'static str,
    /// The instance families a fleet or image builder may launch such an image on, as the
    /// model's `Image$SupportedInstanceFamilies` doc names them
    /// (`smithy_query(query="doc", shape="Image", member="SupportedInstanceFamilies")`).
    /// An image built for ONE accelerator states that one family; an image built with the
    /// vendor's whole driver runs on every accelerated family of that vendor, so it states
    /// all of them.
    families: &'static [&'static str],
    /// The token the published recipe's name carries after the operating system
    /// (`AppStream<operating system>Graphics<this>Recipe`).
    recipe_token: &'static str,
}

/// The accelerated instance families of the model's `Image$SupportedInstanceFamilies`
/// enumeration (`Graphics G4`, `Graphics G5`, `Graphics G6`), and the ones AWS has
/// published accelerated images for since that doc was written, which it names by the same
/// `Graphics <generation>` convention.
const ACCELERATED_INSTANCE_FAMILIES: &[&str] =
    &["Graphics G4", "Graphics G5", "Graphics G6", "Graphics G7"];

/// The graphics accelerators the published catalog carries base images for: one per
/// accelerated instance family above — so a client choosing an image finds one for each
/// accelerated family it can launch a fleet or an image builder on — plus the image built
/// with the GPU vendor's generic driver, which is published under the vendor's own token
/// and runs on every one of those families.
const GRAPHICS_ACCELERATORS: &[Accelerator] = &[
    Accelerator {
        token: "G4dn",
        instance_family: "GRAPHICS_G4",
        families: &["Graphics G4"],
        recipe_token: "G4",
    },
    Accelerator {
        token: "G5",
        instance_family: "GRAPHICS_G5",
        families: &["Graphics G5"],
        recipe_token: "G5",
    },
    Accelerator {
        token: "G6",
        instance_family: "GRAPHICS_G6",
        families: &["Graphics G6"],
        recipe_token: "G6",
    },
    Accelerator {
        token: "G7",
        instance_family: "GRAPHICS_G7",
        families: &["Graphics G7"],
        recipe_token: "G7",
    },
    Accelerator {
        token: "NV",
        instance_family: "GRAPHICS_NV",
        families: ACCELERATED_INSTANCE_FAMILIES,
        recipe_token: "NV",
    },
];

/// The name AWS publishes its SAMPLE image under, the image carrying the sample
/// applications: `Amazon-AppStream2-Sample-Image-<MM-DD-YYYY>`.
///
/// It is published beside the base images of its platform and read through the same
/// catalog, but AWS does NOT name it with the base-image naming — it carries neither the
/// `AppStream-` head nor an operating-system token — so the name is carried here rather
/// than rendered from the family it belongs to.
const SAMPLE_IMAGE_NAME: &str = "Amazon-AppStream2-Sample-Image";

/// The days AWS publishes a Linux family's general-purpose base image, and its `G4dn` and
/// `G5` accelerated images, on — `YYYY-MM-DD`, the day the published name carries as
/// `<MM-DD-YYYY>`.
///
/// PUBLISHED INVENTORY, carried per family and per accelerator ([`PublishedOs`]): AWS
/// refreshes each family on its own days and ships an accelerator from the publication it
/// first supported it in, so one list of dates is not the catalog of every family.
const LINUX_RELEASES: &[&str] = &[
    "2025-05-30",
    "2025-09-05",
    "2025-11-10",
    "2026-02-18",
    "2026-04-16",
    "2026-08-31",
];

/// The same for a Linux family's `G6` accelerated image, which AWS first published in a
/// later publication than the `G4dn` and `G5` ones and has refreshed with the family since.
const LINUX_G6_RELEASES: &[&str] = &[
    "2025-07-28",
    "2025-09-05",
    "2025-11-10",
    "2026-02-18",
    "2026-04-16",
    "2026-08-31",
];

/// The publications the newest accelerated hardware has been published in: AWS has shipped
/// the `G7` image in one publication so far, and the image built with the GPU vendor's
/// generic driver in one of its own.
const NEWEST_ACCELERATOR_RELEASES: &[&str] = &["2026-08-31"];
const VENDOR_DRIVER_RELEASES: &[&str] = &["2026-09-22"];

/// The accelerated releases every Linux family of the catalog is published with, per
/// accelerator token ([`GRAPHICS_ACCELERATORS`]).
const LINUX_ACCELERATED_RELEASES: &[(&str, &[&str])] = &[
    ("G4dn", LINUX_RELEASES),
    ("G5", LINUX_RELEASES),
    ("G6", LINUX_G6_RELEASES),
    ("G7", NEWEST_ACCELERATOR_RELEASES),
    ("NV", VENDOR_DRIVER_RELEASES),
];

/// The days AWS publishes a Windows Server family's `G4dn` and `G5` accelerated images on,
/// which are not the days it publishes its Linux families on.
const WINDOWS_RELEASES: &[&str] = &[
    "2025-02-11",
    "2025-05-30",
    "2025-11-10",
    "2026-04-16",
    "2026-08-03",
];

/// The same for such a family's general-purpose image, which one publication more carries.
const WINDOWS_GENERAL_RELEASES: &[&str] = &[
    "2025-02-11",
    "2025-05-30",
    "2025-11-10",
    "2026-04-16",
    "2026-08-03",
    "2026-08-31",
];

/// The same for a Windows Server family's `G6` accelerated image.
const WINDOWS_G6_RELEASES: &[&str] = &[
    "2025-06-11",
    "2025-07-28",
    "2025-11-10",
    "2026-04-16",
    "2026-08-03",
];

/// The accelerated releases the Windows Server families that publish only the two oldest
/// accelerators are published with.
const WINDOWS_TWO_ACCELERATOR_RELEASES: &[(&str, &[&str])] =
    &[("G4dn", WINDOWS_RELEASES), ("G5", WINDOWS_RELEASES)];

/// The accelerated releases the Windows Server family that publishes every accelerator is
/// published with.
const WINDOWS_ACCELERATED_RELEASES: &[(&str, &[&str])] = &[
    ("G4dn", WINDOWS_RELEASES),
    ("G5", WINDOWS_RELEASES),
    ("G6", WINDOWS_G6_RELEASES),
    ("G7", NEWEST_ACCELERATOR_RELEASES),
    ("NV", VENDOR_DRIVER_RELEASES),
];

/// The publication the newest Windows Server release's accelerated images were first
/// published in, and the publications its general-purpose image carries.
const NEWEST_WINDOWS_RELEASES: &[&str] = &["2025-12-18"];
const NEWEST_WINDOWS_GENERAL_RELEASES: &[&str] = &["2025-12-18", "2026-08-31"];

/// The accelerated releases that newest Windows Server release is published with.
const NEWEST_WINDOWS_ACCELERATED_RELEASES: &[(&str, &[&str])] = &[
    ("G4dn", NEWEST_WINDOWS_RELEASES),
    ("G5", NEWEST_WINDOWS_RELEASES),
    ("G6", NEWEST_WINDOWS_RELEASES),
    ("G7", NEWEST_ACCELERATOR_RELEASES),
    ("NV", VENDOR_DRIVER_RELEASES),
];

/// The publications AWS has published the sample image in.
const SAMPLE_IMAGE_RELEASES: &[&str] = &["2023-03-11", "2024-06-17"];

/// The `AppstreamAgentVersion` a published Windows base image reports: the agent runs on
/// the Windows families, which report the newest one, and the Linux families state no agent
/// version at all.
const AGENT_VERSION_LATEST: &str = "LATEST";

/// One operating system the published catalog carries base images for.
#[derive(Debug, Clone, Copy)]
struct PublishedOs {
    /// The operating-system token a published image's name carries, and the one its
    /// published recipe's name carries (`AppStream<this>NonGraphicsRecipe`).
    token: &'static str,
    /// The subject of the description AWS publishes for this operating system's
    /// general-purpose base image: the words the published sentence opens with, before the
    /// clause stating what the image launches.
    ///
    /// PUBLISHED TEXT, not a rendering of [`Self::token`]: AWS words each operating system
    /// its own way (one names its distribution and its release in brackets, another spells
    /// its name out), so the sentence cannot be generated from the platform and is carried
    /// per operating system instead.
    general_description_subject: &'static str,
    /// The same subject for an ACCELERATED base image of this operating system, which AWS
    /// words separately from the general-purpose one.
    graphics_description_subject: &'static str,
    /// The image platform, one of `PLATFORM_TYPE_VALUES`.
    platform: &'static str,
    /// The agent version a published image of this family reports, and `None` for a family
    /// whose published images state none ([`AGENT_VERSION_LATEST`]).
    agent_version: Option<&'static str>,
    /// The days AWS publishes this family's GENERAL-PURPOSE base image on, `YYYY-MM-DD`.
    general_releases: &'static [&'static str],
    /// The days AWS publishes this family's ACCELERATED base images on, per accelerator
    /// token ([`GRAPHICS_ACCELERATORS`]); EMPTY for a family AWS publishes no accelerated
    /// image of.
    ///
    /// Carried per family AND per accelerator because that is how AWS publishes them: a
    /// family's accelerated image appears from the publication AWS first shipped that
    /// accelerator in, so two accelerators of one family do not carry the same dates and
    /// two families do not carry the same dates for one accelerator.
    accelerated_releases: &'static [(&'static str, &'static [&'static str])],
    /// The days AWS publishes this family's SAMPLE image on ([`SAMPLE_IMAGE_NAME`]), and
    /// EMPTY for a family that has none.
    sample_releases: &'static [&'static str],
}

/// The operating systems the published catalog covers: every one this API models an image
/// platform for and still publishes base images under
/// (`PLATFORM_TYPE_VALUES` in `ops/types/shared_types.rs`; `WINDOWS` is the platform of
/// the Windows release AWS published base images under before this snapshot and carries no
/// current base image).
const PUBLISHED_OPERATING_SYSTEMS: &[PublishedOs] = &[
    PublishedOs {
        token: "AmazonLinux2",
        general_description_subject: "AppStream amazon linux 2 image",
        graphics_description_subject: "AppStream amazon linux 2 image",
        platform: "AMAZON_LINUX2",
        agent_version: None,
        general_releases: LINUX_RELEASES,
        accelerated_releases: LINUX_ACCELERATED_RELEASES,
        sample_releases: &[],
    },
    PublishedOs {
        token: "RHEL8",
        general_description_subject: "AppStream redhat linux (RHEL 8) image",
        graphics_description_subject: "AppStream redhat linux image (RHEL 8)",
        platform: "RHEL8",
        agent_version: None,
        general_releases: LINUX_RELEASES,
        accelerated_releases: LINUX_ACCELERATED_RELEASES,
        sample_releases: &[],
    },
    PublishedOs {
        token: "RockyLinux8",
        general_description_subject: "AppStream Rocky Linux 8 image",
        graphics_description_subject: "AppStream Rocky Linux 8 image",
        platform: "ROCKY_LINUX8",
        agent_version: None,
        general_releases: LINUX_RELEASES,
        accelerated_releases: LINUX_ACCELERATED_RELEASES,
        sample_releases: &[],
    },
    PublishedOs {
        token: "UbuntuPro2404",
        general_description_subject: "AppStream Ubuntu Pro 24.04 image",
        graphics_description_subject: "AppStream Ubuntu Pro 24.04 image",
        platform: "UBUNTU_PRO_2404",
        agent_version: None,
        general_releases: LINUX_RELEASES,
        // AWS publishes no accelerated image of this family.
        accelerated_releases: &[],
        sample_releases: &[],
    },
    PublishedOs {
        token: "WinServer2016",
        // PUBLISHED TEXT: AWS words this operating system's base images with the service's
        // own name and no release in the subject, where the newer Windows Server images
        // name their release.
        general_description_subject: "AppStream image",
        graphics_description_subject: "AppStream image",
        platform: "WINDOWS_SERVER_2016",
        agent_version: Some(AGENT_VERSION_LATEST),
        general_releases: WINDOWS_RELEASES,
        accelerated_releases: WINDOWS_TWO_ACCELERATOR_RELEASES,
        sample_releases: &[],
    },
    PublishedOs {
        token: "WinServer2019",
        general_description_subject: "AppStream Windows Server 2019 image",
        graphics_description_subject: "AppStream Windows Server 2019 image",
        platform: "WINDOWS_SERVER_2019",
        agent_version: Some(AGENT_VERSION_LATEST),
        general_releases: WINDOWS_GENERAL_RELEASES,
        accelerated_releases: WINDOWS_TWO_ACCELERATOR_RELEASES,
        // The sample image is published on this family's platform.
        sample_releases: SAMPLE_IMAGE_RELEASES,
    },
    PublishedOs {
        token: "WinServer2022",
        general_description_subject: "AppStream Windows Server 2022 image",
        graphics_description_subject: "AppStream Windows Server 2022 image",
        platform: "WINDOWS_SERVER_2022",
        agent_version: Some(AGENT_VERSION_LATEST),
        general_releases: WINDOWS_GENERAL_RELEASES,
        accelerated_releases: WINDOWS_ACCELERATED_RELEASES,
        sample_releases: &[],
    },
    PublishedOs {
        token: "WinServer2025",
        general_description_subject: "AppStream Windows Server 2025 image",
        graphics_description_subject: "AppStream Windows Server 2025 image",
        platform: "WINDOWS_SERVER_2025",
        agent_version: Some(AGENT_VERSION_LATEST),
        general_releases: NEWEST_WINDOWS_GENERAL_RELEASES,
        accelerated_releases: NEWEST_WINDOWS_ACCELERATED_RELEASES,
        sample_releases: &[],
    },
];

/// One release batch of the published base images this catalog ships.
#[derive(Debug, Clone, Copy)]
struct PublishedBatch {
    /// The day the batch was released, `YYYY-MM-DD` — the day its images' names carry.
    released: &'static str,
    /// The day the recipe revision the publication's images were built from was released,
    /// `YYYY-MM-DD`.
    ///
    /// PUBLISHED per publication and carried rather than derived from [`Self::released`] or
    /// from the publication before it: a revision is cut and released before the images
    /// built from it, but HOW far before is published data of that revision — some
    /// publications report a revision released around their own day and some one an earlier
    /// publication released — and two publications built from one revision report the SAME
    /// instant.
    recipe_released: &'static str,
    /// The NVIDIA GRID driver release the batch's ACCELERATED images were built with, and
    /// `None` for a batch whose published images state no software metadata.
    ///
    /// PUBLISHED per batch: AWS builds a batch's accelerated images from one driver
    /// release, and the batches that publish the driver's version are the ones whose
    /// snapshot states it. The model's `ImageSoftwareMetadata$nvidiaGridDriverVersion`
    /// doc: "The version of the NVIDIA GRID driver installed on the image. This field is
    /// empty if no NVIDIA GRID driver is installed", and its `@pattern` is
    /// `^[0-9]+(\.[0-9]+){1,2}$` (`smithy_query(query="shape",
    /// shape="ImageSoftwareMetadata")`).
    nvidia_grid_driver: Option<&'static str>,
    /// The revision the NON-GRAPHICS recipe line published for this batch's images carried,
    /// and the one its GRAPHICS lines carried.
    ///
    /// PUBLISHED per publication and carried rather than counted off this list's order: the
    /// revision AWS publishes for a recipe build is data of that build, and a revision
    /// serves every publication until the next one is cut — so two publications built from
    /// one revision report the same revision and the same release ([`Self::recipe_released`])
    /// — which no position in a list of publications produces.
    general_recipe_revision: u32,
    graphics_recipe_revision: u32,
}

/// The published base-image publications this catalog ships, oldest first: what every
/// image RELEASED on that day states about its publication.
///
/// AWS refreshes its published base images in dated publications and names every image
/// after the day it was released, so the date is the `<MM-DD-YYYY>` tail of each image's
/// name. WHICH images a publication carries is not here but on the family
/// ([`PublishedOs::general_releases`] and [`PublishedOs::accelerated_releases`]): AWS
/// publishes each family, and each accelerator of a family, on its own days, so one list of
/// dates is not the catalog of every family. The images of every entry are published SIDE BY
/// SIDE, because a publication does not withdraw the one before it: an account can still
/// address an image of an older one. A publication released later is another entry here,
/// named by the families that carry it.
const PUBLISHED_RELEASE_BATCHES: &[PublishedBatch] = &[
    PublishedBatch {
        released: "2023-03-11",
        // The oldest publication of the snapshot has none before it, so the revision it was
        // built from is the one its own publication released.
        recipe_released: "2023-03-11",
        nvidia_grid_driver: None,
        general_recipe_revision: 4,
        graphics_recipe_revision: 3,
    },
    PublishedBatch {
        released: "2024-06-17",
        recipe_released: "2024-06-17",
        nvidia_grid_driver: None,
        general_recipe_revision: 5,
        graphics_recipe_revision: 4,
    },
    PublishedBatch {
        released: "2025-02-11",
        recipe_released: "2024-06-17",
        nvidia_grid_driver: None,
        general_recipe_revision: 6,
        graphics_recipe_revision: 5,
    },
    PublishedBatch {
        released: "2025-05-30",
        // The revision this publication's images were built from was released on its own
        // day: a revision is not always cut a publication ahead, so the day is carried per
        // publication rather than read off the publication before it.
        recipe_released: "2025-05-30",
        nvidia_grid_driver: None,
        general_recipe_revision: 7,
        graphics_recipe_revision: 6,
    },
    // Built from the revision the publication above it was: its images report that
    // revision and its release.
    PublishedBatch {
        released: "2025-06-11",
        recipe_released: "2025-05-30",
        nvidia_grid_driver: None,
        general_recipe_revision: 7,
        graphics_recipe_revision: 6,
    },
    PublishedBatch {
        released: "2025-07-28",
        recipe_released: "2025-05-30",
        nvidia_grid_driver: None,
        general_recipe_revision: 8,
        graphics_recipe_revision: 7,
    },
    PublishedBatch {
        released: "2025-09-05",
        recipe_released: "2025-07-28",
        nvidia_grid_driver: None,
        general_recipe_revision: 9,
        graphics_recipe_revision: 8,
    },
    PublishedBatch {
        released: "2025-11-10",
        recipe_released: "2025-11-11",
        nvidia_grid_driver: None,
        general_recipe_revision: 10,
        graphics_recipe_revision: 9,
    },
    PublishedBatch {
        released: "2025-12-18",
        recipe_released: "2025-11-11",
        nvidia_grid_driver: None,
        general_recipe_revision: 10,
        graphics_recipe_revision: 9,
    },
    // Built from the SAME recipe revision as the publication above it: a revision serves
    // every publication until the next one is released.
    PublishedBatch {
        released: "2026-02-18",
        recipe_released: "2025-11-11",
        nvidia_grid_driver: None,
        general_recipe_revision: 11,
        graphics_recipe_revision: 10,
    },
    PublishedBatch {
        released: "2026-04-16",
        recipe_released: "2026-02-18",
        nvidia_grid_driver: None,
        general_recipe_revision: 12,
        graphics_recipe_revision: 11,
    },
    PublishedBatch {
        released: "2026-08-03",
        recipe_released: "2026-02-18",
        nvidia_grid_driver: None,
        general_recipe_revision: 12,
        graphics_recipe_revision: 11,
    },
    PublishedBatch {
        released: "2026-08-31",
        recipe_released: "2026-08-31",
        nvidia_grid_driver: Some("595.91.07"),
        general_recipe_revision: 13,
        graphics_recipe_revision: 12,
    },
    // The GRID release of the publication above is the one current when this one was
    // built, so its accelerated images carry the same driver.
    PublishedBatch {
        released: "2026-09-22",
        recipe_released: "2026-08-31",
        nvidia_grid_driver: Some("595.91.07"),
        general_recipe_revision: 14,
        graphics_recipe_revision: 13,
    },
];

/// How long after the day its name carries a batch's publication run begins.
///
/// A batch is CUT on the day its images' names carry and its images are built and published
/// afterwards, so no published image was created at midnight of the date in its name: the
/// run opens at the start of the following day.
const PUBLICATION_RUN_BEGINS_AFTER_MILLIS: i64 = 24 * 60 * 60 * 1_000;

/// How long one published image's build takes within its batch's publication run.
///
/// The images of a batch are built one after another rather than at one instant, so each
/// carries its OWN publish instant, at sub-second precision, and a client that orders or
/// selects base images by `Image$CreatedTime` gets an order rather than one tie across a
/// whole batch. What AWS stamps on each build is published data of that build; what the
/// snapshot states is the sequence the builds of one batch complete in.
const PER_IMAGE_BUILD_MILLIS: i64 = 2_137;

/// How far the instant a published image is RELEASED to the catalog precedes the instant
/// its record states it was created at.
///
/// `Image$CreatedTime` ("The time the image was created") and
/// `Image$PublicBaseImageReleasedDate` ("The release date of the public base image") are
/// two instants of one publication and not one value reported twice: the released date of
/// a published image falls a fraction of a second before its creation stamp.
const RELEASED_BEFORE_CREATED_MILLIS: i64 = 125;

/// One published image of the catalog: the family it belongs to, the accelerator it is
/// built for when it is a graphics image, whether AWS publishes it under the sample image's
/// own name, and the publication it was released in.
#[derive(Debug, Clone, Copy)]
struct PublishedImage {
    os: PublishedOs,
    accelerator: Option<Accelerator>,
    /// Whether this is the family's SAMPLE image, which AWS names [`SAMPLE_IMAGE_NAME`]
    /// rather than with the base-image naming.
    sample: bool,
    batch: PublishedBatch,
    /// This image's place in its publication run: how many of that publication's images
    /// were built before it ([`PublishedImage::publish_instants`]).
    position_in_batch: u32,
}

/// The date slot of a published image's name: the release date written `MM-DD-YYYY`, the
/// form AWS's base-image names carry it in.
fn name_date(released: &str) -> String {
    let mut fields = released.split('-');
    match (fields.next(), fields.next(), fields.next()) {
        (Some(year), Some(month), Some(day)) => format!("{month}-{day}-{year}"),
        _ => released.to_string(),
    }
}

impl PublishedImage {
    /// The name a fleet or image builder names this image by:
    /// `AppStream-[Graphics-<accelerator>-]<operating system>-<MM-DD-YYYY>`, AWS's naming
    /// of its published base images — and [`SAMPLE_IMAGE_NAME`]`-<MM-DD-YYYY>` for the
    /// sample image, which AWS publishes under a name of its own.
    fn name(&self) -> String {
        let date = name_date(self.batch.released);
        if self.sample {
            return format!("{SAMPLE_IMAGE_NAME}-{date}");
        }
        let os = self.os.token;
        match self.accelerator {
            Some(accelerator) => {
                format!("AppStream-Graphics-{}-{os}-{date}", accelerator.token)
            }
            None => format!("AppStream-{os}-{date}"),
        }
    }

    /// The description AWS publishes for the image: the subject its operating system is
    /// published under, and the clause stating what the image launches — an accelerated
    /// image names the accelerator the instances it launches carry.
    ///
    /// The subject is the operating system's PUBLISHED text and not a rendering of its
    /// platform or its name token ([`PublishedOs::general_description_subject`]).
    fn description(&self) -> String {
        match self.accelerator {
            Some(accelerator) => format!(
                "{} for launching Graphics {} image builder instances",
                self.os.graphics_description_subject, accelerator.token
            ),
            None => format!(
                "{} for launching image builder instances",
                self.os.general_description_subject
            ),
        }
    }

    /// The instance families a fleet or image builder may launch this image on: the ones
    /// a graphics image's accelerator serves, or the general-purpose families.
    fn supported_instance_families(&self) -> Vec<String> {
        match self.accelerator {
            Some(accelerator) => accelerator
                .families
                .iter()
                .map(|family| (*family).to_string())
                .collect(),
            None => GENERAL_INSTANCE_FAMILIES
                .iter()
                .map(|family| (*family).to_string())
                .collect(),
        }
    }

    /// The `InstanceFamily` token the image reports: the accelerated family a graphics
    /// image's hardware is, and for a general-purpose image the first of the families it
    /// serves, written as a token ([`instance_family_token`]).
    fn instance_family(&self) -> Option<String> {
        match self.accelerator {
            Some(accelerator) => Some(accelerator.instance_family.to_string()),
            None => GENERAL_INSTANCE_FAMILIES
                .first()
                .map(|family| instance_family_token(family)),
        }
    }

    /// The published recipe this image was built from: its name — one recipe per operating
    /// system and accelerator, shared by every publication's image of that combination —
    /// and the revision of it the publication that released this image was built from,
    /// which that publication CARRIES ([`PublishedBatch::general_recipe_revision`]).
    fn recipe(&self) -> (String, u32) {
        match self.accelerator {
            Some(accelerator) => (
                format!(
                    "AppStream{}Graphics{}Recipe",
                    self.os.token, accelerator.recipe_token
                ),
                self.batch.graphics_recipe_revision,
            ),
            None => (
                format!("AppStream{}NonGraphicsRecipe", self.os.token),
                self.batch.general_recipe_revision,
            ),
        }
    }

    /// The software metadata the image states: the NVIDIA GRID driver version its batch
    /// published for its accelerated images, and nothing for an image with no such driver
    /// installed — which is every general-purpose image, and every accelerated image of a
    /// batch that published no driver version.
    fn image_software_metadata(&self) -> Option<ImageSoftwareMetadata> {
        self.accelerator?;
        self.batch
            .nvidia_grid_driver
            .map(|version| ImageSoftwareMetadata {
                nvidia_grid_driver_version: Some(version.to_string()),
            })
    }

    /// The two instants this published image states: the one it was created at
    /// (`Image$CreatedTime`) and the one it was released to the catalog at
    /// (`Image$PublicBaseImageReleasedDate`).
    ///
    /// Both are the IMAGE's own and neither is the batch's date: the batch is cut on the
    /// day its names carry, its publication run opens the following day
    /// ([`PUBLICATION_RUN_BEGINS_AFTER_MILLIS`]) and its images are built one after
    /// another, so each image of a batch reports a distinct instant, at sub-second
    /// precision, after the date in its name — and its released date falls a fraction of a
    /// second before its creation stamp ([`RELEASED_BEFORE_CREATED_MILLIS`]).
    fn publish_instants(&self) -> (::aws_smithy_types::DateTime, ::aws_smithy_types::DateTime) {
        let batch_day = instant(&format!("{}T00:00:00Z", self.batch.released));
        let built = i64::from(self.position_in_batch) + 1;
        let created_millis = batch_day.secs() * 1_000
            + PUBLICATION_RUN_BEGINS_AFTER_MILLIS
            + built * PER_IMAGE_BUILD_MILLIS;
        (
            ::aws_smithy_types::DateTime::from_millis(created_millis),
            ::aws_smithy_types::DateTime::from_millis(
                created_millis - RELEASED_BEFORE_CREATED_MILLIS,
            ),
        )
    }

    /// The stored record this published image is read out of.
    fn record(&self) -> ImageRecord {
        let (created, released) = self.publish_instants();
        // The recipe revision the image was built from was released before the image: a
        // revision is cut, released and then built from, and the batches built from one
        // revision all report its release.
        let recipe_released = instant(&format!("{}T00:00:00Z", self.batch.recipe_released));
        let name = self.name();
        let (recipe_name, recipe_revision) = self.recipe();
        ImageRecord {
            // AWS publishes the image under its own name, so the name to display for it
            // is that name.
            display_name: Some(name.clone()),
            description: Some(self.description()),
            name,
            // Every Region and every account carries the published image, so its ARN is
            // the accountless one of the Region a request addresses rather than a stored
            // one.
            arn: None,
            base_image_arn: None,
            state: IMAGE_STATE_AVAILABLE.to_string(),
            visibility: VISIBILITY_PUBLIC.to_string(),
            // "Indicates whether an image builder can be launched from this image":
            // a published base image is what an image builder starts from.
            image_builder_supported: true,
            // No image builder produced it, and nothing has gone wrong with it.
            image_builder_name: None,
            platform: self.os.platform.to_string(),
            state_change_reason: None,
            applications: Vec::new(),
            // The image's own publish instants, which are two instants of one publication
            // and not the day its name carries ([`PublishedImage::publish_instants`]).
            created_time: created,
            public_base_image_released_date: Some(released),
            // The agent version the image's family publishes, which the Windows families
            // report and the Linux ones state none of ([`PublishedOs::agent_version`]).
            appstream_agent_version: self.os.agent_version.map(str::to_string),
            // Sharing permissions belong to an account's own private image.
            image_permissions: None,
            image_errors: Vec::new(),
            // Whether the image is on the newest agent is what its agent version states: a
            // family that reports the newest agent ([`AGENT_VERSION_LATEST`]) is on it, and
            // a family that states no agent version is not.
            latest_appstream_agent_version: Some(
                match self.os.agent_version {
                    Some(AGENT_VERSION_LATEST) => super::LATEST_APPSTREAM_AGENT_VERSION_TRUE,
                    _ => LATEST_APPSTREAM_AGENT_VERSION_FALSE,
                }
                .to_string(),
            ),
            supported_instance_families: self.supported_instance_families(),
            // A base image AWS publishes serves no instance type group of its own, and
            // states so with an empty list rather than by leaving the member out.
            supported_instance_type_groups: Vec::new(),
            dynamic_app_providers_enabled: Some(DYNAMIC_APP_PROVIDERS_DISABLED.to_string()),
            image_shared_with_others: Some(IMAGE_SHARED_WITH_OTHERS_FALSE.to_string()),
            // A published base image includes no licence-included application.
            managed_software_included: Some(false),
            image_type: Some(IMAGE_TYPE_NATIVE.to_string()),
            image_software_metadata: self.image_software_metadata(),
            instance_family: self.instance_family(),
            // AWS publishes the licence of the operating system with the image, so the
            // account brings none of its own.
            byol: Some(false),
            root_volume_config: Some(ImageVolumeConfig {
                volume_size_in_gb: Some(ROOT_VOLUME_SIZE_IN_GB),
                volume_type: Some(ROOT_VOLUME_TYPE.to_string()),
            }),
            // The image carries the applications it was built with rather than a catalog
            // resolved at session start.
            dynamic_application_catalog_enabled: Some(false),
            // The recipe a base image was built from is the published build it came out
            // of: one recipe per operating system and accelerator, at the revision this
            // batch was built from.
            appstream_recipe_name: Some(recipe_name),
            appstream_recipe_version: Some(recipe_revision),
            appstream_recipe_released: Some(recipe_released),
        }
    }
}

/// The publication of [`PUBLISHED_RELEASE_BATCHES`] released on `released`
/// (`YYYY-MM-DD`), and `None` when the table carries none for that day — which is how a
/// family's release list and the publication table are kept in step: a date no publication
/// states publishes no image, and the module's own tests assert that every date a family
/// publishes on is a publication the table carries.
fn publication(released: &str) -> Option<PublishedBatch> {
    PUBLISHED_RELEASE_BATCHES
        .iter()
        .find(|batch| batch.released == released)
        .copied()
}

/// The accelerator of [`GRAPHICS_ACCELERATORS`] a family's release list names by `token`.
fn accelerator(token: &str) -> Option<Accelerator> {
    GRAPHICS_ACCELERATORS
        .iter()
        .find(|accelerator| accelerator.token == token)
        .copied()
}

/// Every image AWS publishes to every account in the shipped snapshot: for each family of
/// [`PUBLISHED_OPERATING_SYSTEMS`], its sample image, its general-purpose image and its
/// accelerated images, each on the days THAT family publishes that image on
/// ([`PublishedOs::general_releases`], [`PublishedOs::accelerated_releases`]).
///
/// The rows are NOT the cross product of the publications and the families: AWS publishes
/// each family on its own days and ships a family's accelerated image from the publication
/// it first supported that accelerator in, so a name one family publishes on a day is not a
/// name another family publishes at all.
///
/// Within one publication the rows walk in the order that publication's run built them,
/// which is what gives each of them its own publish instant
/// ([`PublishedImage::publish_instants`]).
fn published_images() -> Vec<PublishedImage> {
    let mut published: Vec<PublishedImage> = Vec::new();
    // How many images of each publication have been built already, so every image of one
    // publication carries its own place in that publication's run.
    let mut built_in_publication: BTreeMap<&'static str, u32> = BTreeMap::new();
    for os in PUBLISHED_OPERATING_SYSTEMS {
        let mut rows: Vec<(&'static str, Option<Accelerator>, bool)> = Vec::new();
        for released in os.sample_releases {
            rows.push((released, None, true));
        }
        for released in os.general_releases {
            rows.push((released, None, false));
        }
        for (token, releases) in os.accelerated_releases {
            let Some(accelerator) = accelerator(token) else {
                // The two halves of the table disagree: the family names an accelerator the
                // catalog does not state. A debug build fails here rather than seeding a
                // catalog that is quietly short of a published line, which a read would
                // answer as if AWS published no such image; a release build drops the line
                // instead of refusing to serve the rest of the catalog.
                debug_assert!(
                    false,
                    "the accelerator {token:?} of {:?} is not stated in the catalog",
                    os.token
                );
                continue;
            };
            for released in *releases {
                rows.push((released, Some(accelerator), false));
            }
        }
        for (released, accelerator, sample) in rows {
            let Some(batch) = publication(released) else {
                // The same disagreement on the other half: the family publishes on a day no
                // publication states.
                debug_assert!(
                    false,
                    "the publication of {released:?} that {:?} publishes on is not stated",
                    os.token
                );
                continue;
            };
            let position = built_in_publication.entry(released).or_default();
            published.push(PublishedImage {
                os: *os,
                accelerator,
                sample,
                batch,
                position_in_batch: *position,
            });
            *position += 1;
        }
    }
    published
}

/// The image catalog a fresh store starts from: one record per published base image,
/// keyed by the name a fleet or image builder names it by.
///
/// BOUNDED by the shipped table: this seed adds no record per request, and an operation
/// that mints an image checks the map against
/// [`super::MAX_RECORDS_PER_STORE`] before inserting.
pub fn seed_image_catalog() -> BTreeMap<String, ImageRecord> {
    published_images()
        .iter()
        .map(|published| {
            let record = published.record();
            (record.name.clone(), record)
        })
        .collect()
}

impl ComAmazonawsAppstreamPhotonadminproxyserviceState {
    /// The image stored under the ARN asked about, as the Region `region` addresses it;
    /// `None` when this service holds none under it.
    ///
    /// An image is addressed by name or by ARN, and a stored ARN must match in full, so an
    /// ARN naming another Region's or another account's resource addresses no image here.
    /// The name in the ARN is what the record is keyed by, so the lookup is one map probe
    /// rather than a scan.
    pub fn image_by_arn(&self, region: &str, arn: &str) -> Option<&ImageRecord> {
        let (resource_type, name) = arn_resource(arn);
        (resource_type == IMAGE_ARN_RESOURCE_TYPE)
            .then(|| self.images.get(&name))
            .flatten()
            .filter(|record| record.arn(region) == arn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every date a family publishes an image on, from all three of its release lists.
    fn family_releases() -> Vec<(&'static str, &'static str)> {
        let mut releases: Vec<(&'static str, &'static str)> = Vec::new();
        for os in PUBLISHED_OPERATING_SYSTEMS {
            for released in os
                .sample_releases
                .iter()
                .chain(os.general_releases)
                .chain(os.accelerated_releases.iter().flat_map(|(_, dates)| *dates))
            {
                releases.push((os.token, released));
            }
        }
        releases
    }

    /// RULE: the two halves of the catalog are kept in step — every day a family publishes
    /// an image on is a publication the table states, so no row is dropped for want of the
    /// publication's own data, and every publication the table states is one some family
    /// publishes on, so the table carries no publication nothing is released in.
    #[test]
    fn the_families_and_the_publications_name_the_same_days() {
        let stated: ::std::collections::BTreeSet<&str> = PUBLISHED_RELEASE_BATCHES
            .iter()
            .map(|batch| batch.released)
            .collect();
        for (family, released) in family_releases() {
            assert!(
                stated.contains(released),
                "case {family:?}: the publication of {released:?} must be stated, got \
                 {stated:?}"
            );
        }
        let published: ::std::collections::BTreeSet<&str> = family_releases()
            .into_iter()
            .map(|(_, released)| released)
            .collect();
        for released in &stated {
            assert!(
                published.contains(released),
                "case {released:?}: a publication the table states must publish an image, \
                 got {published:?}"
            );
        }
    }

    /// RULE: the publications are stated oldest first and each day once, so the recipe
    /// revisions they carry walk in the order the builds were published.
    #[test]
    fn the_publications_are_stated_oldest_first_and_each_day_once() {
        let days: Vec<&str> = PUBLISHED_RELEASE_BATCHES
            .iter()
            .map(|batch| batch.released)
            .collect();
        let mut sorted = days.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            days, sorted,
            "case \"the publication table\": expected the days oldest first and once each, \
             got {days:?}"
        );
        for batch in PUBLISHED_RELEASE_BATCHES {
            assert!(
                batch.general_recipe_revision > batch.graphics_recipe_revision,
                "case {:?}: the publication states a revision per recipe line, got {} and {}",
                batch.released,
                batch.general_recipe_revision,
                batch.graphics_recipe_revision
            );
        }
    }

    /// RULE: every accelerator a family's release list names is one the catalog states, so
    /// no family's accelerated line is dropped for want of an accelerator to build it from.
    #[test]
    fn every_accelerator_a_family_publishes_is_stated() {
        for os in PUBLISHED_OPERATING_SYSTEMS {
            for (token, releases) in os.accelerated_releases {
                assert!(
                    accelerator(token).is_some(),
                    "case {:?}: the accelerator {token:?} must be stated in the catalog",
                    os.token
                );
                assert!(
                    !releases.is_empty(),
                    "case {:?}: the accelerator {token:?} is listed, so it publishes an image",
                    os.token
                );
            }
        }
    }

    /// RULE: a family publishes each of its names once, so the catalog holds one record per
    /// published name and no row is overwritten by another.
    #[test]
    fn every_published_name_is_published_once() {
        let images = published_images();
        let mut seen: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
        for image in &images {
            let name = image.name();
            assert!(
                seen.insert(name.clone()),
                "case {name:?}: a published name is published once, got it twice"
            );
        }
        assert_eq!(
            seed_image_catalog().len(),
            images.len(),
            "case \"the seeded catalog\": expected one record per published image, got {} of {}",
            seed_image_catalog().len(),
            images.len()
        );
    }
}
