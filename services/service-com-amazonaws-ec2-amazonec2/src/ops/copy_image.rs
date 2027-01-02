// SPDX-License-Identifier: CC0-1.0

//! @op CopyImage
//! IMPLEMENTED: mints a NEW AMI that is a copy of the stored image the request names,
//! records the lineage back to it, gives its Amazon EBS devices snapshots of their own, and
//! answers the id it minted — this is the ONLY file to touch for this operation.
//!
//! The rules this handler keeps:
//!
//! 1. THE COPY IS AN AMI IN ITS OWN RIGHT, COMPUTED FROM THE STORED SOURCE: its own id,
//!    creation date and private launch permission, the REQUEST's name and description, and
//!    the facts of the image's contents read off the source record — architecture, platform
//!    and its billing strings, boot mode, IMDS and NitroTPM support, the root device and how
//!    it is backed, the virtualization, enhanced networking, kernel and RAM disk, the product
//!    codes a paid image carries and the UEFI variable store, or off the crate's default
//!    EBS-backed Linux image for an AMI this emulator holds no record of ([`source_content_facts`])
//!    — so `DescribeImages` reports the copy exactly as it reports a registered AMI and nothing
//!    about it is invented here.
//! 2. THE COPY RECORDS ITS PARENT: "the ID of the source AMI from which the AMI was
//!    created" (`Image$SourceImageId`) and "the Region of the source AMI"
//!    (`Image$SourceImageRegion`) are the image the request copied and the Region it named,
//!    which is the pair `GetImageAncestry` walks a lineage over and `DescribeImages` reports.
//! 3. EACH BACKING SNAPSHOT IS COPIED TOO: "the specified completion duration applies to
//!    each of the snapshots associated with the AMI" and "specifies whether to encrypt the
//!    snapshots of the copied image", so every Amazon EBS device of the copy restores from a
//!    snapshot of THIS account that this call makes — stored beside the ones `CopySnapshot`
//!    makes, each with the encryption state and key ITS OWN source device carries, raised to
//!    encrypted where the request or the destination Region's encryption-by-default setting
//!    asks for it ([`copied_mappings`]) — rather than from the source's own snapshot.
//! 4. THE COPY IS ASYNCHRONOUS: "initiates an AMI copy operation", so the image is stored
//!    [`crate::state::IMAGE_STATE_PENDING`] and reaches
//!    [`crate::state::IMAGE_STATE_AVAILABLE`] on the clock, once the snapshots it is backed
//!    by have completed ([`crate::state::ComAmazonawsEc2Amazonec2State::image_available_at`]).
//!    Nothing sleeps for it and no caller moves it.
//! 5. ONE `ClientToken` NAMES ONE AMI: "unique, case-sensitive identifier you provide to
//!    ensure idempotency of the request" (`ClientToken`), so a replay of the same request
//!    answers the image the first call minted and copies nothing more.
//! 6. A DESTINATION ZONE IS A LOCAL ZONE OF THIS REGION, OR THE REQUEST IS REFUSED:
//!    `DestinationAvailabilityZone` / `DestinationAvailabilityZoneId` place the new AMI "in a
//!    Local Zone", so each is resolved against the Local Zones the Region publishes
//!    ([`crate::state::published_local_zones`]) — a standard Availability Zone, a Local Zone
//!    of another Region and a value that is no zone at all are refused alike, and a copy into
//!    one of this Region's Local Zones is backed by snapshots in that zone. An Outpost
//!    destination (`DestinationOutpostArn`) is refused, this emulator having no Outpost in
//!    any Region.
//! 7. THE COPY INHERITS THE SOURCE'S WATERMARKS: "watermarks are inherited by derivative
//!    images created with CopyImage" (`AttachImageWatermark`), and each row names the AMI the
//!    watermark was originally attached to, so the source's `ImageWatermarks` are carried
//!    across unchanged onto a list of the copy's own — which is why a later detach from the
//!    source leaves the copy carrying it.
//!
//! The SOURCE is the AMI the request names IN THE REGION it named as the source:
//! `SourceRegion` is "the name of the Region that contains the AMI to copy", and an AMI is a
//! resource of one Region, so the Region takes part in resolving the image and is then recorded
//! as the parent's. EC2's own ordering decides how a value that names no stored image is
//! answered — the FORM question first, in the quoted-id sentence this crate words a malformed
//! AMI id with, and then the EXISTENCE one:
//!
//! * an id this service could have ISSUED ITSELF — one inside the runs this account's mints
//!   cover, or a value outside the issued long form, the short form carrying no identifier to
//!   decode — is resolved against the account's image store: a value outside the printed id form
//!   is no AMI id at all and is answered as malformed in the quoted-id sentence this crate words
//!   that code with, and an id the store holds no visible image of that Region under is the class
//!   of a request the service cannot serve, naming the source AMI and the Region it was looked for
//!   in ([`source_image_not_found_in_region`]) rather than the AMI-id not-found class the describes
//!   of this Region's own images answer;
//! * an identifier OUTSIDE those runs is an id ANOTHER account's AMI can carry, a mint allotting
//!   only its own account's ids, so it names an AMI this emulator HOLDS NO RECORD OF — one the
//!   caller can see, "the images available to you include public images" (`DescribeImages`) — and
//!   the copy is SERVED from it, the way a launch from such an AMI is, with the facts of its
//!   contents read off the crate's default EBS-backed Linux image ([`source_content_facts`]) and
//!   its root device off the one that AMI publishes
//!   ([`crate::state::ComAmazonawsEc2Amazonec2State::unseen_image_block_device_mappings`]). Whether
//!   such an identifier decodes to an AMI Amazon EC2 itself issued is a question only the issuing
//!   service can answer, so this service makes no finer a distinction there.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CopyImage::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CopyImage`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")
//! ```
//!
//! Initiates an AMI copy operation. You must specify the source AMI ID and both the source
//! and destination locations. The copy operation must be initiated in the destination
//! Region. CopyImage supports the following source to destination copies: Region to Region
//! Region to Outpost Parent Region to Local Zone Local Zone to parent Region Between Local
//! Zones with the same parent Region (only supported for certain Local Zones) CopyImage
//! does not support the following source to destination copies: Local Zone to non-parent
//! Regions Between Local Zones with different parent Regions Local Zone to Outpost Outpost
//! to Local Zone Outpost to Region Between Outposts Within same Outpost Cross-partition
//! copies (use CreateStoreImageTask instead) Destination specification Region to Region:
//! The destination Region is the Region in which you initiate the copy operation. Region to
//! Outpost: Specify the destination using the DestinationOutpostArn parameter (the ARN of
//! the Outpost) Region to Local Zone, and Local Zone to Local Zone copies: Specify the
//! destination using the DestinationAvailabilityZone parameter (the name of the destination
//! Local Zone) or DestinationAvailabilityZoneId parameter (the ID of the destination Local
//! Zone). Snapshot encryption Region to Outpost: Backing snapshots copied to an Outpost are
//! encrypted by default using the default encryption key for the Region or the key that you
//! specify. Outposts do not support unencrypted snapshots. Region to Local Zone, and Local
//! Zone to Local Zone: Not all Local Zones require encrypted snapshots. In Local Zones that
//! require encrypted snapshots, backing snapshots are automatically encrypted during copy.
//! In Local Zones where encryption is not required, snapshots retain their original
//! encryption state (encrypted or unencrypted) by default. For more information, including
//! the required permissions for copying an AMI, see Copy an Amazon EC2 AMI in the Amazon
//! EC2 User Guide.
//!
//! ## Input
//!
//! * `ClientToken` (CopyImageClientToken, len 0..128, @idempotencyToken) — Unique,
//!   case-sensitive identifier you provide to ensure idempotency of the request. For more
//!   information, see Ensuring idempotency in Amazon EC2 API requests in the Amazon EC2 API
//!   Reference.
//! * `CopyImageTags` (Boolean) — Specifies whether to copy your user-defined AMI tags to the
//!   new AMI. The following tags are not be copied: System tags (prefixed with aws:) For
//!   public and shared AMIs, user-defined tags that are attached by other Amazon Web Services
//!   accounts, except tags with the ec2:SharedTag/ prefix. For more information about tag
//!   sharing, see Sharing tags in the Amazon EC2 User Guide. Default: Your user-defined AMI
//!   tags are not copied.
//! * `Description` (ImageDescriptionRequest, len 0..255) — A description for the new AMI.
//! * `DestinationAvailabilityZone` (String) — The Local Zone for the new AMI (for example,
//!   cn-north-1-pkx-1a). Only one of DestinationAvailabilityZone,
//!   DestinationAvailabilityZoneId, or DestinationOutpostArn can be specified.
//! * `DestinationAvailabilityZoneId` (String) — The ID of the Local Zone for the new AMI (for
//!   example, cnn1-pkx1-az1). Only one of DestinationAvailabilityZone,
//!   DestinationAvailabilityZoneId, or DestinationOutpostArn can be specified.
//! * `DestinationOutpostArn` (String) — The Amazon Resource Name (ARN) of the Outpost for the
//!   new AMI. Only specify this parameter when copying an AMI from an Amazon Web Services
//!   Region to an Outpost. The AMI must be in the Region of the destination Outpost. You
//!   can't copy an AMI from an Outpost to a Region, from one Outpost to another, or within
//!   the same Outpost. For more information, see Copy AMIs from an Amazon Web Services Region
//!   to an Outpost in the Amazon EBS User Guide. Only one of DestinationAvailabilityZone,
//!   DestinationAvailabilityZoneId, or DestinationOutpostArn can be specified.
//! * `DryRun` (Boolean) — Checks whether you have the required permissions for the action,
//!   without actually making the request, and provides an error response. If you have the
//!   required permissions, the error response is DryRunOperation. Otherwise, it is
//!   UnauthorizedOperation.
//! * `Encrypted` (Boolean) — Specifies whether to encrypt the snapshots of the copied image.
//!   You can encrypt a copy of an unencrypted snapshot, but you cannot create an unencrypted
//!   copy of an encrypted snapshot. The default KMS key for Amazon EBS is used unless you
//!   specify a non-default Key Management Service (KMS) KMS key using KmsKeyId. For more
//!   information, see Use encryption with EBS-backed AMIs in the Amazon EC2 User Guide.
//! * `KmsKeyId` (KmsKeyId) — The identifier of the symmetric Key Management Service (KMS) KMS
//!   key to use when creating encrypted volumes. If this parameter is not specified, your
//!   Amazon Web Services managed KMS key for Amazon EBS is used. If you specify a KMS key,
//!   you must also set the encrypted state to true. You can specify a KMS key using any of
//!   the following: Key ID. For example, 1234abcd-12ab-34cd-56ef-1234567890ab. Key alias. For
//!   example, alias/ExampleAlias. Key ARN. For example,
//!   arn:aws:kms:us-east-1:012345678910:key/1234abcd-12ab-34cd-56ef-1234567890ab. Alias ARN.
//!   For example, arn:aws:kms:us-east-1:012345678910:alias/ExampleAlias. Amazon Web Services
//!   authenticates the KMS key asynchronously. Therefore, if you …
//! * `Name` (ImageNameRequest, len 3..128) **required** — The name of the new AMI.
//! * `SnapshotCopyCompletionDurationMinutes` (Long) — Specify a completion duration, in 15
//!   minute increments, to initiate a time-based AMI copy. The specified completion duration
//!   applies to each of the snapshots associated with the AMI. Each snapshot associated with
//!   the AMI will be completed within the specified completion duration, with copy throughput
//!   automatically adjusted for each snapshot based on its size to meet the timing target. If
//!   you do not specify a value, the AMI copy operation is completed on a best-effort basis.
//!   This parameter is not supported when copying an AMI to or from a Local Zone, or to an
//!   Outpost. For more information, see Time-based copies for Amazon EBS snapshots and
//!   EBS-backed AMIs.
//! * `SourceImageId` (String) **required** — The ID of the AMI to copy.
//! * `SourceRegion` (String) **required** — The name of the Region that contains the AMI to
//!   copy.
//! * `TagSpecifications` (TagSpecificationList) — The tags to apply to the new AMI and new
//!   snapshots. You can tag the AMI, the snapshots, or both. To tag the new AMI, the value
//!   for ResourceType must be image. To tag the new snapshots, the value for ResourceType
//!   must be snapshot. The same tag is applied to all the new snapshots. If you specify other
//!   values for ResourceType, the request fails. To tag an AMI or snapshot after it has been
//!   created, see CreateTags.
//!
//! ## Output
//!
//! * `ImageId` (String) — The ID of the new AMI.

