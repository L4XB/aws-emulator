// SPDX-License-Identifier: CC0-1.0

//! The WorkSpace IMAGE store: the images an account can see, and the order
//! `DescribeWorkspaceImages` paginates over.
//!
//! An image is a resource of its own, separate from the bundle that is built from
//! one: a bundle carries an `ImageId`, but the image that id names is a record
//! here. The store holds every image VISIBLE to this account — the ones it owns
//! and the ones another account has shared with it — because that is exactly the
//! set `DescribeWorkspaceImages` reports ("all images in the account are
//! described") and the set its `ImageType` filter (`OWNED` / `SHARED`) splits.
//!
//! The store starts EMPTY, as a new AWS account's does: the Amazon-provided
//! bundle catalog names the images its bundles are built from, but those are
//! AWS's own and are not images OF the account, so seeding them here would have
//! `DescribeWorkspaceImages` report images nobody created.
//!
//! Its writer is [`ComAmazonawsWorkspacesWorkspacesserviceState::create_image`],
//! which is what `CreateWorkspaceImage` mints an image through. That operation is
//! still a scaffold stub, so this service's own tests are its only caller today —
//! the same arrangement as the bundle store's
//! [`ComAmazonawsWorkspacesWorkspacesserviceState::create_bundle`].

use super::*;

/// The most images one account's store holds.
///
/// AWS publishes a per-account image quota (and raises it on request), so the
/// exact number is not a published constant; this is the same bound the bundle
/// store uses ([`MAX_STORED_BUNDLES`]), which keeps one account's state bounded
/// without refusing any plausible test or fixture.
pub const MAX_STORED_IMAGES: usize = 500;

/// The `ImageType` value for an image this account owns. One of the model's
/// `ImageType` enum values (`IMAGE_TYPE_VALUES` in `ops::types`).
pub const IMAGE_TYPE_OWNED: &str = "OWNED";
/// The `ImageType` value for an image another account has shared with this one.
/// See [`IMAGE_TYPE_OWNED`].
pub const IMAGE_TYPE_SHARED: &str = "SHARED";

/// The `WorkspaceImageRequiredTenancy` of an image in an account WITHOUT Bring
/// Your Own License enabled.
///
/// From the model's `WorkspaceImage$RequiredTenancy` doc: "Specifies whether the
/// image is running on dedicated hardware. When Bring Your Own License (BYOL) is
/// enabled, this value is set to DEDICATED" — so the tenancy an image requires is
/// a function of the account's BYOL configuration, which this service already
/// holds ([`AccountByolConfig`]).
pub const IMAGE_TENANCY_DEFAULT: &str = "DEFAULT";
/// The `WorkspaceImageRequiredTenancy` of an image in a BYOL-enabled account. See
/// [`IMAGE_TENANCY_DEFAULT`].
pub const IMAGE_TENANCY_DEDICATED: &str = "DEDICATED";

/// The page size `DescribeWorkspaceImages` uses when the request names no
/// `MaxResults`.
///
/// The model caps `DescribeWorkspaceImagesRequest$MaxResults` at 25 (`range
/// 1..25`), so a request without one cannot be served a larger page either — the
/// same reasoning as [`DEFAULT_DESCRIBE_PAGE_SIZE`], which this is.
pub const DESCRIBE_IMAGE_PAGE_SIZE: usize = DEFAULT_DESCRIBE_PAGE_SIZE;

/// The availability status of a stored image.
///
/// Every variant renders to a value of the model's `WorkspaceImageState` enum
/// (`WORKSPACE_IMAGE_STATE_VALUES` in `ops::types`). `ERROR` is absent: nothing in
/// this emulator makes an image fail to build, so no stored image can be in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceImageLifecycleState {
    /// The image is still being built.
    Pending,
    /// The image can be used to create a WorkSpace.
    Available,
}

impl WorkspaceImageLifecycleState {
    /// The `WorkspaceImageState` value this state serializes as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Available => "AVAILABLE",
        }
    }
}

/// One persisted WorkSpace image.
#[derive(Debug, Clone)]
pub struct WorkspaceImageRecord {
    /// Creation sequence number: the stable order [`ComAmazonawsWorkspacesWorkspacesserviceState::ordered_images`]
    /// reports and pagination resumes after.
    pub seq: u64,
    pub image_id: String,
    pub name: String,
    pub description: String,
    /// One of the model's `OperatingSystemType` values
    /// (`OPERATING_SYSTEM_TYPE_VALUES` in `ops::types`).
    pub operating_system_type: String,
    pub state: WorkspaceImageLifecycleState,
    /// One of the model's `WorkspaceImageRequiredTenancy` values; see
    /// [`IMAGE_TENANCY_DEFAULT`].
    pub required_tenancy: &'static str,
    /// The account that owns the image. This account for an image it created, and
    /// another account for one that account shared with it — which is what
    /// [`IMAGE_TYPE_SHARED`] selects.
    pub owner_account_id: String,
    pub created: SystemTime,
    /// The transition to [`WorkspaceImageLifecycleState::Available`] the clock
    /// owes, and the instant it is due.
    pending: Option<(WorkspaceImageLifecycleState, Instant)>,
}

impl WorkspaceImageRecord {
    /// Apply the owed transition if `now` has reached its due instant.
    fn settle(&mut self, now: Instant) {
        let Some((settled, due)) = self.pending else {
            return;
        };
        if now < due {
            return;
        }
        self.state = settled;
        self.pending = None;
    }

    /// Is this image owned by `account_id`?
    pub fn is_owned_by(&self, account_id: &str) -> bool {
        self.owner_account_id == account_id
    }

