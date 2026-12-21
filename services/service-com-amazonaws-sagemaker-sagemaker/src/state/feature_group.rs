// SPDX-License-Identifier: CC0-1.0

//! The FEATURE STORE control-plane slice of this service's state: the feature group
//! `CreateFeatureGroup` writes, `DescribeFeatureGroup` replays and
//! `DeleteFeatureGroup` releases, with its quota, its statuses, the clock spans it
//! moves on and the sentences its refusals are worded with.
//!
//! Moved out of [`super`] unchanged, so the parent module stays inside the project's
//! file-length limit. Every name is re-exported from [`super`], so a handler keeps
//! naming `crate::state::…`.

use super::*;

/// How long after `CreateFeatureGroup` the clock owes the `Creating` -> `Created`
/// transition.
///
/// Same contract as [`ENDPOINT_IN_SERVICE_AFTER`]: a caller that describes the feature
/// group straight after creating it still observes `Creating`, and one that polls (as
/// `aws sagemaker wait` and the Feature Store SDK's own wait loop do) observes
/// `Created`. The model's doc puts the real service at "approximately 10-15 minutes to
/// provision an OnlineStore FeatureGroup with the InMemory StorageType", so the span is
/// compressed, never zero.
pub const FEATURE_GROUP_CREATED_AFTER: Duration = Duration::from_millis(300);

/// How long after `DeleteFeatureGroup` the clock owes the `Deleting` -> gone transition
/// of a feature group.
///
/// The same compressed, never-zero span as [`FEATURE_GROUP_CREATED_AFTER`]: a caller
/// that describes the group straight after asking for its deletion still observes
/// `Deleting`, and one that polls observes the group gone. The model's doc puts the real
/// service at "approximately 10-15 minutes to delete an OnlineStore FeatureGroup with the
/// InMemory StorageType", so the span is compressed, never zero.
pub const FEATURE_GROUP_RELEASED_AFTER: Duration = FEATURE_GROUP_CREATED_AFTER;

/// How long after an `UpdateFeatureGroup` the clock owes the update's
/// `InProgress` -> `Successful` outcome, i.e. when `LastUpdateStatus` reaches its terminal
/// value.
///
/// "Updating a feature group is an asynchronous operation. When you get an HTTP 200
/// response, you've made a valid request. It takes some time after you've made a valid
/// request for Feature Store to update the feature group" (`UpdateFeatureGroup$FeatureAdditions`):
/// the outcome is owed by the clock rather than reported by the call, so a caller that
/// describes the group straight after updating it still observes `InProgress` and one that
/// polls observes the terminal value. The same compressed, never-zero span as
/// [`FEATURE_GROUP_CREATED_AFTER`]: AWS documents no duration for an update at all ("it
/// takes some time"), so the span is this emulator's own compression of it, chosen to match
/// the one every other feature-group transition here runs on rather than to claim a figure
/// the service publishes.
pub const FEATURE_GROUP_UPDATED_AFTER: Duration = FEATURE_GROUP_CREATED_AFTER;

/// `LastUpdateStatusValue`'s members a feature group's last update moves through
/// (`smithy_query(query="shape",shape="LastUpdateStatusValue")` also declares `Failed`,
/// which this slice does not reach: every update this emulator cannot apply is refused
/// SYNCHRONOUSLY, so no accepted update fails later). Named once here so no handler
/// compares a bare string literal.
pub const LAST_UPDATE_STATUS_IN_PROGRESS: &str = "InProgress";
/// See [`LAST_UPDATE_STATUS_IN_PROGRESS`].
pub const LAST_UPDATE_STATUS_SUCCESSFUL: &str = "Successful";

/// See [`MODEL_QUOTA`]. `CreateFeatureGroup`'s doc points at the published quota
/// ("Check Amazon Web Services service quotas to see the FeatureGroups quota for your
/// Amazon Web Services account"), which is per-account and adjustable, so this is the
/// emulator's own bound rather than a claim about any account's limit.
pub const FEATURE_GROUP_QUOTA: usize = 1_000;

/// `FeatureGroupStatus`'s members this emulator moves a feature group through (the
/// modelled enum also carries `DeleteFailed`, which this slice does not reach: nothing here
/// fails a group's DELETION). Named once here so no handler compares
/// a bare string literal. Deliberately separate from [`STATUS_CREATING`] even though the
/// two spell the same value today: they are members of two different modelled enums, and
/// either may be re-spelled without the other.
pub const FEATURE_GROUP_STATUS_CREATING: &str = "Creating";
/// See [`FEATURE_GROUP_STATUS_CREATING`].
pub const FEATURE_GROUP_STATUS_CREATED: &str = "Created";
/// See [`FEATURE_GROUP_STATUS_CREATING`]. What a group whose offline store could not be set
/// up settles in: "The `FeatureGroup` could not be created in the `OfflineStore`"
/// ([`FeatureGroup::failure_reason`]).
pub const FEATURE_GROUP_STATUS_CREATE_FAILED: &str = "CreateFailed";
/// See [`FEATURE_GROUP_STATUS_CREATING`]. What a group reports from the
/// `DeleteFeatureGroup` that asked for its deletion until the clock completes it.
pub const FEATURE_GROUP_STATUS_DELETING: &str = "Deleting";

