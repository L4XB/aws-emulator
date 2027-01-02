// SPDX-License-Identifier: CC0-1.0

//! S3's REPLICATION ENGINE: the half of a bucket's replication configuration that ACTS.
//!
//! [`super::Bucket::replication`] is what `PutBucketReplication` records and
//! `GetBucketReplication` reports back — a configuration. This module is what that
//! configuration DOES: "Amazon S3 can replicate objects to one or more destination buckets"
//! (`PutBucketReplication`'s own documentation), so a write into a bucket carrying a
//! replication configuration copies the version it wrote to the destination each covering
//! rule names, and the source version then reports what that copying did
//! (`GetObjectOutput$ReplicationStatus`).
//!
//! The rules this module implements, each from the published semantics of replication:
//!
//! * only an ENABLED rule replicates — "Specifies whether the rule is enabled"
//!   (`ReplicationRule$Status`);
//! * every copy is made UNDER THE ROLE the configuration names — "the Identity and Access
//!   Management (IAM) role that Amazon S3 assumes when replicating objects"
//!   (`ReplicationConfiguration$Role`) — so a role whose trust policy does not let the
//!   Amazon S3 service principal assume it, or whose own permissions deny it the replication
//!   actions, replicates nothing where they are denied and the source version reports the
//!   failure ([`RoleAccess`]);
//! * a rule covers the keys its `Prefix`, or its `Filter`, selects: "An object key name
//!   prefix that identifies the object or objects to which the rule applies"
//!   (`ReplicationRule$Prefix`) and "a filter that identifies the subset of objects to
//!   which the replication rule applies" (`ReplicationRuleFilter`), whose `Tag` "applies
//!   only to objects that have the tag in their tag set";
//! * a covered version is copied BYTE-IDENTICALLY to the destination bucket the rule names,
//!   under the same key and the same version id, where it is a REPLICA
//!   ([`super::REPLICATION_STATUS_REPLICA`]);
//! * a DELETE MARKER is replicated only where the rule asks for it — "Specifies whether
//!   Amazon S3 replicates delete markers" (`DeleteMarkerReplication$Status`) — and the
//!   permanent delete of one VERSION is never replicated ("Amazon S3 doesn't replicate the
//!   delete if the request specifies an object version ID", the delete-marker replication
//!   rules), which is why only the marker path reaches here;
//! * nothing already in the bucket is copied: replication acts on the write that happens
//!   while a rule is in force, so an object written before the configuration was set stays
//!   where it is ("This parameter is no longer supported. To replicate existing objects…",
//!   `ReplicationRule$ExistingObjectReplication`);
//! * a replica is not itself replicated, so a configuration pointing back at the source
//!   cannot copy a replica home again: the copy is recorded through
//!   [`super::ComAmazonawsS3Amazons3State::put_replica`], which stores it and replicates
//!   nothing, while replication is carried out only for the version a WRITE recorded.
//!
//! The copy is made inside the call that records the source version — the store is in hand
//! and no second actor is needed — and only the STATUS the source reports is asynchronous:
//! it reads [`super::REPLICATION_STATUS_PENDING`] until
//! [`super::REPLICATION_SETTLES_AFTER`] past the write, which is the span this emulator
//! gives AWS's "Amazon S3 replicates objects asynchronously". Nothing here sleeps and
//! nothing here is a background task.

use super::{ComAmazonawsS3Amazons3State, Object, ObjectReplication, ResourceTag};
use crate::ops::types::{ReplicationRule, ReplicationRuleFilter};

/// The `ReplicationRuleStatus` value of a rule that replicates
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ReplicationRuleStatus")` publishes
/// `[Enabled, Disabled]`).
pub const RULE_ENABLED: &str = "Enabled";

/// The `DeleteMarkerReplicationStatus` value that asks for delete markers to be replicated
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#DeleteMarkerReplicationStatus")`
/// publishes `[Enabled, Disabled]`).
pub const DELETE_MARKER_REPLICATION_ENABLED: &str = "Enabled";