    /// This record as the modelled `WorkspaceImage` structure.
    ///
    /// `ErrorCode`, `ErrorMessage` and `ErrorDetails` stay absent because no
    /// stored image is in the `ERROR` state (see
    /// [`WorkspaceImageLifecycleState`]), and `Updates` stays absent because
    /// nothing in this emulator publishes an update for an image —
    /// `CreateUpdatedWorkspaceImage`, which is what an available update leads to,
    /// is a separate scaffold stub. Each is a member there is no state to report
    /// from rather than one this store chooses to hide.
    pub fn to_workspace_image(&self) -> WorkspaceImage {
        WorkspaceImage {
            image_id: Some(self.image_id.clone()),
            name: Some(self.name.clone()),
            description: Some(self.description.clone()),
            operating_system: Some(OperatingSystem {
                r#type: Some(self.operating_system_type.clone()),
            }),
            state: Some(self.state.as_wire().to_string()),
            required_tenancy: Some(self.required_tenancy.to_string()),
            error_code: None,
            error_message: None,
            created: Some(::aws_smithy_types::DateTime::from(self.created)),
            owner_account_id: Some(self.owner_account_id.clone()),
            updates: None,
            error_details: None,
        }
    }
}

/// What an image is created from: the members `CreateWorkspaceImage` takes that
/// this store holds, plus the account the image belongs to.
#[derive(Debug, Clone)]
pub struct NewImage {
    pub name: String,
    pub description: String,
    /// One of the model's `OperatingSystemType` values — the operating system of
    /// the WorkSpace the image is created from.
    pub operating_system_type: String,
    /// The account that owns the image, or `None` for this account. An image
    /// another account owns is one that account shared with this one.
    pub owner_account_id: Option<String>,
}

impl ComAmazonawsWorkspacesWorkspacesserviceState {
    /// Every stored image in creation order.
    pub fn ordered_images(&self) -> Vec<&WorkspaceImageRecord> {
        self.images.values().collect()
    }

    /// The stored image `image_id` names, if any.
    pub fn image(&self, image_id: &str) -> Option<&WorkspaceImageRecord> {
        self.image_ids
            .get(image_id)
            .and_then(|seq| self.images.get(seq))
    }

    /// How many images are stored.
    pub fn image_count(&self) -> usize {
        self.images.len()
    }

    /// Create one image, or report why it could not be created.
    ///
    /// The writer side of the image store: `CreateWorkspaceImage` is the operation
    /// that mints one (it is still a scaffold stub, so this service's own test
    /// suite is its only caller today). The returned record is a snapshot of what
    /// was persisted.
    ///
    /// An image starts [`WorkspaceImageLifecycleState::Pending`] and the clock
    /// owes it [`WorkspaceImageLifecycleState::Available`]: building an image from
    /// a WorkSpace is asynchronous, so a caller that describes it straight after
    /// the create still sees it being built. The span is [`TRANSITION_DELAY`],
    /// this service's one CHOSEN transition span, not a duration AWS documents.
    ///
    /// The tenancy the image requires is not a request member: it follows the
    /// account's BYOL configuration (see [`IMAGE_TENANCY_DEFAULT`]), so an image
    /// created while BYOL is on requires dedicated hardware.
    pub fn create_image(&mut self, request: &NewImage) -> Result<WorkspaceImageRecord, ItemFailure> {
        let owner = request
            .owner_account_id
            .clone()
            .unwrap_or_else(|| ::engine::emulator_account_id().to_string());
        if let Some(existing) = self
            .images
            .values()
            .find(|record| record.owner_account_id == owner && record.name == request.name)
        {
            return Err((
                MODELED_ERROR_ALREADY_EXISTS,
                format!(
                    "Image {} already exists with the name {}.",
                    existing.image_id, existing.name
                ),
            ));
        }
        if self.images.len() >= MAX_STORED_IMAGES {
            return Err((
                MODELED_ERROR_LIMIT_EXCEEDED,
                format!(
                    "Your resource limits have been exceeded: at most {MAX_STORED_IMAGES} images can exist."
                ),
            ));
        }

        let seq = self.next_image_seq();
        let record = WorkspaceImageRecord {
            seq,
            // `WorkspaceImageId` is `^wsi-[0-9a-z]{9,63}$`, so the minted id
            // carries nine lower-case hex digits of the creation sequence.
            image_id: format!("wsi-{seq:09x}"),
            name: request.name.clone(),
            description: request.description.clone(),
            operating_system_type: request.operating_system_type.clone(),
            state: WorkspaceImageLifecycleState::Pending,
            required_tenancy: if self.byol().is_enabled() {
                IMAGE_TENANCY_DEDICATED
            } else {
                IMAGE_TENANCY_DEFAULT
            },
            owner_account_id: owner,
            created: SystemTime::now(),
            pending: Some((
                WorkspaceImageLifecycleState::Available,
                Instant::now() + TRANSITION_DELAY,
            )),
        };
        self.image_ids.insert(record.image_id.clone(), seq);
        self.images.insert(seq, record.clone());
        Ok(record)
    }

    /// Materialise every image transition the clock owes at `now`. Called by
    /// [`ComAmazonawsWorkspacesWorkspacesserviceState::settle_at`], so a reporting
    /// operation reports the state an image was owed whether or not anybody
    /// called.
    pub(super) fn settle_images_at(&mut self, now: Instant) {
        for record in self.images.values_mut() {
            record.settle(now);
        }
    }

    /// The next image sequence number. Strictly increasing and never reset, as
    /// [`ComAmazonawsWorkspacesWorkspacesserviceState::create_bundle`]'s is for
    /// bundles, so no minted `ImageId` repeats within one run.
    fn next_image_seq(&mut self) -> u64 {
        self.next_image_seq += 1;
        self.next_image_seq
    }
}