/// The `OfflineStoreStatusValue` an offline store reports while the replication it
/// describes is being made: "An `OfflineStore` status."
pub const OFFLINE_STORE_STATUS_ACTIVE: &str = "Active";

/// The `OfflineStoreStatusValue` an offline store reports while the replication CANNOT be
/// made: the role it runs under may not write the objects at the group's offline location,
/// so nothing a client ingests is retained there ([`offline_store_status`]).
pub const OFFLINE_STORE_STATUS_BLOCKED: &str = "Blocked";

/// The status of a feature group's offline store, as every report of that group carries it:
/// `None` for a group created with no `OfflineStoreConfig` (there is no replication to
/// report on), `Blocked` with a `BlockedReason` while the role the replication runs under
/// may not write the objects at the group's resolved output path, and `Active` otherwise.
///
/// "The status of the OfflineStore. Notifies you if replicating data into the OfflineStore
/// has failed" (`DescribeFeatureGroup$OfflineStoreStatus`): what can fail is the WRITE, made
/// under the group's own `RoleArn` — "the IAM execution role used to persist data into the
/// OfflineStore" — so the status is a function of the permission that role holds at the
/// moment the group is reported, which is why a client that repairs the role's policy sees
/// the status return to `Active` and one that revokes it sees `Blocked`. The permission
/// question is the shared one the data plane authorizes each of its own writes with
/// ([`::service_common::feature_store_offline_store::write_is_withheld`]), so a status this
/// control plane reports and a record that plane retains cannot disagree.
///
/// Reporting only: nothing is written here, and a role this emulator's IAM holds nothing
/// under withholds nothing (see the shared question's own docs).
pub async fn offline_store_status(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    offline_store_config: Option<&crate::ops::types::OfflineStoreConfig>,
    role_arn: Option<&str>,
) -> Option<crate::ops::types::OfflineStoreStatus> {
    let config = offline_store_config?;
    let active = crate::ops::types::OfflineStoreStatus {
        status: OFFLINE_STORE_STATUS_ACTIVE.to_string(),
        blocked_reason: None,
    };
    let storage = &config.s3_storage_config;
    // The resolved output path is what the records are written under, so it is the location
    // the permission is asked about; a group whose create could not resolve one falls back
    // to the `S3Uri` the create named, which is the only location it has.
    let resolved = storage
        .resolved_output_s3_uri
        .as_deref()
        .unwrap_or(storage.s3_uri.as_str());
    let (Some(location), Some(role_arn)) = (
        ::service_common::feature_store_offline_store::OfflineStoreLocation::parse(resolved),
        role_arn,
    ) else {
        return Some(active);
    };
    let key = ::service_common::feature_store_offline_store::status_key(&location);
    if ::service_common::feature_store_offline_store::write_is_withheld(
        callback,
        region,
        role_arn,
        &location,
        &key,
    )
    .await
    {
        return Some(crate::ops::types::OfflineStoreStatus {
            status: OFFLINE_STORE_STATUS_BLOCKED.to_string(),
            blocked_reason: Some(
                ::service_common::feature_store_offline_store::blocked_reason(
                    role_arn,
                    &location.uri(),
                ),
            ),
        });
    }
    Some(active)
}

/// How SageMaker words a `CreateFeatureGroup` it REFUSES because the role it was handed may
/// not write the offline store the request asks for: the Amazon S3 access-denied cause,
/// naming the role the store would be written as, the permission it is missing and the
/// location it is missing it on.
///
/// SageMaker probes the offline-store location WITH that role before it admits the group, so
/// this travels as the refusal of the call rather than on a resource: the caller is told at
/// the call site, which is where an application reports it and fails fast.
///
/// Every variable part is taken from the REQUEST: the `RoleArn` it supplied and the `S3Uri`
/// it named, as the caller spelled them, which is how every other report of an Amazon S3
/// location this service could not reach words it ([`could_not_access_model_data`]). The
/// action is the one an object write is authorized under
/// (`::service_common::feature_store_offline_store::WRITE_ACTION`), so the sentence names the
/// permission a client actually grants. The per-call assumed-role SESSION name and the Amazon
/// S3 request ids the real service's text also carries are values of one run, so the sentence
/// states the cause and omits them rather than inventing any.
#[must_use]
pub fn offline_store_access_denied(role_arn: &str, s3_uri: &str) -> String {
    format!(
        "The FeatureGroup could not be created in the OfflineStore: AccessDenied — the IAM \
         role {role_arn} is not authorized to perform: {} on the OfflineStore location \
         {s3_uri}. Grant the role that permission and create the FeatureGroup again.",
        ::service_common::feature_store_offline_store::WRITE_ACTION
    )
}