/// The service principal Amazon S3's replication assumes a role AS, and so the one a
/// replication role's trust policy has to admit for S3 to be able to assume it: the role is
/// "the Identity and Access Management (IAM) role that Amazon S3 assumes when replicating
/// objects" (`ReplicationConfiguration$Role`), and S3 reaches `sts:AssumeRole` as its own
/// service principal.
pub const REPLICATION_SERVICE_PRINCIPAL: &str = "s3.amazonaws.com";

/// What the role a bucket's replication configuration names lets Amazon S3 DO — the role
/// EVERY copy that configuration calls for is made under.
///
/// Read once per write ([`role_access`]) and handed to the two places that act on a
/// configuration ([`super::ComAmazonawsS3Amazons3State::replicate_write`] and
/// [`super::ComAmazonawsS3Amazons3State::replicate_delete_marker`]), so one write cannot
/// copy a version under a role another part of the same write found it could not use.
///
/// Two levels, because a replication is authorized in two places: whether S3 may act as the
/// role at all ([`Self::copies_nothing`]), and what the role's own permissions allow it to do
/// at each destination ([`Self::may_replicate_object`], [`Self::may_replicate_delete`]). A
/// role that is denied one destination still replicates to the others, which is why the
/// destinations are carried rather than collapsed into one verdict.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoleAccess {
    /// Whether the replication is withheld WHOLE: IAM holds the role the configuration names
    /// and its trust policy does not admit [`REPLICATION_SERVICE_PRINCIPAL`], so S3 cannot
    /// assume it, or the role's own permissions DENY it the read of the source's versions — in
    /// either case no copy can be made under it, to any destination.
    withheld: bool,
    /// The destination buckets the role may not write a REPLICA into
    /// ([`REPLICATE_OBJECT_ACTION`] denied there).
    unwritable: Vec<String>,
    /// The destination buckets the role may not lay a replicated DELETE MARKER in
    /// ([`REPLICATE_DELETE_ACTION`] denied there).
    unmarkable: Vec<String>,
    /// Destinations for which the source version's tags are not copied.
    without_tags: Vec<String>,
}

impl RoleAccess {
    /// Nothing IAM answered withholds anything: every copy the configuration calls for is
    /// made. Also the answer for a bucket that replicates nothing at all, and the one an
    /// emulator with no IAM mounted gives.
    #[must_use]
    pub fn unrestricted() -> Self {
        Self::default()
    }

    /// The replication is withheld WHOLE — see [`Self::withheld`].
    #[must_use]
    pub fn withheld() -> Self {
        Self {
            withheld: true,
            ..Self::default()
        }
    }

    /// Whether NO copy can be made under this role, whatever the configuration names.
    #[must_use]
    pub fn copies_nothing(&self) -> bool {
        self.withheld
    }

    /// Whether a replica may be written into the destination bucket named `bucket`.
    #[must_use]
    pub fn may_replicate_object(&self, bucket: &str) -> bool {
        !self.withheld && !self.unwritable.iter().any(|held| held == bucket)
    }

    /// Tag transfer can fail independently of a successful copy.
    pub(crate) fn may_copy_tags(&self, bucket: &str) -> bool {
        self.may_replicate_object(bucket) && !self.without_tags.iter().any(|held| held == bucket)
    }

    /// Whether a replicated delete marker may be laid in the destination bucket named
    /// `bucket`.
    #[must_use]
    pub fn may_replicate_delete(&self, bucket: &str) -> bool {
        !self.withheld && !self.unmarkable.iter().any(|held| held == bucket)
    }
}

/// The action the role needs on a DESTINATION's objects for a replica to be written there:
/// "s3:ReplicateObject" is the permission replication performs the copy under (Amazon S3 User
/// Guide, *Setting up permissions for replication*), so a role DENIED it at a destination
/// writes nothing there.
pub const REPLICATE_OBJECT_ACTION: &str = "s3:ReplicateObject";