#[allow(unused_imports)]
use super::types::*;
use crate::scaffolded::Scaffolded;
use crate::state;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CopyImageError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CopyImageError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ec2#CopyImage")]
#[derive(Debug)]
pub enum CopyImageErrorModeled {
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::copy_image::CopyImageError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CopyImageError = crate::scaffolded::Scaffolded<CopyImageErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CopyImageErrorModeled> for CopyImageError {
    fn from(modeled: CopyImageErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// Refuse a copy whose `SourceImageId` names no AMI the account can see IN THE REGION the
/// request named as the source: HTTP 400 [`crate::state::INVALID_REQUEST`], with EC2's
/// sentence for that condition — the fixed text `Source AMI ` and ` not found in region `,
/// then the two values the request supplied.
///
/// The copy is a CROSS-REGION reference: `SourceRegion` is "the name of the Region that
/// contains the AMI to copy", so what a caller has to be told is that the AMI is not visible
/// in THAT Region, which is why EC2 answers the class of a request it cannot serve and names
/// the Region it looked in rather than the AMI-id class
/// ([`crate::state::invalid_ami_id_not_found`]) the operations that resolve an image of their
/// OWN Region answer. Both values are cut to the bound every echoed request value of this
/// crate is held to ([`crate::state::echoed_resource_id`]).
///
/// The id's FORM is a different question and is answered before this one, in the quoted-id
/// sentence this crate words a malformed AMI id with
/// ([`crate::state::invalid_ami_id_malformed`]), so a value EC2 cannot read as an AMI id is
/// still told apart from an AMI that is not there.
fn source_image_not_found_in_region(image_id: &str, source_region: &str) -> CopyImageError {
    crate::state::invalid_request(format!(
        "Source AMI {} not found in region {}",
        crate::state::echoed_resource_id(image_id),
        crate::state::echoed_resource_id(source_region)
    ))
}

/// The `CopyImage` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CopyImage<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CopyImage<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CopyImage<Eng>
{
    type Input = CopyImageInput;
    type Output = CopyImageOutput;
    type Error = CopyImageError;

    const NAME: &'static str = "CopyImage";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::COPY_IMAGE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::COPY_IMAGE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use state::{
            IMAGE_STATE_PENDING, IMAGE_TAGGABLE_RESOURCE, MAX_IMAGES, MAX_KMS_KEY_ID_CHARS,
            MAX_STORED_BYTES, MAX_STORED_SNAPSHOTS, MAX_TAGS_PER_RESOURCE, SNAPSHOT_ID_PREFIX,
            tag_limit_exceeded_message,
            SNAPSHOT_STORAGE_TIER_STANDARD, SNAPSHOT_TAGGABLE_RESOURCE,
            SNAPSHOT_TRANSFER_TYPE_STANDARD, SNAPSHOT_TRANSFER_TYPE_TIME_BASED, SnapshotView,
            TRANSITION_DELAY, VOLUME_ID_PREFIX, dry_run_operation, image_name_is_well_formed,
            image_payload_bytes, invalid_ami_id_malformed, invalid_ami_id_not_found,
            invalid_ami_name_duplicate, invalid_ami_name_malformed, is_catalog_region,
            iso8601_utc, issued_image_id_is_well_formed, regions_in_partition_of, request_region,
            require_resolvable_image_with, require_service_state, resource_limit_exceeded,
            snapshot_limit_exceeded, snapshot_payload_bytes,
        };

        // "The name of the new AMI" (`Name`) is `@required` but modelled `clientOptional`, so
        // a request that left it out reaches this handler as an empty string rather than
        // being refused at the boundary. A parameter the request did not carry is EC2's
        // `MissingParameter`, the reading `RegisterImage` gives the same member.
        if input.name.is_empty() {
            return Err(state::missing_parameter(
                "The request must contain the parameter name",
            ));
        }
        // The character set an AMI name may use, read through the crate's one definition of
        // that question. Its LENGTH half is the member's own `@length` constraint, already
        // refused by the request walk.
        if !image_name_is_well_formed(&input.name) {
            return Err(invalid_ami_name_malformed());
        }
        // "The ID of the AMI to copy" (`SourceImageId`) and "the name of the Region that
        // contains the AMI to copy" (`SourceRegion`): both `@required` and modelled
        // `clientOptional` too, so an absent one arrives empty and names nothing.
        if input.source_image_id.is_empty() {
            return Err(state::missing_parameter(
                "The request must contain the parameter sourceImageId",
            ));
        }
        if input.source_region.is_empty() {
            return Err(state::missing_parameter(
                "The request must contain the parameter sourceRegion",
            ));
        }

        // `SourceRegion` is held to the Region catalog of the account's own partition, plus
        // the Region this call was signed for — which is a Region of that account whichever
        // partition it belongs to — the same reading `CopySnapshot` and `CopyFpgaImage` give
        // their own. "The copy operation must be initiated in the destination Region"
        // (`CopyImage`), so the DESTINATION is the Region this call was made in and no member
        // names one.
        let region = request_region(ctx.parts());
        let source_region = input.source_region.clone();
        let names_a_region = source_region == region
            || (is_catalog_region(&source_region)
                && regions_in_partition_of(&region).contains(&source_region.as_str()));
        if !names_a_region {
            return Err(Scaffolded::invalid_region_name(&source_region));
        }

        // "Only one of DestinationAvailabilityZone, DestinationAvailabilityZoneId, or
        // DestinationOutpostArn can be specified" (each of the three members says so): two
        // destinations name two places for one copy, which no copy can honour.
        let named_destinations = [
            input.destination_availability_zone.as_deref(),
            input.destination_availability_zone_id.as_deref(),
            input.destination_outpost_arn.as_deref(),
        ]
        .iter()
        .filter(|value| value.is_some_and(|value| !value.is_empty()))
        .count();
        if named_destinations > 1 {
            return Err(Scaffolded::invalid_parameter_combination(
                "Only one of destinationAvailabilityZone, destinationAvailabilityZoneId, \
                 or destinationOutpostArn can be specified",
            ));
        }
        // "The Amazon Resource Name (ARN) of the Outpost for the new AMI"
        // (`DestinationOutpostArn`): this emulator has no Outpost in any Region, so the
        // Outpost the request names is none of this Region's — and a regional copy is not
        // what such a request asked for.
        if let Some(outpost_arn) = input
            .destination_outpost_arn
            .as_deref()
            .filter(|arn| !arn.is_empty())
        {
            return Err(Scaffolded::invalid_parameter_value(format!(
                "Invalid value '{outpost_arn}' for destinationOutpostArn. \
                 The new AMI must be created on an Outpost of this Region, \
                 and this Region has no Outpost"
            )));
        }
        // "The Local Zone for the new AMI" / "the ID of the Local Zone for the new AMI"
        // (`DestinationAvailabilityZone`, `DestinationAvailabilityZoneId`): the new AMI is
        // placed in a LOCAL ZONE of the Region the copy was initiated in ("Region to Local
        // Zone … copies: Specify the destination using the DestinationAvailabilityZone
        // parameter"), so the value is resolved against the Local Zones that Region publishes
        // ([`crate::state::published_local_zones`]) — a standard Availability Zone, a Local
        // Zone of another Region and a value that is no zone at all each name no Local Zone
        // of this Region and are refused alike.
        let published = state::published_local_zones(&region);
        let mut destination_local_zone: Option<String> = None;
        for (member, named, zone_of) in [
            (
                "DestinationAvailabilityZone",
                input.destination_availability_zone.as_deref(),
                (|zone: &state::PublishedLocalZone| zone.zone_name.as_str())
                    as fn(&state::PublishedLocalZone) -> &str,
            ),
            (
                "DestinationAvailabilityZoneId",
                input.destination_availability_zone_id.as_deref(),
                (|zone: &state::PublishedLocalZone| zone.zone_id.as_str())
                    as fn(&state::PublishedLocalZone) -> &str,
            ),
        ] {
            if let Some(value) = named.filter(|zone| !zone.is_empty()) {
                let Some(zone) = published.iter().find(|zone| zone_of(zone) == value) else {
                    return Err(state::zone_is_not_a_local_zone(member));
                };
                destination_local_zone = Some(zone.zone_name.clone());
            }
        }

        // The model declares no `@length` on `KmsKeyId`, so the handler is the only place the
        // bound AWS KMS publishes for a key identifier can be enforced — the same bound
        // `CopySnapshot` holds its own `KmsKeyId` to.
        if input
            .kms_key_id
            .as_ref()
            .is_some_and(|key_id| key_id.chars().count() > MAX_KMS_KEY_ID_CHARS)
        {
            return Err(Scaffolded::invalid_parameter_value(format!(
                "kmsKeyId accepts at most {MAX_KMS_KEY_ID_CHARS} characters"
            )));
        }
        // "If you specify a KMS key, you must also set the encrypted state to true"
        // (`KmsKeyId`): a key only names HOW the copy's snapshots are encrypted, so naming
        // one without asking for encryption cannot be honoured — the parameter DEPENDENCY
        // EC2 answers its own code and sentence for, through the crate's one wording of that
        // class ([`crate::scaffolded::Scaffolded::invalid_parameter_dependency`]), naming the
        // pair as the model declares it.
        if input.kms_key_id.is_some() && input.encrypted != Some(true) {
            return Err(Scaffolded::invalid_parameter_dependency(
                "KmsKeyId", "Encrypted",
            ));
        }

        // "Specify a completion duration, in 15 minute increments, to initiate a time-based
        // AMI copy" (`SnapshotCopyCompletionDurationMinutes`). The member is a plain `Long`
        // with no modelled range, so a handler is the only place the published window of the
        // same time-based copy feature can be enforced.
        if let Some(duration) = input.snapshot_copy_completion_duration_minutes {
            let in_window = (COMPLETION_DURATION_INCREMENT_MINUTES
                ..=MAX_COMPLETION_DURATION_MINUTES)
                .contains(&duration);
            if !in_window || duration % COMPLETION_DURATION_INCREMENT_MINUTES != 0 {
                return Err(Scaffolded::invalid_parameter_value(format!(
                    "Invalid value '{duration}' for snapshotCopyCompletionDurationMinutes. \
                     A completion duration is specified in \
                     {COMPLETION_DURATION_INCREMENT_MINUTES} minute increments, from \
                     {COMPLETION_DURATION_INCREMENT_MINUTES} to \
                     {MAX_COMPLETION_DURATION_MINUTES} minutes"
                )));
            }
        }

        // "The tags to apply to the new AMI and new snapshots. You can tag the AMI, the
        // snapshots, or both. […] If you specify other values for ResourceType, the request
        // fails" (`TagSpecifications`): the two resource kinds this call creates, each read
        // through the crate's one reader of a create's tag specifications, which holds each
        // kind's payload to its documented bounds.
        let requested_image_tags = requested_tags(
            input.tag_specifications.as_deref(),
            IMAGE_TAGGABLE_RESOURCE,
            Self::NAME,
        )?;
        let snapshot_tags = requested_tags(
            input.tag_specifications.as_deref(),
            SNAPSHOT_TAGGABLE_RESOURCE,
            Self::NAME,
        )?;

        let state_handle = require_service_state(&*self.engine)?;
        // "Amazon EC2 records the path when the owning account creates the AMI, if the
        // account's organization has image organization path stamping enabled in that Amazon
        // Web Services Region" (`Image$OwnerOrganizationPaths`): "the copy operation must be
        // initiated in the destination Region", so the Region of THIS request is the one whose
        // feature decides whether the copy is stamped. Taken through the crate's ONE reader of
        // that stamp, which asks AWS Organizations for the path, and read BEFORE the store is
        // locked, because that hop awaits; it only READS, so a request that goes on to be
        // refused changes nothing by having asked.
        let owner_organization_paths =
            state::image_organization_path_stamp(&state_handle, ctx, &region).await;
        let mut store = state_handle.lock();
        // A move the clock already owes a record of this store fell due whether or not
        // anybody called, so those moves are applied before this call reads it.
        store.materialize_due_transitions();
        let now = ::std::time::Instant::now();
        let started_at = ::std::time::SystemTime::now();
        let account = ::engine::emulator_account_id().to_string();

        // DryRun asks whether the CALLER MAY make this request — "checks whether you have the
        // required permissions for the action, without actually making the request"
        // (`DryRun`) — a question about PERMISSION rather than about the resource, so it is
        // answered once the request's own members have been read and before the source is
        // resolved, the token is looked up or anything is written. That is where
        // `GetImageAncestry` and `CopyFpgaImage` answer the same flag, and either order
        // answers it before any write, so a probe leaves nothing behind.
        if input.dry_run == Some(true) {
            return Err(dry_run_operation());
        }

        // Idempotency: one token names the one AMI it minted, so a replay reports that AMI
        // and copies nothing. The request it repeats was already answered, so there is
        // nothing left to resolve or refuse — the same reading `CopyFpgaImage` gives its own
        // replay. A token whose AMI has since been DEREGISTERED names an image the account
        // can no longer see, and that is the answer every reader of an AMI id in this crate
        // gives for one: the image the token names, reported absent, rather than the copy
        // being made a second time under a token that already minted one.
        //
        // A call carrying that token with DIFFERENT parameters is NOT the request the token
        // was spent on — "unique, case-sensitive identifier you provide to ensure idempotency
        // of the request" (`$ClientToken`) — so it is refused
        // `IdempotentParameterMismatch` rather than answered with an image nobody asked for or
        // minting a second one under the same token. The comparison is over the whole request,
        // digested ([`crate::state::copy_image_digest`]), the way every replayed token of this
        // service is judged.
        let requested = crate::state::copy_image_digest(&input);
        let replayed = input
            .client_token
            .as_deref()
            .and_then(|token| store.image_client_tokens.get(token).cloned());
        if let Some(claim) = replayed {
            if claim.parameters != requested {
                return Err(crate::state::copy_image_idempotent_parameter_mismatch(
                    input.client_token.as_deref().unwrap_or_default(),
                ));
            }
            return store
                .images
                .get(&claim.minted)
                .map(|image| CopyImageOutput {
                    image_id: image.image_id.clone(),
                })
                .ok_or_else(|| invalid_ami_id_not_found(&claim.minted));
        }

        // The copy's source is the AMI the request names IN THE REGION it names as the
        // source — "the Region that contains the AMI to copy" (`SourceRegion`), an AMI being a
        // resource of one Region.
        //
        // An AMI id this service could have ISSUED ITSELF is resolved against the store, so the
        // Region that holds the image and the caller that can see it decide the answer: a value
        // outside the printed id form is no AMI id at all and is answered as malformed before
        // any image is looked up, in the quoted-id sentence this crate words that code with,
        // while an id of another Region's image, of a recycled one, of an image the account
        // cannot see, or one inside this account's own mint run that no AMI carries names no
        // source this copy can be made from, and is answered as a copy whose SOURCE is not
        // there, naming the Region it was looked for in ([`source_image_not_found_in_region`]).
        // A value outside the ISSUED long form is read the same way, the retired short form
        // carrying no identifier to decode at all.
        //
        // An identifier OUTSIDE the runs this account's mints cover is a different case: a mint
        // allots only its own account's ids ([`crate::state::HIGHEST_ALLOTTED_IDENTIFIER`] and
        // the AMI mint's own run), so such a value is one ANOTHER account's AMI can carry — an
        // AMI this emulator holds no record of, which the caller can see ("the images available
        // to you include public images", `DescribeImages`) — and a request naming it is SERVED
        // rather than refused, exactly as a LAUNCH from such an AMI is
        // ([`crate::state::ComAmazonawsEc2Amazonec2State::image_root_snapshot_id_for_restore`],
        // which mints that AMI's root device snapshot for a writer that has to name one).
        // Whether such an identifier decodes to an AMI Amazon EC2 itself issued is a question
        // only the issuing service can answer, so this service makes no finer a distinction
        // there: it holds no record of the image either way.
        let resolved_against_the_store = !issued_image_id_is_well_formed(&input.source_image_id)
            || !store.image_identifier_was_never_issued(&input.source_image_id);
        let source = if resolved_against_the_store {
            Some(
                require_resolvable_image_with(
                    &store,
                    &source_region,
                    &input.source_image_id,
                    invalid_ami_id_malformed,
                    |image_id| source_image_not_found_in_region(image_id, &source_region),
                )?
                .clone(),
            )
        } else {
            None
        };

        // "The name must be unique for AMIs in the Region for this account": the one reader
        // of that question, so the refusal names the AMI that already holds the name.
        if let Some(image_id) = store.image_named(&region, &input.name) {
            return Err(invalid_ami_name_duplicate(&input.name, &image_id));
        }

        // The devices the copy is made of: the source's own where the account holds that
        // image, and the root device of an AMI this emulator holds no record of otherwise —
        // minted once for that AMI and kept, so the copy restores from a device that AMI
        // really has rather than from nothing.
        let source_mappings = match source.as_ref() {
            Some(source) => source.block_device_mappings.clone().unwrap_or_default(),
            None => store.unseen_image_block_device_mappings(&input.source_image_id),
        };
        let source_is_encrypted = source_mappings
            .iter()
            .filter_map(|mapping| mapping.ebs.as_ref())
            .any(|ebs| ebs.encrypted == Some(true));
        // "You can encrypt a copy of an unencrypted snapshot, but you cannot create an
        // unencrypted copy of an encrypted snapshot" (`Encrypted`): the member may only ever
        // RAISE the copy's encryption state, so the one value it cannot carry for an
        // encrypted source is refused rather than read as "copy this unencrypted".
        if input.encrypted == Some(false) && source_is_encrypted {
            return Err(Scaffolded::invalid_parameter_value(
                "Invalid value 'false' for encrypted. \
                 You cannot create an unencrypted copy of an encrypted snapshot.",
            ));
        }
        // "The encryption outcome […] depends on the Amazon EBS encryption by default setting
        // for the destination Region, the encryption status of the source snapshot, and the
        // encryption parameters you specify in the request" (`CopySnapshot` states the rule
        // for the snapshots an AMI copy makes too) — a rule about EACH snapshot and ITS OWN
        // source, so what the request and the Region decide is only whether an UNENCRYPTED
        // device is raised to encrypted; the state of a source device that is already
        // encrypted is its own and is carried per device ([`copied_mappings`]). The setting is
        // read under the guard this copy is written under, and it is the DESTINATION Region's
        // — this call's own.
        let raise_encryption =
            input.encrypted == Some(true) || store.ebs_encryption_by_default(&region);
        // "If this parameter is not specified, your Amazon Web Services managed KMS key for
        // Amazon EBS is used" (`KmsKeyId`) — this emulator models no KMS keys, so an unnamed
        // default key is reported as no key, the way `CopySnapshot` reports it.
        let kms_key_id = input.kms_key_id.clone();

        // "Specifies whether to copy your user-defined AMI tags to the new AMI"
        // (`CopyImageTags`), merged with the tags the request asks the new AMI to carry.
        let mut image_tags = match source.as_ref() {
            Some(source) => copied_image_tags(source, &account, input.copy_image_tags),
            // An AMI this emulator holds no record of publishes no tags to copy, so there is
            // nothing for `CopyImageTags` to carry over and the copy starts from none.
            None => Vec::new(),
        };
        for tag in requested_image_tags {
            // "Tag keys must be unique per resource", so a key the request tags the copy with
            // replaces the copied value rather than being stored beside it.
            image_tags.retain(|held| held.key != tag.key);
            image_tags.push(tag);
        }
        if image_tags.len() > MAX_TAGS_PER_RESOURCE {
            return Err(Scaffolded::tag_limit_exceeded(tag_limit_exceeded_message()));
        }

        // Every Amazon EBS device of the copy restores from a snapshot of its own. The ids
        // are minted below, once the ceilings have admitted the write; the placeholder here
        // has exactly the width a minted id has — every id of this store is its prefix and 17
        // hexadecimal digits (`next_id`) — so the record the ceilings are asked about is the
        // one the insert charges for.
        let placeholder_snapshot_id = format!("{SNAPSHOT_ID_PREFIX}-{:017x}", 0);
        let mut mappings = copied_mappings(
            &source_mappings,
            &placeholder_snapshot_id,
            raise_encryption,
            kms_key_id.as_deref(),
        );
        let snapshots_to_copy = mappings
            .iter()
            .filter(|mapping| {
                mapping
                    .ebs
                    .as_ref()
                    .is_some_and(|ebs| ebs.snapshot_id.is_some())
            })
            .count();

        // The facts of the image's CONTENTS the copy is computed from, read once off the
        // source record — or off the crate's default EBS-backed Linux image for an AMI this
        // emulator holds no record of ([`source_content_facts`]).
        let content = source_content_facts(source.as_ref());
        let mut spec = state::ImageSpec {
            name: input.name.clone(),
            // "A description for the new AMI" (`Description`): the copy's own, which the
            // request supplies — the source's description is not carried over.
            description: input.description.clone().unwrap_or_default(),
            // Everything below is a fact of the image's CONTENTS, so the copy reports exactly
            // what the source reports for it, read off the stored source record rather than
            // restated here. A member the source carries nothing for is carried as nothing.
            architecture: content.architecture,
            platform: content.platform,
            platform_details: content.platform_details,
            usage_operation: content.usage_operation,
            boot_mode: content.boot_mode,
            imds_support: content.imds_support,
            root_device_name: content.root_device_name,
            root_device_type: content.root_device_type,
            virtualization_type: content.virtualization_type,
            sriov_net_support: content.sriov_net_support,
            ena_support: content.ena_support,
            tpm_support: content.tpm_support,
            kernel_id: content.kernel_id,
            ramdisk_id: content.ramdisk_id,
            // "Any product codes associated with the AMI" (`Image$ProductCodes`) are codes of
            // the image being copied, so the copy carries the source's.
            product_codes: content.product_codes,
            // "Indicates whether the image is eligible for Amazon Web Services Free Tier"
            // (`Image$FreeTierEligible`) is derived from those codes where the record is
            // stored, so the copy reports the eligibility its own billing gives it — which,
            // the codes being the source's, is the source's answer.
            // "Base64 representation of the non-volatile UEFI variable store"
            // (`ImageAttribute$UefiData`) is part of what the copy holds, so the variable
            // store the source was registered with goes with it.
            uefi_data: store.image_uefi_data.get(&input.source_image_id).cloned(),
            // "Initiates an AMI copy operation" (`CopyImage`): the copy is still being
            // assembled when this call answers, so the image is stored `pending` and the
            // clock owes it its `available` move.
            state: IMAGE_STATE_PENDING.to_string(),
            // "The copy operation must be initiated in the destination Region" (`CopyImage`):
            // the copy belongs to the account that asked for it, is private until something
            // shares it, and carries no owner alias — an alias names an Amazon-published
            // image, which a copy of one is not.
            public: false,
            owner_id: account.clone(),
            owner_alias: None,
            creation_date: iso8601_utc(started_at),
            // "The date and time to deprecate the AMI" (`Image$DeprecationTime`) is set on an
            // AMI by `EnableImageDeprecation`, so a newly copied one carries none.
            deprecation_time: None,
            // "The name of the public Systems Manager parameter that resolves to this AMI"
            // (`Image$PublicSsmParameterName`): nothing publishes a parameter for a copy.
            public_ssm_parameter_name: None,
            tags: image_tags,
            block_device_mappings: Some(mappings.clone()),
            // The lineage rule: the image this copy was made from, and the Region the request
            // named as holding it.
            source_image_id: Some(input.source_image_id.clone()),
            source_image_region: Some(source_region.clone()),
            // "as it was when the AMI was created" (`Image$OwnerOrganizationPaths`): the stamp
            // read above, which the copy records as an AMI created now rather than taking the
            // source's — "Amazon EC2 doesn't add it to AMIs that already exist", and a copy is
            // a new AMI of the copying account.
            owner_organization_paths,
            // "The copy operation must be initiated in the destination Region" (`CopyImage`):
            // the new AMI is a resource of THIS Region, and the source stays a resource of the
            // Region `SourceRegion` names, so the two ids resolve one Region each.
            region: Some(region.clone()),
            // "Watermarks are inherited by derivative images created with CopyImage"
            // (`AttachImageWatermark`), and every member of one names the AMI the watermark
            // was ORIGINALLY attached to — "the ID of the AMI to which the watermark was
            // originally attached" (`ImageWatermark$SourceImageId`), its Region and its
            // creation time — so the source's rows are carried across UNCHANGED rather than
            // re-derived for the copy: the provenance a watermark records is of the image the
            // chain started at. The copy's list is then its own, so detaching the watermark
            // from the source afterwards leaves the copy carrying it ("removing a watermark
            // from an image does not affect derivative images that already carry the
            // watermark", `DetachImageWatermark`). An AMI this emulator holds no record of
            // publishes none to inherit.
            image_watermarks: source
                .as_ref()
                .and_then(|source| source.image_watermarks.clone())
                .unwrap_or_default(),
            ..state::ImageSpec::default()
        };

        // The ceilings are asked BEFORE anything is minted, so a copy this emulator cannot
        // hold whole is refused rather than half-written: a count of images, a count of
        // snapshots, and the caller-chosen bytes both records hold, counted by the ONE
        // definition of each charge.
        if !store.has_image_capacity() {
            return Err(resource_limit_exceeded(format!(
                "This emulator holds {MAX_IMAGES} images, which is as many as it stores"
            )));
        }
        if !store.has_snapshot_capacity(snapshots_to_copy) {
            return Err(snapshot_limit_exceeded(format!(
                "This emulator holds {} of at most {MAX_STORED_SNAPSHOTS} EBS snapshots, \
                 so it cannot store {snapshots_to_copy} more",
                store.snapshots.len()
            )));
        }
        // The caller-chosen bytes this copy retains, counted by the ONE definition of each
        // charge: the image record, the snapshots it is backed by, and the `ClientToken` the
        // token map keeps for it.
        let token_bytes = input.client_token.as_deref().map_or(0, str::len);
        let payload_bytes = image_payload_bytes(&spec)
            .saturating_add(
                snapshot_payload_bytes(&snapshot_tags, None).saturating_mul(snapshots_to_copy),
            )
            .saturating_add(token_bytes);
        if store.would_exceed_stored_bytes(payload_bytes) {
            return Err(resource_limit_exceeded(format!(
                "This emulator holds {} of at most {MAX_STORED_BYTES} bytes of \
                 caller-supplied data, so it cannot store {payload_bytes} more",
                store.stored_bytes()
            )));
        }

        // The snapshots the copy's devices restore from, each a snapshot of this account in
        // its own right: stored beside the ones `CopySnapshot` makes, so `DescribeSnapshots`
        // reports them, and moved from `pending` to `completed` by the clock rather than by a
        // caller.
        for mapping in mappings.iter_mut() {
            let Some(ebs) = mapping.ebs.as_mut() else {
                continue;
            };
            if ebs.snapshot_id.is_none() {
                continue;
            }
            // "Snapshot copies have an arbitrary source volume ID. Do not use this volume ID
            // for any purpose" (`CopySnapshot`): the copy reports a source volume of its own,
            // minted out of the store's counter, so nothing reads it as a second snapshot of
            // the volume the source was taken of.
            let arbitrary_volume_id = store.next_id(VOLUME_ID_PREFIX);
            let snapshot_id = store.insert_snapshot(
                &region,
                SnapshotView {
                    // "A description for the EBS snapshot" is the caller's own words, and
                    // `CopyImage` models a description for the AMI only, so the snapshots it
                    // makes carry none.
                    description: None,
                    // "The same tag is applied to all the new snapshots"
                    // (`TagSpecifications`).
                    tags: Some(snapshot_tags.clone()),
                    encrypted: Some(ebs.encrypted.unwrap_or(false)),
                    kms_key_id: ebs.kms_key_id.clone(),
                    // The copy holds the source device's data, so its volume size is that
                    // device's.
                    volume_size: ebs.volume_size,
                    volume_id: Some(arbitrary_volume_id),
                    owner_id: Some(account.clone()),
                    storage_tier: Some(SNAPSHOT_STORAGE_TIER_STANDARD.to_string()),
                    // "Only for snapshot copies. Indicates whether the snapshot copy was
                    // created with a standard or time-based snapshot copy operation"
                    // (`Snapshot$TransferType`), which is exactly whether this request asked
                    // for a completion duration.
                    transfer_type: Some(
                        if input.snapshot_copy_completion_duration_minutes.is_some() {
                            SNAPSHOT_TRANSFER_TYPE_TIME_BASED
                        } else {
                            SNAPSHOT_TRANSFER_TYPE_STANDARD
                        }
                        .to_string(),
                    ),
                    // "The completion duration requested for the time-based snapshot copy
                    // operation" (`Snapshot$CompletionDurationMinutes`): "the specified
                    // completion duration applies to each of the snapshots associated with
                    // the AMI".
                    completion_duration_minutes: input
                        .snapshot_copy_completion_duration_minutes
                        .and_then(|duration| i32::try_from(duration).ok()),
                    // The members a regional copy carries nothing for, as `CopySnapshot`
                    // reads them: no owner alias, no Outpost, no restore
                    // expiry, no state message and no data encryption key, with the full size
                    // and the age-derived members left to the store.
                    owner_alias: None,
                    outpost_arn: None,
                    // "The Availability Zone or Local Zone of the snapshot" (`$AvailabilityZone`):
                    // a copy placed in a Local Zone of this Region is backed by snapshots IN
                    // that zone, which is the one observable difference between such a copy and
                    // a regional one; a regional copy carries no zone at all.
                    availability_zone: destination_local_zone.clone(),
                    restore_expiry_time: None,
                    sse_type: None,
                    state_message: None,
                    data_encryption_key_id: None,
                    full_snapshot_size_in_bytes: None,
                    snapshot_id: None,
                    start_time: None,
                    state: None,
                    progress: None,
                    completion_time: None,
                    // "The additional KMS keys that are associated with the snapshot"
                    // (`Snapshot$AssociatedKmsKeys`): additional keys are attached by
                    // `AssociateKmsKeyId`, so a snapshot carries none when it is created.
                    associated_kms_keys: None,
                },
                started_at,
            );
            // The snapshot an image copy makes is a snapshot of this account in its own
            // right, holding the blocks of the SOURCE image's own snapshot — which `ebs`
            // still names until this copy's id replaces it below — so its content is
            // registered with the EBS direct APIs
            // ([`crate::state::register_control_plane_snapshot`]). A direct-API store with no
            // room for the content leaves that snapshot without it, which is this emulator's
            // storage ceiling rather than anything the request got wrong.
            if let Some(source_snapshot_id) = ebs.snapshot_id.clone() {
                let _ = crate::state::register_control_plane_snapshot(
                    &*self.engine,
                    &store,
                    &snapshot_id,
                    crate::state::SnapshotContent::OfSnapshot(&source_snapshot_id),
                );
            }
            ebs.snapshot_id = Some(snapshot_id);
        }

        spec.block_device_mappings = Some(mappings);
        let image_id = store.insert_image(spec);

        // When the copy finishes: the image is backed by the snapshots minted above, so it
        // becomes `available` once THEY have completed — one span of the store's own
        // clock-owed delay per level, the snapshots' own and then the image's. A copy that
        // restores no snapshot at all (an instance store-backed AMI) owes only its own.
        let snapshots_complete_at = if snapshots_to_copy == 0 {
            now
        } else {
            now + TRANSITION_DELAY
        };
        store
            .image_available_at
            .insert(image_id.clone(), snapshots_complete_at + TRANSITION_DELAY);
        if let Some(token) = input.client_token.clone() {
            // The token's own bytes are charged where it is stored, so the map cannot hold
            // caller-chosen bytes the store's budget never counted.
            store.add_stored_bytes(token_bytes);
            store.image_client_tokens.insert(
                token,
                crate::state::ImageClaim {
                    minted: image_id.clone(),
                    parameters: requested,
                },
            );
        }

        // Read the answer back OUT of the store, so the caller is told the id a later
        // `DescribeImages` will report rather than one held only in this stack frame.
        store
            .images
            .get(&image_id)
            .map(|image| CopyImageOutput {
                image_id: image.image_id.clone(),
            })
            .ok_or_else(|| {
                Scaffolded::internal_error(format!(
                    "the newly copied image '{image_id}' could not be read back"
                ))
            })
    }
}

/// The increment a time-based copy's completion duration is specified in: "specify a
/// completion duration, in 15 minute increments, to initiate a time-based AMI copy"
/// (`CopyImageRequest$SnapshotCopyCompletionDurationMinutes`).
///
/// It lives in this file rather than in `crate::state` because this is the only operation of
/// this crate that reads THIS member; `CopySnapshot` keeps the same increment for its own
/// `CompletionDurationMinutes`, whose modelled `@range` also publishes the window below.
const COMPLETION_DURATION_INCREMENT_MINUTES: i64 = 15;

/// The longest completion duration a time-based copy may ask for, in minutes: the upper
/// bound of the modelled `@range` on `CopySnapshotRequest$CompletionDurationMinutes`, which
/// is the same time-based copy feature applied to one snapshot — this member is a plain
/// `Long` and carries no range of its own.
const MAX_COMPLETION_DURATION_MINUTES: i64 = 2_880;

/// The tag prefix that marks a tag shared with the accounts an AMI is shared with: "for
/// public and shared AMIs, user-defined tags that are attached by other Amazon Web Services
/// accounts [are not copied], except tags with the `ec2:SharedTag/` prefix"
/// (`CopyImageRequest$CopyImageTags`).
const SHARED_TAG_PREFIX: &str = "ec2:SharedTag/";

/// The tags the request asks this copy to put on the resource kind `resource_type`, read
/// through the crate's one reader of the tag specifications of an operation that creates both
/// an AMI and its backing snapshots ([`crate::state::tags_for_image_or_snapshot`]) — "you can
/// tag the AMI, the snapshots, or both … if you specify other values for `ResourceType`, the
/// request fails" (`CopyImageRequest$TagSpecifications`), the rule `CreateImage` reads the
/// same way.
fn requested_tags(
    specifications: Option<&[TagSpecification]>,
    resource_type: &str,
    operation: &str,
) -> Result<Vec<Tag>, CopyImageError> {
    state::tags_for_image_or_snapshot(specifications, resource_type, operation)
}

/// The facts of the image's CONTENTS a copy is computed from.
///
/// The stored source record's own wherever the account holds that image: a copy "initiates an
/// AMI copy operation" of what the source holds, so the architecture, the platform and its
/// billing strings, the boot mode, the IMDS and NitroTPM support, the root device and how it
/// is backed, the virtualization, the enhanced networking, the kernel, the RAM disk and the
/// product codes are read off it and a member it carries nothing for is carried as nothing.
///
/// For an AMI this emulator holds NO RECORD of — one of another account the caller can see,
/// which a request naming it is served from rather than refused — those facts are the ones
/// the crate's default EBS-backed Linux image publishes ([`crate::state::ImageSpec::default`],
/// the row every published catalog image starts from), which is the same fallback a LAUNCH
/// from such an AMI reads for the root device it cannot look up, rather than a set of facts
/// invented here: the two cannot then disagree about what an unseen AMI holds.
fn source_content_facts(source: Option<&Image>) -> state::ImageSpec {
    let Some(source) = source else {
        return state::ImageSpec::default();
    };
    state::ImageSpec {
        architecture: source.architecture.clone().unwrap_or_default(),
        platform: source.platform.clone(),
        platform_details: source.platform_details.clone().unwrap_or_default(),
        usage_operation: source.usage_operation.clone().unwrap_or_default(),
        boot_mode: source.boot_mode.clone(),
        imds_support: source.imds_support.clone(),
        root_device_name: source.root_device_name.clone().unwrap_or_default(),
        root_device_type: source.root_device_type.clone().unwrap_or_default(),
        virtualization_type: source.virtualization_type.clone().unwrap_or_default(),
        sriov_net_support: source.sriov_net_support.clone(),
        ena_support: source.ena_support,
        tpm_support: source.tpm_support.clone(),
        kernel_id: source.kernel_id.clone(),
        ramdisk_id: source.ramdisk_id.clone(),
        product_codes: source.product_codes.clone().unwrap_or_default(),
        ..state::ImageSpec::default()
    }
}

/// The tags of `source` this copy carries over, for a request that asked for them.
///
/// "Specifies whether to copy your user-defined AMI tags to the new AMI. The following tags
/// are not […] copied: system tags (prefixed with `aws:`). For public and shared AMIs,
/// user-defined tags that are attached by other Amazon Web Services accounts, except tags
/// with the `ec2:SharedTag/` prefix. […] Default: your user-defined AMI tags are not copied"
/// (`CopyImageRequest$CopyImageTags`).
///
/// So: nothing at all unless the request asked; never a tag of the reserved namespace; and of
/// an image this account does not OWN, only the shared-tag ones — this store records no
/// per-tag attaching account, and the tags of another account's image are that account's
/// rather than "your user-defined AMI tags".
fn copied_image_tags(source: &Image, account: &str, copy_image_tags: Option<bool>) -> Vec<Tag> {
    if copy_image_tags != Some(true) {
        return Vec::new();
    }
    let owned_by_caller = source.owner_id.as_deref() == Some(account);
    source
        .tags
        .iter()
        .flatten()
        .filter(|tag| {
            let key = tag.key.as_deref().unwrap_or_default();
            !key.starts_with(state::RESERVED_TAG_PREFIX)
                && (owned_by_caller || key.starts_with(SHARED_TAG_PREFIX))
        })
        .cloned()
        .collect()
}

/// The copy's block device mappings: the SOURCE's, with each Amazon EBS device restored from
/// a snapshot of this copy's own and carrying the encryption state that device has.
///
/// "Initiates an AMI copy operation" — the copy holds the source's data, so it describes the
/// same devices, and every other member of a mapping (the device name, the virtual name, the
/// size, the type, the IOPS, the throughput and whether the volume is deleted on instance
/// termination) is the source's. What a copy does NOT share is the snapshots: each device of
/// the copy restores from `snapshot_id`, a snapshot of this account that the copy makes.
///
/// Their ENCRYPTION is settled DEVICE BY DEVICE: "you can encrypt a copy of an unencrypted
/// snapshot, but you cannot create an unencrypted copy of an encrypted snapshot"
/// (`Encrypted`), so `raise_encryption` — what the request asked for, or what the destination
/// Region encrypts every new volume with — can only raise a device the source holds
/// unencrypted, and a device the source holds encrypted stays encrypted whatever the request
/// said. An AMI whose devices differ in that state therefore copies to one whose devices
/// differ the same way, rather than to one flattened onto the state of its most-encrypted
/// device. The KEY follows the same reading: the one the request named, and otherwise the key
/// THAT device is already protected under, because "the ARN of the KMS key that was used to
/// protect the volume encryption key for the parent volume" is a fact of each snapshot rather
/// than of the AMI; a device that is not encrypted at all is protected by no key.
///
/// A device the source restores from no snapshot (an ephemeral device, or one a mapping
/// omits) restores from none here either.
fn copied_mappings(
    source_mappings: &[BlockDeviceMapping],
    snapshot_id: &str,
    raise_encryption: bool,
    kms_key_id: Option<&str>,
) -> Vec<BlockDeviceMapping> {
    source_mappings
        .iter()
        .map(|mapping| {
            let mut copied = mapping.clone();
            if let Some(ebs) = copied.ebs.as_mut() {
                if ebs.snapshot_id.is_some() {
                    ebs.snapshot_id = Some(snapshot_id.to_string());
                    let encrypted = raise_encryption || ebs.encrypted == Some(true);
                    ebs.kms_key_id = kms_key_id
                        .map(str::to_string)
                        .or_else(|| ebs.kms_key_id.clone())
                        .filter(|_| encrypted);
                    ebs.encrypted = Some(encrypted);
                }
            }
            copied
        })
        .collect()
}