/// Why the offline store an `OfflineStoreConfig` asks for could NOT be created — the sentence
/// `CreateFeatureGroup` is REFUSED with ([`offline_store_access_denied`]) — or `None` when
/// nothing establishes that.
///
/// "The Amazon Resource Name (ARN) of the IAM execution role used to persist data into the
/// OfflineStore if an OfflineStoreConfig is provided" (`RoleArn`): the store is SET UP as that
/// role before the group is admitted, so a location that role may not write backs no offline
/// store and there is nothing to create — the create is refused SYNCHRONOUSLY, with the
/// access-denied cause, and nothing is stored. A create that names no offline store asks for no
/// replication and is refused for nothing here.
///
/// The question is the shared one for this store
/// ([`::service_common::feature_store_offline_store::write_is_withheld`]) — the one the group's
/// `OfflineStoreStatus` is reported from ([`offline_store_status`]) and the one the data plane
/// makes each record write under — so the permission that refuses a create, the status a group
/// reports and the objects its store holds cannot disagree.
///
/// Only what IAM and Amazon S3 ESTABLISHED refuses a create: a role this emulator's IAM holds
/// nothing under, and a bucket carrying no policy, establish nothing, so such a group is
/// admitted.
///
/// Nothing is written and no store guard is held: the questions are awaited.
pub async fn offline_store_admission_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    offline_store_config: Option<&crate::ops::types::OfflineStoreConfig>,
    role_arn: Option<&str>,
) -> Option<String> {
    let config = offline_store_config?;
    let role_arn = role_arn?;
    let storage = &config.s3_storage_config;
    // The resolved output path is what the records are written under, so it is the location
    // the permission is asked about; a create whose `S3Uri` resolved none falls back to that
    // `S3Uri`, which is then the only location the group has.
    let resolved = storage
        .resolved_output_s3_uri
        .as_deref()
        .unwrap_or(storage.s3_uri.as_str());
    let location =
        ::service_common::feature_store_offline_store::OfflineStoreLocation::parse(resolved)?;
    // The key every record object of this group is written under, which is the key the group's
    // own status is decided for as well.
    let key = ::service_common::feature_store_offline_store::status_key(&location);
    ::service_common::feature_store_offline_store::write_is_withheld(
        ctx.callback(),
        region,
        role_arn,
        &location,
        &key,
    )
    .await
    .then(|| offline_store_access_denied(role_arn, &storage.s3_uri))
}

/// The `ThroughputMode` a feature group runs under when its create stated no
/// `ThroughputConfig`: the mode that bills per read and write and needs no stated
/// capacity ("With on-demand mode, you are charged for data reads and writes that your
/// application performs on your feature group. You do not need to specify read and write
/// throughput" — `ThroughputConfig`), spelled as the model's `ThroughputMode` enum spells
/// it.
pub const THROUGHPUT_MODE_ON_DEMAND: &str = "OnDemand";

/// The throughput configuration a feature group whose create stated none runs under.
pub fn default_throughput_config() -> crate::ops::types::ThroughputConfig {
    crate::ops::types::ThroughputConfig {
        throughput_mode: THROUGHPUT_MODE_ON_DEMAND.to_string(),
        // "This field is not applicable for on-demand feature groups."
        provisioned_read_capacity_units: None,
        provisioned_write_capacity_units: None,
    }
}

/// The `<kind>` component of a feature group's ARN, i.e. the `<kind>` in
/// [`resource_arn`], from `FeatureGroupArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:feature-group/`). Named once here
/// so the create mints, the readers resolve and the refusals match the one kind.
pub const FEATURE_GROUP_ARN_KIND: &str = "feature-group";

/// How SageMaker words a feature group this account does not hold: the `Resource Not
/// Found:` prefix, then the resource type and the name the request resolved to — a
/// sentence that ends with NO period.
///
/// Stated once here so the feature-group readers and the delete cannot word the same fact
/// differently. The name is the one the request addressed the group by, reduced from the
/// ARN form where the member accepts one ([`name_from_arn_or_name`]).
pub fn feature_group_not_found(name: &str) -> String {
    format!("Resource Not Found: Amazon SageMaker can't find a FeatureGroup with name {name}")
}

/// How SageMaker words a refusal to delete a feature group that is not provisioned yet:
/// the `Validation Error:` prefix, the group's name, and the status that stands in the
/// way — reported in the upper case this message spells a `FeatureGroupStatus` in.
pub fn feature_group_not_deletable(name: &str, status: &str) -> String {
    format!(
        "Validation Error: FeatureGroup with name {name} cannot be deleted, because \
         FeatureGroupStatus is '{}'.",
        status.to_uppercase()
    )
}