/// The action the role needs on a DESTINATION's objects for a replicated delete marker to be
/// laid there — the delete half of the same grant ("s3:ReplicateDelete", same guide section).
pub const REPLICATE_DELETE_ACTION: &str = "s3:ReplicateDelete";

/// The action the role needs on the SOURCE's object versions for any copy to be made at all:
/// replication reads the version it copies, and "s3:GetObjectVersionForReplication" is the
/// permission that read is performed under (same guide section). A role denied it replicates
/// nothing, to any destination, because every copy begins with that read.
pub const GET_OBJECT_VERSION_FOR_REPLICATION_ACTION: &str = "s3:GetObjectVersionForReplication";

/// What the role the bucket named `bucket` replicates under lets Amazon S3 do, resolved
/// against the account's IAM records.
///
/// A replication is carried out by S3 assuming that role and acting as it, so the role is
/// what decides whether the copies a configuration calls for can be made at all — which is
/// why this is asked per WRITE rather than when the configuration is stored: the trust policy
/// and the permissions in force at the moment of the copy are the ones that govern it.
///
/// IAM is reached the way any emulated service reaches another, through the in-process
/// callback, by the readings every service resolving a caller-supplied role shares
/// (`service_common::iam_role`): whether the role's trust policy admits the S3 service
/// principal, and whether the permissions in force on it let it read the source's versions and
/// write each destination's objects. The store is locked only for the read of the stored
/// configuration and released before those hops, so this service's own guard is never held
/// across one.
///
/// Nothing is withheld that IAM did not answer. A role that STATES permissions is the authority
/// on what it may do, so the replication actions have to be allowed by them; a role IAM holds
/// no identity policy for is held back only by a statement that DENIES one of those actions,
/// because an empty policy set is no evidence about a role whose permissions were provisioned
/// elsewhere ([`withheld`]). A value that names no role of this account, a role IAM holds no
/// record of, an answer this emulator could not read and an emulator with no IAM mounted all
/// leave the replication to proceed.
///
/// At most [`super::MAX_REPLICATION_DESTINATIONS_PER_WRITE`] destinations are asked about, the
/// same ceiling the fan-out the answer governs is bounded by, so one configuration cannot make
/// one write pay an unbounded number of hops.
pub async fn role_access<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
    key: &str,
) -> RoleAccess {
    role_scope(engine, ctx, bucket)
        .await
        .for_key(ctx, bucket, key)
        .await
}

/// A request shares the role and configured destinations. Its individual
/// object ARNs can still have different source and destination permissions.
pub(crate) enum RoleScope {
    Unrestricted,
    Withheld,
    Scoped {
        role: String,
        region: String,
        destinations: Vec<String>,
        states_permissions: bool,
    },
}

pub(crate) async fn role_scope<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
) -> RoleScope {
    let Some(state) = super::service_state(engine) else {
        return RoleScope::Unrestricted;
    };
    let configured = {
        let store = state.lock();
        store
            .bucket(bucket)
            .and_then(super::Bucket::replication)
            .map(|configuration| {
                let mut destinations: Vec<String> = Vec::new();
                for rule in &configuration.rules {
                    if let Some(named) = destination_bucket(&rule.destination.bucket) {
                        if !destinations.iter().any(|held| held == named) {
                            destinations.push(named.to_string());
                        }
                    }
                }
                destinations.truncate(super::MAX_REPLICATION_DESTINATIONS_PER_WRITE);
                (configuration.role.clone(), destinations)
            })
    };
    // A bucket carrying no replication configuration replicates nothing, so it names no
    // role to resolve and pays no hop for one.
    let Some((role, destinations)) = configured else {
        return RoleScope::Unrestricted;
    };
    let region = super::request_region(ctx.parts());
    if ::service_common::iam_role::held_role_is_unassumable(
        ctx,
        &region,
        &role,
        REPLICATION_SERVICE_PRINCIPAL,
    )
    .await
    {
        return RoleScope::Withheld;
    }
    // Whether the role STATES permissions at all, asked once: a role IAM holds no identity
    // policy for says nothing about what it may do — a replication role is routinely
    // provisioned out of band — so only a statement that DENIES an action is acted on for it,
    // while a role that states permissions is the authority on what it may do and has to allow
    // the action.
    let states_permissions =
        ::service_common::iam_role::role_states_permissions(ctx, &region, &role).await;
    RoleScope::Scoped {
        role,
        region,
        destinations,
        states_permissions,
    }
}

impl RoleScope {
    /// Evaluate IAM on the concrete key retained by the replica.
    pub(crate) async fn for_key(
        &self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        bucket: &str,
        key: &str,
    ) -> RoleAccess {
        let (region, role, destinations, states_permissions) = match self {
            Self::Unrestricted => return RoleAccess::unrestricted(),
            Self::Withheld => return RoleAccess::withheld(),
            Self::Scoped {
                region,
                role,
                destinations,
                states_permissions,
            } => (region, role, destinations, *states_permissions),
        };
        if withheld(
            ctx,
            region,
            role,
            GET_OBJECT_VERSION_FOR_REPLICATION_ACTION,
            &super::object_arn(bucket, key),
            states_permissions,
        )
        .await
        {
            return RoleAccess::withheld();
        }
        let mut access = RoleAccess::unrestricted();
        // Rule selection still uses the original tags. Replicating those
        // tags separately requires the source version's tagging permission.
        let read_tags = !withheld(
            ctx,
            region,
            role,
            "s3:GetObjectVersionTagging",
            &super::object_arn(bucket, key),
            states_permissions,
        )
        .await;
        for destination in destinations {
            let object = super::object_arn(destination, key);
            if withheld(
                ctx,
                region,
                role,
                REPLICATE_OBJECT_ACTION,
                &object,
                states_permissions,
            )
            .await
            {
                access.unwritable.push(destination.clone());
            }
            // ReplicateObject includes tag writes unless explicitly denied.
            if !read_tags
                || ::service_common::iam_role::role_denies_action(
                    ctx,
                    region,
                    role,
                    "s3:ReplicateTags",
                    &object,
                )
                .await
            {
                access.without_tags.push(destination.clone());
            }
            if withheld(
                ctx,
                region,
                role,
                REPLICATE_DELETE_ACTION,
                &object,
                states_permissions,
            )
            .await
            {
                access.unmarkable.push(destination.clone());
            }
        }
        access
    }
}

/// Whether the role `role_arn` names may not perform `action` on `resource`, under the one
/// rule every replication question above is asked by.
///
/// `states_permissions` is what decides which answer counts
/// ([`::service_common::iam_role::role_states_permissions`]): a role that states permissions
/// has to be ALLOWED the action, the way any principal acting under a policy set does
/// (`role_withholds_action`); a role IAM holds no identity policy for is only held back by a
/// statement that says NO (`role_denies_action`), because an empty policy set is no evidence
/// about a role whose permissions were provisioned elsewhere.
async fn withheld(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    action: &str,
    resource: &str,
    states_permissions: bool,
) -> bool {
    if states_permissions {
        ::service_common::iam_role::role_withholds_action(ctx, region, role_arn, action, resource)
            .await
    } else {
        ::service_common::iam_role::role_denies_action(ctx, region, role_arn, action, resource)
            .await
    }
}

/// The bucket name the `Destination$Bucket` ARN `arn` names — "the Amazon Resource Name
/// (ARN) of the bucket where you want Amazon S3 to store the results", whose resource part
/// is the bare bucket name (the form `PutBucketReplication` refuses anything but, through
/// [`super::is_arn_of`]).
///
/// Read through the ONE shared ARN parse (`service_common::arn`), the same parse that
/// judged the member when it was stored, so this module does not split an ARN its own way.
/// `None` for a value that is not a resource ARN at all, which a stored configuration
/// cannot carry.
pub fn destination_bucket(arn: &str) -> Option<&str> {
    let resource = ::service_common::arn::parse(arn)?.resource;
    (!resource.is_empty()).then_some(resource)
}