/// How SageMaker words a refusal to update a feature group that is not provisioned: the
/// `Validation Error:` prefix, the group's name, and the status that stands in the way —
/// reported in the upper case this message spells a `FeatureGroupStatus` in, exactly as
/// [`feature_group_not_deletable`] words the same fact for a delete.
///
/// A group whose creation FAILED carries no provisioned schema or store for an update to
/// change, so there is nothing for this call to apply to; the remedy is to delete it and
/// create it again.
pub fn feature_group_not_updatable(name: &str, status: &str) -> String {
    format!(
        "Validation Error: FeatureGroup with name {name} cannot be updated, because \
         FeatureGroupStatus is '{}'.",
        status.to_uppercase()
    )
}

/// How SageMaker words an `UpdateFeatureGroup` REFUSED because an addition names a feature
/// the group's schema already holds: the `Validation Error:` prefix, then the feature named
/// in brackets, and the fact about it — a sentence that ends with a period.
///
/// "Features cannot be removed from a feature group" (`UpdateFeatureGroup`), and a group's
/// schema is a map from feature name to type, so a name it already holds cannot be added
/// again: the addition would have neither a single type nor a single column in the record it
/// describes. The feature is named as the REQUEST spelled it.
pub fn feature_already_exists(feature_name: &str) -> String {
    format!("Validation Error: Feature [{feature_name}] already exists.")
}

/// How SageMaker words a read of the metadata of a feature the group holds no feature
/// under: the `Resource Not Found:` prefix every absence of this service's Feature Store
/// section is worded with ([`feature_group_not_found`]), then the feature and the group it
/// was asked of, and a terminating period.
///
/// A group's features are the `FeatureDefinitions` it was created with and the ones
/// `FeatureAdditions` added, so a name outside them denotes no feature to report metadata
/// for — distinct from a group that does not exist, which is worded by the group's own
/// template and, unlike this one, ends with NO period. Both names are as the REQUEST
/// spelled them.
pub fn feature_not_found(feature_name: &str, group_name: &str) -> String {
    format!(
        "Resource Not Found: Amazon SageMaker can't find a Feature with name {feature_name} \
         in FeatureGroup {group_name}."
    )
}

/// The largest number of parameters one feature's metadata may hold, from the modelled
/// list every reader reports them in: `FeatureParameters` carries `@length 0..25`
/// (`smithy_query(query="shape",shape="FeatureParameters")`), so a feature cannot be
/// described by more pairs than a read of it may carry.
pub const FEATURE_PARAMETERS_PER_FEATURE: usize = 25;

/// How this service words a metadata write that would describe one feature with more
/// parameters than a read of it may report: the `Validation Error:` prefix every Feature
/// Store refusal of a request it understood and will not accept carries
/// ([`feature_group_not_updatable`]), the feature named in brackets as
/// [`feature_already_exists`] names one, and the bound that stands in the way.
pub fn feature_parameters_limit_exceeded(feature_name: &str, requested: usize) -> String {
    format!(
        "Validation Error: Feature [{feature_name}] cannot be described by more than \
         {FEATURE_PARAMETERS_PER_FEATURE} Parameters, and this request would leave it with \
         {requested}."
    )
}

/// The metadata a client has WRITTEN against ONE feature of a feature group: the
/// description and the key-value parameters `UpdateFeatureMetadata` sets, and WHEN the
/// last of those writes happened.
///
/// "The metadata for a feature. It can either be metadata that you specify, or metadata
/// that is updated automatically" (`FeatureMetadata`): the automatic half — the feature's
/// name, its type and the instant it became a feature of its group — is read from the
/// group's schema ([`FeatureGroup::feature_definition`],
/// [`FeatureGroup::feature_creation_time`]), so only the half a client specifies is held
/// here, against the feature it describes.
#[derive(Debug, Clone, Default)]
pub struct FeatureMetadataRecord {
    /// "A description that you can write to better describe the feature"
    /// (`UpdateFeatureMetadata$Description`), or `None` until a write states one.
    pub description: Option<String>,
    /// "Optional key-value pairs that you specify to better describe the feature"
    /// (`FeatureMetadata$Parameters`), in the order they were written.
    pub parameters: Vec<crate::ops::types::FeatureParameter>,
    /// WHEN the last write to this feature's metadata happened — "a timestamp indicating
    /// when the metadata for the feature group was modified. For example, if you add a
    /// parameter describing the feature, the timestamp changes"
    /// (`DescribeFeatureMetadata$LastModifiedTime`) — or `None` while nothing has written
    /// any, in which case the feature was last modified when it came into being.
    pub last_modified_time: Option<SystemTime>,
}