/// Whether `rule` covers the object at `key` carrying `tags` — the subset of objects the
/// rule applies to, and so the versions it replicates.
///
/// `Prefix` and `Filter` are the two forms of the same selection ("`Filter` must specify
/// exactly one `Prefix`, `Tag`, or an `And` child element", `ReplicationRuleFilter`), and a
/// rule carrying neither covers the whole bucket ("To include all objects in a bucket,
/// specify an empty string", `ReplicationRule$Prefix`).
///
/// `encrypted_with_kms` is what the SOURCE SELECTION is read over beside the key and the
/// tags: "by default, Amazon S3 doesn't replicate objects that are stored at rest using
/// server-side encryption with KMS keys. To replicate Amazon Web Services KMS-encrypted
/// objects, add the following: `SourceSelectionCriteria`, `SseKmsEncryptedObjects`, `Status`,
/// …" (`PutBucketReplication`'s own documentation), so such an object is covered only by a
/// rule that OPTS IN to it ([`selects_kms_encrypted_objects`]) however widely the rule's key
/// selection reaches. An object stored under any other kind of encryption is covered by the
/// key selection alone: the criteria ADD the KMS-encrypted objects to what a rule replicates,
/// they do not narrow it.
pub fn covers(
    rule: &ReplicationRule,
    key: &str,
    tags: &[ResourceTag],
    encrypted_with_kms: bool,
) -> bool {
    if rule.status != RULE_ENABLED {
        return false;
    }
    if encrypted_with_kms && !selects_kms_encrypted_objects(rule) {
        return false;
    }
    if let Some(prefix) = rule.prefix.as_deref() {
        return key.starts_with(prefix);
    }
    match rule.filter.as_ref() {
        None => true,
        Some(filter) => filter_covers(filter, key, tags),
    }
}

/// Whether `rule` opts in to replicating the objects stored under SSE-KMS: its
/// `SourceSelectionCriteria` names `SseKmsEncryptedObjects` with the status that selects them
/// ("specifies whether Amazon S3 replicates objects created with server-side encryption using
/// an Amazon Web Services KMS key stored in Amazon Web Services Key Management Service",
/// `SseKmsEncryptedObjects$Status`).
///
/// A rule naming no criteria, or criteria naming only `ReplicaModifications`, opts in to none:
/// that is the DEFAULT this emulator reports, and it is what makes such an object's
/// `x-amz-replication-status` absent rather than pending.
pub fn selects_kms_encrypted_objects(rule: &ReplicationRule) -> bool {
    rule.source_selection_criteria
        .as_ref()
        .and_then(|criteria| criteria.sse_kms_encrypted_objects.as_ref())
        .is_some_and(|objects| {
            objects.status == super::SSE_KMS_ENCRYPTED_OBJECTS_ENABLED
        })
}

/// Whether `filter` selects the object at `key` carrying `tags`: its one `Prefix`, its one
/// `Tag`, or the `And` that carries both — "the filters determine the subset of objects to
/// which the rule applies" (`ReplicationRuleFilter$And`), so EVERY filter the container
/// carries has to hold.
fn filter_covers(filter: &ReplicationRuleFilter, key: &str, tags: &[ResourceTag]) -> bool {
    let prefix_holds = filter
        .prefix
        .as_deref()
        .is_none_or(|prefix| key.starts_with(prefix));
    let tag_holds = filter
        .tag
        .as_ref()
        .is_none_or(|tag| super::carries_tag(tags, tag));
    let and_holds = filter.and.as_ref().is_none_or(|and| {
        let prefix = and
            .prefix
            .as_deref()
            .is_none_or(|prefix| key.starts_with(prefix));
        let every_tag = and
            .tags
            .iter()
            .flatten()
            .all(|tag| super::carries_tag(tags, tag));
        prefix && every_tag
    });
    prefix_holds && tag_holds && and_holds
}

/// Whether the rule asks for its delete markers to be replicated.
///
/// The container is what "specifies whether Amazon S3 replicates delete markers"
/// (`DeleteMarkerReplication`), so a rule naming it with any other status leaves the
/// destination unmarked. A rule naming NO such container is read by the SCHEMA it is written
/// in: the container belongs to the later schema — "if you specify a `Filter` in your
/// replication configuration, you must also include a `DeleteMarkerReplication` element"
/// (`smithy_query(query="doc",shape="DeleteMarkerReplication")`) — and "if you are using an
/// earlier version of the replication configuration, Amazon S3 handles replication of delete
/// markers differently" (`PutBucketReplication`'s own documentation): a rule of that earlier
/// schema ([`written_in_earlier_schema`]) replicates the delete markers a caller's delete
/// lays.
pub fn replicates_delete_markers(rule: &ReplicationRule) -> bool {
    match rule
        .delete_marker_replication
        .as_ref()
        .and_then(|container| container.status.as_deref())
    {
        Some(status) => status == DELETE_MARKER_REPLICATION_ENABLED,
        None => written_in_earlier_schema(rule),
    }
}

/// Whether `rule` is written in the EARLIER schema of a replication configuration — the one
/// that scopes a rule with the deprecated bare `Prefix` ("an object key name prefix that
/// identifies the object or objects to which the rule applies", `ReplicationRule$Prefix`,
/// `@deprecated`) rather than with the `Filter` the later schema scopes it with ("if you don't
/// specify the `Filter` element, Amazon S3 assumes that the replication configuration is the
/// earlier version, V1", `smithy_query(query="shape",shape="ReplicaModifications")`).
///
/// ONE reading of that question for every rule it decides — which delete markers a rule
/// replicates ([`replicates_delete_markers`]) and which rules of a configuration may overlap
/// ([`super::overlapping_prefixes`]) — so the two cannot read one rule as written in two
/// schemas. A rule carrying NEITHER member is written in neither: it states no scope of its
/// own, and covers the whole bucket.
pub fn written_in_earlier_schema(rule: &ReplicationRule) -> bool {
    rule.filter.is_none() && rule.prefix.is_some()
}

/// One destination a covering rule replicates to: where the copy goes, the storage class it
/// is stored under, and whether that rule replicates delete markers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicationTarget {
    /// The name of the destination bucket the rule's `Destination$Bucket` ARN names.
    pub bucket: String,
    /// `Destination$StorageClass` — "the storage class to use when replicating objects …
    /// By default, Amazon S3 uses the storage class of the source object to create the
    /// object replica", so `None` is "keep the source's class" rather than a default class.
    pub storage_class: Option<String>,
    /// Destination key specified by this particular rule for KMS replicas.
    pub replica_kms_key_id: Option<String>,
    /// Use the related destination key for multi-Region KMS writes when requested.
    pub prefer_source_mrk: bool,
    /// Whether the rule asks for its delete markers to be replicated
    /// ([`replicates_delete_markers`]).
    pub delete_markers: bool,
    /// `ReplicationRule$Priority`, as [`rule_priority`] reads it — what decides between two
    /// rules that would replicate the same object to the same destination.
    pub priority: i32,
}

impl ReplicationTarget {
    /// Select only the key identifier reported by a KMS replica. A related multi-Region
    /// key has the same key id in the destination Region. Leave a bare id unqualified.
    fn replica_key(&self, source: Option<&str>, region: &str) -> Option<String> {
        if self.prefer_source_mrk {
            if let Some(id) = source {
                if id.starts_with("mrk-") {
                    return Some(id.to_string());
                }
                if let Some(arn) = ::service_common::arn::parse(id) {
                    if arn.vendor == "kms" && arn.resource.starts_with("key/mrk-") {
                        return Some(format!(
                            "arn:{}:kms:{region}:{}:{}",
                            arn.partition, arn.account, arn.resource
                        ));
                    }
                }
            }
        }
        self.replica_kms_key_id.clone()
    }
}