impl FeatureMetadataRecord {
    /// What ONE `UpdateFeatureMetadata` would leave this record holding, or the refusal
    /// its parameters earn.
    ///
    /// "Updates the description and parameters of the feature group"
    /// (`UpdateFeatureMetadata`): each member states one change, so a member the request
    /// omits leaves what it governs exactly as it was, `ParameterRemovals` drops "the
    /// parameters that describe your feature" by key, and `ParameterAdditions` are
    /// key-value pairs — a key already described takes the new value in the place it
    /// already holds, and a key described for the first time is appended, so the order a
    /// reader reports is the order the pairs were written in.
    ///
    /// Answers the record to store rather than writing in place, so a refused write leaves
    /// the feature exactly as it was.
    pub fn updated(
        &self,
        description: Option<String>,
        additions: Vec<crate::ops::types::FeatureParameter>,
        removals: &[String],
        now: SystemTime,
    ) -> Result<Self, usize> {
        let mut parameters = self.parameters.clone();
        parameters.retain(|parameter| {
            parameter
                .key
                .as_deref()
                .is_none_or(|key| !removals.iter().any(|removal| removal == key))
        });
        for addition in additions {
            match parameters
                .iter_mut()
                .find(|parameter| parameter.key == addition.key)
            {
                Some(described) => described.value = addition.value,
                None => parameters.push(addition),
            }
        }
        if parameters.len() > FEATURE_PARAMETERS_PER_FEATURE {
            return Err(parameters.len());
        }
        Ok(Self {
            // A request that states no `Description` changes none: the member is the
            // description to write, not a statement that the feature has none.
            description: description.or_else(|| self.description.clone()),
            parameters,
            last_modified_time: Some(now),
        })
    }
}

/// The feature names a `FeatureGroup` may not declare, from `FeatureDefinitions`' own
/// doc: "FeatureNames cannot be any of the following: is_deleted, write_time,
/// api_invocation_time" — Feature Store writes those three columns itself.
///
/// The SHARED list ([`::service_common::feature_store_groups::RESERVED_FEATURE_NAMES`]):
/// the FeatureStore Runtime data plane refuses a record that posts a feature value under
/// one of these names for the same reason this plane refuses a schema that declares one, so
/// the two planes cannot disagree about which names are reserved.
pub const RESERVED_FEATURE_NAMES: &[&str] =
    ::service_common::feature_store_groups::RESERVED_FEATURE_NAMES;

/// A feature group created by `CreateFeatureGroup`, as `DescribeFeatureGroup` replays
/// it.
///
/// `created_due_at` is the instant the clock owes the `Creating` -> `Created` transition;
/// like [`Endpoint::in_service_at`] it is stored, never slept on, and materialised by
/// whichever reporting call first runs at or after it.
#[derive(Debug, Clone)]
pub struct FeatureGroup {
    pub name: String,
    pub arn: String,
    pub record_identifier_feature_name: String,
    pub event_time_feature_name: String,
    pub feature_definitions: Vec<crate::ops::types::FeatureDefinition>,
    pub online_store_config: Option<crate::ops::types::OnlineStoreConfig>,
    pub offline_store_config: Option<crate::ops::types::OfflineStoreConfig>,
    pub throughput_config: Option<crate::ops::types::ThroughputConfig>,
    pub role_arn: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<Tag>,
    pub status: String,
    /// Why a group's provisioning failed, i.e. the `FailureReason` a reader reports beside
    /// the status. `None` for every group this emulator admits: the one failure it
    /// establishes — an offline store the group's role may not write — is settled BEFORE the
    /// group is stored, and refuses the create
    /// ([`offline_store_admission_refusal`]), so no healthy-looking group is left behind for
    /// it. The member is kept because `FeatureGroupStatus` carries `CreateFailed` and
    /// `DescribeFeatureGroup` reports the reason beside it, which is what
    /// [`FeatureGroup::settle_status`] materialises for a group that does carry one.
    pub failure_reason: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// WHEN the `Created` status falls due, not when the group was created — that is
    /// `creation_time`. Named the way [`Endpoint::in_service_at`] names the same thing.
    pub created_due_at: SystemTime,
    /// Do not settle a slow catalog callback as an already usable group.
    pub(crate) catalog_pending: bool,
    /// The status of the LAST update made to this group — "a value indicating whether the
    /// update made to the feature group was successful"
    /// (`DescribeFeatureGroup$LastUpdateStatus`) — spelled as `LastUpdateStatusValue`
    /// spells it, or `None` while no `UpdateFeatureGroup` has been accepted for this group:
    /// there is no last update to report the outcome of.
    ///
    /// Once an update has been accepted the member is reported for every later read, which
    /// is how a client learns the asynchronous update landed.
    pub last_update_status: Option<String>,
    /// WHEN the last update's terminal `LastUpdateStatus` falls due, the way
    /// [`FeatureGroup::created_due_at`] carries the same fact for the provisioning: stored,
    /// never slept on, and materialised by whichever reporting call first runs at or after
    /// it ([`FeatureGroup::settle_status`]). `None` while no update has been accepted.
    pub last_update_due_at: Option<SystemTime>,
    /// The instant the clock owes this group's removal, set by
    /// [`FeatureGroup::begin_deletion`]; `None` while no `DeleteFeatureGroup` has asked
    /// for one. Past it the group is gone for every caller
    /// ([`FeatureGroup::is_released`]), whether or not a sweep has dropped the record
    /// yet — the way [`Cluster::removal_due_at`] carries the same fact.
    pub removal_due_at: Option<SystemTime>,
    /// WHEN each feature of this group's schema became one, keyed by its `FeatureName`.
    ///
    /// A FEATURE's own creation time is not the group's: a group is created with the
    /// `FeatureDefinitions` its create declared, and "you can add features for your feature
    /// group using the FeatureAdditions request parameter" (`UpdateFeatureGroup`) adds more
    /// later, so the instant a feature came into being is recorded per feature — which is
    /// what `DescribeFeatureMetadata` reports as a feature's `CreationTime`. A feature this
    /// map holds no instant for falls back to the group's own `creation_time`
    /// ([`Self::feature_creation_time`]).
    pub feature_created_at: BTreeMap<String, SystemTime>,
    /// The metadata WRITTEN against each feature of this group's schema, keyed by its
    /// `FeatureName` ([`FeatureMetadataRecord`]).
    ///
    /// `UpdateFeatureMetadata` is the one operation that writes it, so a feature this map
    /// holds no entry for is one nothing has described yet
    /// ([`Self::feature_metadata`]).
    pub feature_metadata: BTreeMap<String, FeatureMetadataRecord>,
}