/// The precedence `rule` takes where two rules would replicate one object to one
/// destination: "the priority indicates which rule has precedence whenever two or more
/// replication rules conflict" (`ReplicationRule$Priority`), with a higher value taking
/// precedence.
///
/// A rule naming none is ordered BELOW every rule that does, so a configuration that
/// prioritises one of two overlapping rules has that one applied.
pub fn rule_priority(rule: &ReplicationRule) -> i32 {
    rule.priority.unwrap_or(i32::MIN)
}

/// The destinations the configuration of the bucket named `source` replicates the object at
/// `key` (carrying `tags`) to — empty for a bucket with no configuration, and for a key no
/// enabled rule covers.
///
/// ONE target per destination bucket: two rules naming the same destination for one object
/// conflict, and "Amazon S3 will attempt to replicate objects according to all replication
/// rules. However, if there are two or more rules with the same destination bucket, then
/// objects will be replicated according to the rule with the highest priority"
/// (`ReplicationRule$Priority`) — so the covering rule with the highest priority is the one
/// whose storage class and delete-marker setting apply, and rules naming DIFFERENT
/// destinations all apply.
///
/// Read-only: a plain report over the stored configuration, which is what lets both the
/// write path and the delete path ask the same question.
pub fn destinations(
    store: &ComAmazonawsS3Amazons3State,
    source: &str,
    key: &str,
    tags: &[ResourceTag],
    encrypted_with_kms: bool,
) -> Vec<ReplicationTarget> {
    let Some(configuration) = store.bucket(source).and_then(super::Bucket::replication) else {
        return Vec::new();
    };
    let mut targets: Vec<ReplicationTarget> = Vec::new();
    for rule in configuration
        .rules
        .iter()
        .filter(|rule| covers(rule, key, tags, encrypted_with_kms))
    {
        let Some(bucket) = destination_bucket(&rule.destination.bucket) else {
            continue;
        };
        let encryption = rule.destination.encryption_configuration.as_ref();
        let target = ReplicationTarget {
            replica_kms_key_id: encryption
                .and_then(|cfg| cfg.replica_kms_key_id.as_ref())
                .filter(|id| !id.trim().is_empty())
                .cloned(),
            prefer_source_mrk: encryption
                .and_then(|cfg| cfg.use_source_multi_region_key.as_ref())
                .is_some_and(|key| {
                    key.status
                        == super::replication_configuration::USE_SOURCE_MULTI_REGION_KEY_ENABLED
                }),
            bucket: bucket.to_string(),
            storage_class: rule.destination.storage_class.clone(),
            delete_markers: replicates_delete_markers(rule),
            priority: rule_priority(rule),
        };
        match targets
            .iter_mut()
            .find(|held| held.bucket == target.bucket)
        {
            // The rule with the higher priority wins the conflict; the first of two rules
            // of equal priority keeps it, which is the order the configuration names them
            // in.
            Some(held) if held.priority < target.priority => *held = target,
            Some(_) => {}
            None => targets.push(target),
        }
    }
    targets
}

/// The replica of `source_version` under the highest priority matching rule for this bucket.
///
/// "The object in the destination bucket is a replica"
/// (`HeadObjectOutput$ReplicationStatus`) — and a replica is byte-identical to its source,
/// so it keeps the entity tag and checksum. A winning rule can name a different KMS
/// key for the replica. This models the returned key identifier only. The storage
/// class is the rule's where it names one and the source's where it does not
/// (`Destination$StorageClass`).
///
/// A replica also carries the source version's ACCESS CONTROL LIST, because the access
/// control of a replicated object is part of what replication keeps in step: a change to the
/// source's ACL is itself replicated ([`replicated_metadata`]), so the copy a rule makes
/// starts from the list the source version carries rather than from none.
///
/// `object_lock_enabled` is whether the DESTINATION bucket locks objects at all: an Object
/// Lock retention and a legal hold are state of the locked object, so they travel to a
/// destination that has Object Lock enabled and nowhere else — a bucket that locks nothing
/// could not report them. The members a later call places on the COPY alone (its restore and
/// its annotations) are not copied: they belong to the version they were placed on.
pub fn replica_of(
    source_version: &Object,
    target: &ReplicationTarget,
    at: std::time::SystemTime,
    destination: &super::Bucket,
    copy_tags: bool,
) -> Object {
    let object_lock_enabled = destination.object_lock_enabled();
    let mut encryption = source_version.encryption.clone();
    if encryption.uses_kms() {
        if let Some(key) = target.replica_key(encryption.kms_key_id.as_deref(), &destination.region)
        {
            encryption.kms_key_id = Some(key);
        }
    }
    Object {
        encryption,
        replication: Some(ObjectReplication::replica(at)),
        tags: if copy_tags {
            source_version.tags.clone()
        } else {
            Vec::new()
        },
        storage_class: target
            .storage_class
            .clone()
            .unwrap_or_else(|| source_version.storage_class.clone()),
        retention: object_lock_enabled
            .then(|| source_version.retention.clone())
            .flatten(),
        legal_hold: object_lock_enabled.then_some(source_version.legal_hold).flatten(),
        event_hold: object_lock_enabled
            .then_some(source_version.event_hold)
            .flatten(),
        restore: None,
        annotations: std::collections::BTreeMap::new(),
        acl: source_version.acl.clone(),
        // The upload id a completion consumed addresses that upload in the bucket it was
        // initiated in ("the specified multipart upload does not exist", `NoSuchUpload`), and
        // no multipart upload was ever initiated against the destination, so the replica
        // carries none — its layout in parts still travels with it ([`Object::parts`]).
        completed_upload_id: None,
        ..source_version.clone()
    }
}

/// Apply to the replica `replica` the metadata the SOURCE version `source_version` now
/// carries.
///
/// The members a later call places on a replicated source version — its ACL, its tag set and,
/// where the destination locks objects, its Object Lock retention and legal hold — are
/// replicated like the version itself: replication keeps a replica in step with its source,
/// so a change to one of them reaches the copy, which is the same reading
/// [`replica_of`] makes of those members when the copy is first written. The bytes, the
/// entity tag and the version id are not touched: a metadata change does not store a version.
///
/// `object_lock_enabled` is the DESTINATION bucket's, for the reason [`replica_of`] takes it.
pub fn apply_replicated_metadata(
    replica: &mut Object,
    source_version: &Object,
    object_lock_enabled: bool,
    copy_tags: bool,
) {
    replica.acl = source_version.acl.clone();
    if copy_tags {
        replica.tags = source_version.tags.clone();
    }
    replica.retention = object_lock_enabled
        .then(|| source_version.retention.clone())
        .flatten();
    replica.legal_hold = object_lock_enabled
        .then_some(source_version.legal_hold)
        .flatten();
    replica.event_hold = object_lock_enabled
        .then_some(source_version.event_hold)
        .flatten();
}

#[cfg(test)]
mod replica_identifiers {
    use super::ReplicationTarget;

    #[test]
    fn only_a_related_key_in_the_target_region_takes_precedence() {
        let mut target = ReplicationTarget {
            bucket: "replica".into(),
            replica_kms_key_id: Some("default-destination".into()),
            prefer_source_mrk: true,
            storage_class: None,
            delete_markers: false,
            priority: 1,
        };
        let regional =
            "arn:aws:kms:us-east-1:123456789012:key/mrk-1234567890abcdef1234567890abcdef";
        assert_eq!(
            target.replica_key(Some(regional), "us-west-2").as_deref(),
            Some("arn:aws:kms:us-west-2:123456789012:key/mrk-1234567890abcdef1234567890abcdef"),
        );
        for key in [
            None,
            Some("arn:aws:kms:us-east-1:123456789012:alias/mrk-test"),
        ] {
            assert_eq!(
                target.replica_key(key, "us-west-2"),
                target.replica_kms_key_id
            );
        }
        target.prefer_source_mrk = false;
        assert_eq!(
            target.replica_key(Some(regional), "us-west-2"),
            target.replica_kms_key_id
        );
    }
}