impl FeatureGroup {
    /// The `FeatureDefinition` this group declares under `feature_name`, or `None` for a
    /// name no feature of this group has.
    ///
    /// The group's schema is the list `CreateFeatureGroup` declared and
    /// `UpdateFeatureGroup`'s `FeatureAdditions` grew, so a name outside it is a feature of
    /// no group here however many other groups declare it.
    pub fn feature_definition(
        &self,
        feature_name: &str,
    ) -> Option<&crate::ops::types::FeatureDefinition> {
        self.feature_definitions
            .iter()
            .find(|definition| definition.feature_name == feature_name)
    }

    /// WHEN `feature_name` became a feature of this group ([`Self::feature_created_at`]):
    /// the instant the addition that introduced it was accepted, or the group's own
    /// creation time for a feature the create declared.
    pub fn feature_creation_time(&self, feature_name: &str) -> SystemTime {
        self.feature_created_at
            .get(feature_name)
            .copied()
            .unwrap_or(self.creation_time)
    }

    /// The metadata written against `feature_name` ([`Self::feature_metadata`]), as a
    /// reader reports it: the record stored for the feature, or an EMPTY record for a
    /// feature nothing has described yet.
    ///
    /// Empty rather than absent, because a feature of this group's schema always HAS
    /// metadata: "the metadata for a feature … can either be metadata that you specify, or
    /// metadata that is updated automatically" (`FeatureMetadata`), and the automatic half
    /// exists from the moment the feature does, so a read reports the described half as
    /// the nothing it is rather than refusing.
    pub fn feature_metadata(&self, feature_name: &str) -> FeatureMetadataRecord {
        self.feature_metadata
            .get(feature_name)
            .cloned()
            .unwrap_or_default()
    }

    /// WHEN `feature_name`'s metadata was last modified, as a reader reports it: the
    /// instant of the last write to it, or the instant the feature came into being when
    /// nothing has written any.
    ///
    /// "A timestamp indicating when the metadata for the feature group was modified. For
    /// example, if you add a parameter describing the feature, the timestamp changes to
    /// reflect the last time you [updated it]"
    /// (`DescribeFeatureMetadata$LastModifiedTime`): the metadata of a feature nothing has
    /// described is as it was when the feature was declared, so the two instants are one.
    pub fn feature_metadata_modified_time(&self, feature_name: &str) -> SystemTime {
        self.feature_metadata
            .get(feature_name)
            .and_then(|metadata| metadata.last_modified_time)
            .unwrap_or_else(|| self.feature_creation_time(feature_name))
    }

    /// Apply ONE `UpdateFeatureMetadata` to `feature_name`'s metadata, answering the
    /// refusal its parameters earn ([`FeatureMetadataRecord::updated`]).
    ///
    /// Nothing is written until the whole write is admitted, so a refused update leaves
    /// the feature described exactly as it was.
    pub fn describe_feature(
        &mut self,
        feature_name: &str,
        description: Option<String>,
        additions: Vec<crate::ops::types::FeatureParameter>,
        removals: &[String],
        now: SystemTime,
    ) -> Result<(), String> {
        let updated = self
            .feature_metadata(feature_name)
            .updated(description, additions, removals, now)
            .map_err(|requested| feature_parameters_limit_exceeded(feature_name, requested))?;
        self.feature_metadata
            .insert(feature_name.to_string(), updated);
        Ok(())
    }

    /// Materialise the `Creating` -> `Created` transition the clock already owes — or the
    /// `Creating` -> `CreateFailed` one, for a group whose offline store could not be
    /// created ([`Self::failure_reason`]).
    ///
    /// The one write a reporting operation may make, for the reason spelled out on
    /// [`Endpoint::settle_status`]: the transition was due at `created_due_at` whether or
    /// not anybody described the group.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    ///
    /// The outcome of the group's last UPDATE is owed by the same clock
    /// ([`Self::settle_last_update_status`]) and is materialised here too, so every
    /// reporting path that already settles the provisioning reports an accepted update's
    /// outcome without a second call of its own.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        let settled_update = self.settle_last_update_status(now);
        if self.status == FEATURE_GROUP_STATUS_CREATING && !self.catalog_pending && now >= self.created_due_at {
            self.status = if self.failure_reason.is_some() {
                FEATURE_GROUP_STATUS_CREATE_FAILED.to_string()
            } else {
                FEATURE_GROUP_STATUS_CREATED.to_string()
            };
            self.last_modified_time = self.created_due_at;
            return true;
        }
        settled_update
    }

    /// Record the FEATURE ADDITIONS this call just applied: the group's `LastUpdateStatus`
    /// is [`LAST_UPDATE_STATUS_IN_PROGRESS`] from now, and the clock owes its terminal value
    /// [`FEATURE_GROUP_UPDATED_AFTER`] later.
    ///
    /// "Updating a feature group is an asynchronous operation. When you get an HTTP 200
    /// response, you've made a valid request. It takes some time after you've made a valid
    /// request for Feature Store to update the feature group"
    /// (`UpdateFeatureGroup$FeatureAdditions`): the 200 says the request was valid, and
    /// `LastUpdateStatus` is what says the update landed, so the outcome of THIS update is
    /// owed as an instant rather than reported by the updating call itself.
    pub fn begin_asynchronous_update(&mut self, now: SystemTime) {
        self.last_update_status = Some(LAST_UPDATE_STATUS_IN_PROGRESS.to_string());
        self.last_update_due_at = Some(now + FEATURE_GROUP_UPDATED_AFTER);
    }

    /// Record an update the updating call itself APPLIED: the group reports the successful
    /// outcome from that call on, with no transient status in between.
    ///
    /// The asynchrony is documented of the member that changes the group's SCHEMA
    /// ([`Self::begin_asynchronous_update`]) and of no other: a group's online store
    /// configuration ("Updates the feature group online store configuration") and its
    /// throughput configuration ("The new throughput configuration for the feature group")
    /// are settings of the group, in force as soon as the call that states them is
    /// accepted.
    pub fn record_applied_update(&mut self) {
        self.last_update_status = Some(LAST_UPDATE_STATUS_SUCCESSFUL.to_string());
        self.last_update_due_at = None;
    }

    /// Materialise the `InProgress` -> `Successful` outcome of the last update the clock
    /// already owes.
    ///
    /// The one write a reporting operation may make, for the reason spelled out on
    /// [`Endpoint::settle_status`]: the outcome was due at [`Self::last_update_due_at`]
    /// whether or not anybody described the group. Every update this emulator accepts has
    /// already been APPLIED to the stored group, so the outcome the clock owes is the
    /// successful one.
    ///
    /// Answers whether the outcome was materialised on this call, so the caller can record
    /// it.
    pub fn settle_last_update_status(&mut self, now: SystemTime) -> bool {
        let in_progress =
            self.last_update_status.as_deref() == Some(LAST_UPDATE_STATUS_IN_PROGRESS);
        if !in_progress || self.last_update_due_at.is_none_or(|due| now < due) {
            return false;
        }
        self.last_update_status = Some(LAST_UPDATE_STATUS_SUCCESSFUL.to_string());
        true
    }

    /// This group's `LastUpdateStatus` as a reader reports it: the outcome of the last
    /// update made to the group, and `None` for a group no update has been made to — "a
    /// value indicating whether the update made to the feature group was successful" is a
    /// fact about an update that HAPPENED.
    ///
    /// The `FailureReason` beside the status is "if the update wasn't successful, indicates
    /// the reason why it failed" (`LastUpdateStatus$FailureReason`), and no update this
    /// emulator accepts fails — one it cannot apply is refused synchronously — so no status
    /// it reports carries one.
    #[must_use]
    pub fn reported_last_update_status(&self) -> Option<crate::ops::types::LastUpdateStatus> {
        self.last_update_status
            .as_ref()
            .map(|status| crate::ops::types::LastUpdateStatus {
                status: status.clone(),
                failure_reason: None,
            })
    }

    /// This group's `FailureReason` as a reader reports it: the reason its offline store
    /// could not be created, once the clock has SETTLED the group into
    /// [`FEATURE_GROUP_STATUS_CREATE_FAILED`].
    ///
    /// "The reason that the `FeatureGroup` failed to be replicated in the `OfflineStore`"
    /// (`DescribeFeatureGroup$FailureReason`) is a fact about a failure that has HAPPENED, so
    /// a group still being created reports none even where the create already resolved what
    /// will fail it.
    pub fn reported_failure_reason(&self) -> Option<String> {
        (self.status == FEATURE_GROUP_STATUS_CREATE_FAILED)
            .then(|| self.failure_reason.clone())
            .flatten()
    }

    /// Whether this group's creation FAILED, so it holds no provisioned store or schema: the
    /// state every mutation of a group refuses ([`feature_group_not_updatable`]) and the one
    /// a client resolves by deleting the group.
    pub fn creation_failed(&self) -> bool {
        self.status == FEATURE_GROUP_STATUS_CREATE_FAILED
    }

    /// Start the deletion `DeleteFeatureGroup` asked for: the group reports `Deleting`,
    /// and the clock owes its removal [`FEATURE_GROUP_RELEASED_AFTER`] later.
    ///
    /// The record is NOT dropped here: `FeatureGroupStatus` carries `Deleting` and
    /// SageMaker answers it until the deletion finishes, so the transient status is
    /// observable and the removal is the clock's — stored as an instant and never slept
    /// on. The status change is an update to the group, so it moves
    /// `last_modified_time` too.
    pub fn begin_deletion(&mut self, now: SystemTime) {
        self.status = FEATURE_GROUP_STATUS_DELETING.to_string();
        self.last_modified_time = now;
        self.removal_due_at = Some(now + FEATURE_GROUP_RELEASED_AFTER);
    }

    /// Whether a `DeleteFeatureGroup` has asked for this group's deletion, i.e. it is
    /// `Deleting` and on its way out.
    pub fn is_deleting(&self) -> bool {
        self.removal_due_at.is_some()
    }

    /// Whether the deletion the clock owed has completed, i.e. the group is gone.
    ///
    /// A lookup answers `None` for such a group and a listing leaves it out, so no caller
    /// sees a group whose removal was already due — the record itself is dropped by
    /// [`ComAmazonawsSagemakerSagemakerState::release_deleted_feature_groups`], which
    /// frees the name and the quota slot it held.
    pub fn is_released(&self, now: SystemTime) -> bool {
        self.removal_due_at.is_some_and(|due| now >= due)
    }

    /// This group's throughput configuration as `DescribeFeatureGroup` reports it.
    ///
    /// `ThroughputConfig` (what a create states) and `ThroughputConfigDescription`
    /// (what a describe reports) are two shapes with the same three members, so the
    /// active configuration is the one stored for the group, re-shaped. Every group has
    /// one: a create that stated none is stored with
    /// [`default_throughput_config`], the mode the group then runs under.
    pub fn throughput_config_description(
        &self,
    ) -> Option<crate::ops::types::ThroughputConfigDescription> {
        self.throughput_config.as_ref().map(|config| {
            crate::ops::types::ThroughputConfigDescription {
                throughput_mode: config.throughput_mode.clone(),
                provisioned_read_capacity_units: config.provisioned_read_capacity_units,
                provisioned_write_capacity_units: config.provisioned_write_capacity_units,
            }
        })
    }

    /// Whether this group keeps an `OnlineStore`: "Turn OnlineStore off by specifying
    /// False for the EnableOnlineStore flag. … The default value is False."
    /// (`OnlineStoreConfig$EnableOnlineStore`.)
    pub fn online_store_enabled(&self) -> bool {
        self.online_store_config
            .as_ref()
            .and_then(|config| config.enable_online_store)
            .unwrap_or(false)
    }
}

/// The feature-group half of the store's API, in its own `impl` block for the same
/// reason as the section: a resource's state reads as one block.
impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another feature group fits, i.e. the store is below
    /// [`FEATURE_GROUP_QUOTA`].
    pub fn feature_groups_below_quota(&self) -> bool {
        self.feature_groups.len() < FEATURE_GROUP_QUOTA
    }

    /// The feature group a `FeatureGroupName` or `FeatureGroupNameOrArn` names, or `None`
    /// when this account holds none under it.
    ///
    /// The one lookup every feature-group operation resolves that member with, so no
    /// handler re-implements it: the ARN form is reduced to the name the store is keyed by
    /// ([`name_from_arn_or_name`]), and a group whose removal the clock already completed
    /// resolves to nothing — past that instant the group is gone whether or not the record
    /// has been dropped yet ([`FeatureGroup::is_released`]).
    pub fn feature_group_mut(&mut self, name_or_arn: &str) -> Option<&mut FeatureGroup> {
        let now = SystemTime::now();
        self.feature_groups
            .get_mut(name_from_arn_or_name(name_or_arn))
            .filter(|group| !group.is_released(now))
    }

    /// Drop every feature group whose removal the clock already completed, answering
    /// their ARNs in store order.
    ///
    /// Materialises only what was already due: the removal was owed at the stored instant
    /// whether or not anybody called, and a lookup already answers `None` for such a group
    /// ([`FeatureGroup::is_released`]), so this changes nothing a later caller sees — it
    /// frees the name and the quota slot the gone group still held.
    pub fn release_deleted_feature_groups(&mut self, now: SystemTime) -> Vec<String> {
        let released: Vec<(String, String)> = self
            .feature_groups
            .values()
            .filter(|group| group.is_released(now))
            .map(|group| (group.name.clone(), group.arn.clone()))
            .collect();
        for (name, _) in &released {
            self.feature_groups.remove(name);
        }
        released.into_iter().map(|(_, arn)| arn).collect()
    }
}
