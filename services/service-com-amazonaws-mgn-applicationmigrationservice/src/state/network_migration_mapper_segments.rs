// SPDX-License-Identifier: CC0-1.0

//! The network-migration MAPPER SEGMENT concern of this service's state: the segments the
//! mapping stage translates a definition's sources into, which
//! `ListNetworkMigrationMapperSegments` reports.
//!
//! A mapper segment is ONE logical grouping of the network resources that migrate together
//! ("A segment groups the network constructs (such as VPCs, subnets, and security groups)
//! that are migrated together", the model's `segmentType` doc): the mapping run translates
//! one segment per source configuration the definition names, which is exactly the work the
//! run's translating step reports the segment counts of
//! ([`NetworkMigrationMappingJob::progress`]). What kind of grouping it is follows from the
//! source environment it was translated from — a network appliance, or an inventory of
//! workloads.
//!
//! A segment is translated FROM a network construct of the source network, and it is that
//! construct it is reported by: its `name` is the construct's name joined to the network
//! block the construct covers, and its `description` says which construct it was generated
//! using. Both are read off the definition's own stored plan — the source configuration the
//! segment was translated from and the block the definition maps for it — so a client can
//! correlate the segment back to the network it came from rather than to a number.
//!
//! The segments are recorded WITH the run that translates them (on
//! [`NetworkMigrationMappingJob`]), so their ids and composition are stored once and every
//! read answers the same records. What follows the clock is only whether the run has
//! translated them yet: a run still in flight has translated nothing, and from the instant
//! its completion is owed its segments are what it translated — read from the run's stored
//! instants exactly as its status is, so no read has to move anything on.

use std::collections::HashSet;
use std::time::SystemTime;

use super::*;
use crate::ops::types::UpdateNetworkMigrationMapperSegmentOutput as NetworkMigrationMapperSegmentShape;
use crate::ops::types::{Checksum, S3Configuration};

/// One stored mapper segment: one grouping of the network resources a mapping run
/// translated out of the definition's sources.
///
/// The run it belongs to carries which execution, definition and account it is of and the
/// instant it was translated at, so the record holds what is the SEGMENT's own: its id, what
/// kind of grouping it is, the name and description the construct it was translated from
/// give it, the name the generated code gives it, the artifact the run wrote for it and the
/// account it is to be deployed into.
#[derive(Debug, Clone)]
pub struct NetworkMigrationMapperSegmentRecord {
    /// The segment's own id, in the model's `SegmentID` form.
    pub segment_id: String,
    /// One of the model's `NetworkMigrationMapperSegmentType` values
    /// ([`MAPPER_SEGMENT_TYPE_WORKLOAD`], [`MAPPER_SEGMENT_TYPE_APPLIANCE`]).
    pub segment_type: String,
    /// The segment's name, in the model's `SegmentName` form: the construct it was
    /// translated from, joined to the block that construct covers
    /// ([`mapper_segment_name`]).
    pub name: String,
    /// What this segment was generated using, in the model's `SegmentDescription` form
    /// ([`mapper_segment_description`]).
    pub description: String,
    /// The name the infrastructure code gives this grouping, in the model's `LogicalID`
    /// form.
    pub logical_id: String,
    /// The artifact the run WROTE for this segment, or `None` while nothing holds one: a
    /// location no object store took an object into, or a hash of bytes nothing holds,
    /// would be a claim about another component's state ([`MapperSegmentArtifact`]).
    pub artifact: Option<MapperSegmentArtifact>,
    /// The account this segment is to be DEPLOYED into when the run was asked to target
    /// one other than the account it ran in, and `None` when it was not: a segment of a
    /// plan with no cross-account target names no target account at all, rather than
    /// looking cross-account-targeted at the account that holds it.
    pub target_account: Option<String>,
}

/// The segment artifact a mapping run wrote: WHERE the object store took it, and the hash
/// of the bytes that were stored there.
///
/// Recorded only once the store ANSWERED that it took the object, so a client that follows
/// the documented flow — fetch the artifact from `outputS3Configuration`, verify it against
/// `checksum` — finds an object at that location and bytes that hash to that value.
#[derive(Debug, Clone)]
pub struct MapperSegmentArtifact {
    /// The bucket the artifact was stored in: the one this service holds the segment
    /// artifacts of that account and Region in ([`mapper_segment_artifact_bucket`]).
    pub s3_bucket: String,
    /// The account that bucket belongs to.
    pub s3_bucket_owner: String,
    /// The key the artifact was stored under ([`mapper_segment_artifact_key`]).
    pub s3_key: String,
    /// The hash of the stored bytes, in the model's `Hash` form
    /// ([`mapper_segment_artifact_hash`]).
    pub hash: String,
}

/// One segment a mapping run HAS translated, together with the run that translated it: the
/// run carries the execution, the definition, the account and the instant the segment was
/// translated at, which the segment's own record does not repeat.
#[derive(Debug, Clone, Copy)]
pub struct TranslatedMapperSegment<'a> {
    pub job: &'a NetworkMigrationMappingJob,
    pub segment: &'a NetworkMigrationMapperSegmentRecord,
}

impl TranslatedMapperSegment<'_> {
    /// The segment's id: what a `segmentIDs` filter selects on and what a page's cursor
    /// resumes after.
    pub fn segment_id(&self) -> &str {
        &self.segment.segment_id
    }

    /// This segment as the model's `NetworkMigrationMapperSegment` structure — the shape
    /// `ListNetworkMigrationMapperSegments` lists.
    ///
    /// `createdAt` is the instant the run that translated it completed, which is also the
    /// instant from which it is reported at all, and `updatedAt` is that same instant while
    /// nothing has changed the segment since.
    ///
    /// `checksum` and `outputS3Configuration` are the artifact the run wrote
    /// ([`MapperSegmentArtifact`]) and are absent together while nothing holds one, because
    /// a hash without a location to verify, or a location without the hash of what is
    /// there, is half an answer.
    ///
    /// `scopeTags` and `referencedSegments` are absent: nothing scopes or links one
    /// grouping to another, and an empty claim is worse than no claim.
    pub fn to_shape(&self) -> NetworkMigrationMapperSegmentShape {
        let translated_at = self.job.completes_at;
        let artifact = self.segment.artifact.as_ref();
        NetworkMigrationMapperSegmentShape {
            job_id: Some(self.job.job_id.clone()),
            network_migration_execution_id: Some(self.job.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.job.network_migration_definition_id.clone()),
            segment_id: Some(self.segment.segment_id.clone()),
            segment_type: Some(self.segment.segment_type.clone()),
            name: Some(self.segment.name.clone()),
            description: Some(self.segment.description.clone()),
            logical_id: Some(self.segment.logical_id.clone()),
            checksum: artifact.map(|artifact| Checksum {
                encryption_algorithm: Some(MAPPER_SEGMENT_CHECKSUM_ALGORITHM.to_string()),
                hash: Some(artifact.hash.clone()),
            }),
            output_s3_configuration: artifact.map(|artifact| S3Configuration {
                s3_bucket: Some(artifact.s3_bucket.clone()),
                s3_bucket_owner: Some(artifact.s3_bucket_owner.clone()),
                s3_key: Some(artifact.s3_key.clone()),
            }),
            created_at: Some(to_date_time(translated_at)),
            updated_at: Some(to_date_time(translated_at)),
            scope_tags: None,
            target_account: self.segment.target_account.clone(),
            referenced_segments: None,
        }
    }
}

/// The `NetworkMigrationMapperSegmentType` of a grouping that carries workloads.
pub const MAPPER_SEGMENT_TYPE_WORKLOAD: &str = mapper_segment_type("WORKLOAD");

/// The `NetworkMigrationMapperSegmentType` of a network appliance grouping.
pub const MAPPER_SEGMENT_TYPE_APPLIANCE: &str = mapper_segment_type("APPLIANCE");

/// The `EncryptionAlgorithm` a segment's artifact is hashed under: the model declares
/// exactly one (`smithy_query(query="shape",shape="EncryptionAlgorithm")` → `SHA256`), so
/// the digest taken of the stored bytes is that one and every checksum names it.
pub const MAPPER_SEGMENT_CHECKSUM_ALGORITHM: &str = encryption_algorithm("SHA256");

/// The `NetworkMigrationMapperSegmentType` value the model spells `wanted`, resolved at
/// compile time exactly as a job status is: a name the model does not declare is a compile
/// error, not a wire value no client would recognise.
const fn mapper_segment_type(wanted: &str) -> &str {
    declared(
        crate::ops::types::NETWORK_MIGRATION_MAPPER_SEGMENT_TYPE_VALUES,
        wanted,
    )
}

/// The `EncryptionAlgorithm` value the model spells `wanted`, likewise.
const fn encryption_algorithm(wanted: &str) -> &str {
    declared(crate::ops::types::ENCRYPTION_ALGORITHM_VALUES, wanted)
}

/// The `SourceEnvironment` value the model spells `wanted`, likewise.
const fn source_environment(wanted: &str) -> &str {
    declared(crate::ops::types::SOURCE_ENVIRONMENT_VALUES, wanted)
}

/// The entry of `declared` that spells `wanted`, resolved at compile time: the one place the
/// catalogues above check a name against the model's own generated value list.
const fn declared(declared: &[&'static str], wanted: &str) -> &'static str {
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such value")
}

/// The `SourceEnvironment` values that describe a network APPLIANCE — a firewall or a
/// traffic manager — rather than an inventory of workloads, so the grouping translated out
/// of such a source is an appliance.
///
/// Source of the value list: the model's `sourceEnvironment` member of `SourceConfiguration`
/// (`smithy_query(query="shape",shape="SourceEnvironment")`), every name below checked
/// against it at compile time. The split is the one the model itself draws for the segments
/// this stage produces, whose `NetworkMigrationMapperSegmentType` is `APPLIANCE` or
/// `WORKLOAD` and nothing else.
const APPLIANCE_SOURCE_ENVIRONMENTS: [&str; 3] = [
    source_environment("FORTIGATE_FIREWALL"),
    source_environment("PALO_ALTO_FIREWALL"),
    source_environment("F5_BIGIP"),
];

/// Whether a source configuration naming `environment` describes a network appliance
/// ([`APPLIANCE_SOURCE_ENVIRONMENTS`]) rather than an inventory of workloads.
///
/// The one split of the source environments the pipeline draws: the mapping stage's segment
/// type and the kind of component the code-generation stage then generates for it are both
/// this answer.
pub fn source_environment_is_appliance(environment: &str) -> bool {
    APPLIANCE_SOURCE_ENVIRONMENTS.contains(&environment)
}

/// What kind of grouping the mapping run translates a source configuration naming
/// `environment` into: an appliance for a source that IS one, a workload grouping for every
/// other.
pub fn mapper_segment_type_of(environment: &str) -> &'static str {
    if source_environment_is_appliance(environment) {
        MAPPER_SEGMENT_TYPE_APPLIANCE
    } else {
        MAPPER_SEGMENT_TYPE_WORKLOAD
    }
}

/// The stem of a translated segment's logical name, followed by that source
/// configuration's 1-based place among the definition's — so the names one run translates
/// are distinct, in the model's `LogicalID` (`^[a-zA-Z][a-zA-Z0-9-]*$`) form.
const WORKLOAD_SEGMENT_STEM: &str = "Workload";
const APPLIANCE_SEGMENT_STEM: &str = "Appliance";

/// The fixed text a segment's description opens with, followed by the construct the segment
/// was generated from: what the service says a segment was generated using.
const GENERATED_USING: &str = "Generated using: ";

/// The longest a segment name may be, from the model's `SegmentName` (@length 1..256), and
/// the longest a description may be, from `SegmentDescription` (@length 0..600).
const SEGMENT_NAME_LIMIT: usize = 256;
const SEGMENT_DESCRIPTION_LIMIT: usize = 600;

/// The longest construct name either of those limits admits: the name joins the construct to
/// a `Cidr`, which the model bounds at 18 characters (@length 9..18), with one separator
/// between them.
const CONSTRUCT_NAME_LIMIT: usize = SEGMENT_NAME_LIMIT - CIDR_LIMIT - 1;

/// The longest a `Cidr` is, from the model's `Cidr` (@length 9..18).
const CIDR_LIMIT: usize = 18;

/// One network construct of the source network a mapping run translates a segment from: how
/// the definition names it, and the block it covers.
///
/// The emulator reads both off the definition's own stored plan: the construct a segment is
/// translated from is the source the definition exported it from, and the block it covers is
/// the source-network block the definition maps for that source
/// (`CidrMapping$originalCidr`, "The original CIDR range in the source network") or, for a
/// plan that maps none for it, the source network's own inbound block.
#[derive(Debug, Clone)]
pub struct MappedNetworkConstruct {
    /// The construct's name, as the definition names the source it was exported from.
    pub name: String,
    /// The block it covers, or `None` for a plan that names no block for it.
    pub cidr: Option<String>,
}

/// The name a segment translated from `construct` carries: the construct's name joined to
/// the block it covers, and the construct's name alone for a construct the definition names
/// no block for.
///
/// Bounded by the model's `SegmentName` (@length 1..256): a construct name longer than the
/// join admits is cut to what fits, at a character boundary, and never left ending in the
/// space the pattern (`^[^\s\x00]( *[^\s\x00])*$`) forbids there.
pub fn mapper_segment_name(construct: &MappedNetworkConstruct) -> String {
    let name = bounded(&construct.name, CONSTRUCT_NAME_LIMIT);
    match construct.cidr.as_deref() {
        Some(cidr) if !cidr.is_empty() => bounded(&format!("{name}-{cidr}"), SEGMENT_NAME_LIMIT),
        _ => name,
    }
}

/// What a segment translated from `construct` was generated using: the fixed text
/// [`GENERATED_USING`] followed by the construct's name, bounded by the model's
/// `SegmentDescription` (@length 0..600).
pub fn mapper_segment_description(construct: &MappedNetworkConstruct) -> String {
    bounded(
        &format!("{GENERATED_USING}{}", construct.name),
        SEGMENT_DESCRIPTION_LIMIT,
    )
}

/// `text` cut to at most `limit` characters, at a character boundary, with the whitespace
/// the modelled patterns do not admit at either end taken off.
fn bounded(text: &str, limit: usize) -> String {
    let cut: String = text.chars().take(limit).collect();
    cut.trim().to_string()
}

/// How the definition NAMES the source network a segment is translated from: the source
/// export object's own name — the last path segment of its key, without the extension it
/// carries — with the whitespace the modelled `SegmentName` pattern does not admit folded to
/// the space it does, and `None` for a key that leaves no name at all.
///
/// The key is what the definition records about that source network
/// (`SourceConfiguration$sourceS3Configuration`), so the construct a segment reports is the
/// one the definition points the mapping at rather than a number.
fn source_construct_name(s3_key: &str) -> Option<String> {
    let last = s3_key.rsplit('/').next().unwrap_or(s3_key);
    let stem = match last.rsplit_once('.') {
        Some((stem, _extension)) if !stem.is_empty() => stem,
        _ => last,
    };
    let folded: String = stem
        .chars()
        .map(|character| {
            if character.is_whitespace() {
                ' '
            } else {
                character
            }
        })
        // Whatever is left that the pattern (`^[^\s\x00]( *[^\s\x00])*$`) does not admit at
        // all — a NUL, a control character — is no part of a name.
        .filter(|character| !character.is_control())
        .collect();
    let name = folded.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The key a mapping run stores the artifact of one segment under, within the bucket this
/// service holds its segment artifacts in: the run's own prefix — the definition, the
/// execution and the job the segment was translated by — and the segment's id, so no two
/// runs and no two segments write over one another's artifact.
///
/// In the model's `S3KeyName` form (`^[^\x00]{1,1024}$`): every part is a minted id.
pub fn mapper_segment_artifact_key(
    definition_id: &str,
    execution_id: &str,
    job_id: &str,
    segment_id: &str,
) -> String {
    format!("{definition_id}/{execution_id}/{job_id}/segments/{segment_id}.json")
}

/// The bucket this service holds the segment artifacts of `account_id` in, within `region`.
///
/// The mapping stage's OWN artifact bucket, one per account and Region, rather than the
/// bucket the definition names for the migration's output: the artifacts are the stage's
/// product, written where the stage keeps them, and a definition's own bucket is the
/// caller's to hold what the caller asked for and to empty and remove when it is done with
/// it.
///
/// In the model's `S3BucketName` form (`^[a-zA-Z0-9.\-_]{1,255}$`) and in the form Amazon S3
/// itself requires of a bucket name: lower-case letters, digits and hyphens.
pub fn mapper_segment_artifact_bucket(account_id: &str, region: &str) -> String {
    format!("{MAPPER_SEGMENT_ARTIFACT_BUCKET_STEM}-{account_id}-{region}")
}

/// What every artifact bucket's name opens with, so one is recognisable as this stage's.
const MAPPER_SEGMENT_ARTIFACT_BUCKET_STEM: &str = "mgn-network-migration-segments";

/// The media type the artifact of a segment is stored under: it is a JSON document.
pub const MAPPER_SEGMENT_ARTIFACT_MEDIA_TYPE: &str = "application/json";

/// The artifact document a mapping run writes for `segment`: what the run translated, as the
/// JSON document the artifact IS — the segment's own identity, the grouping it is, the names
/// it carries and the run it was translated by.
///
/// Every value is read off the stored record, so the bytes the store takes are the segment
/// the listing reports and the hash of them is a hash of that.
pub fn mapper_segment_artifact_document(
    definition_id: &str,
    execution_id: &str,
    job_id: &str,
    segment: &NetworkMigrationMapperSegmentRecord,
) -> String {
    ::serde_json::json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
        "jobID": job_id,
        "segmentID": segment.segment_id,
        "segmentType": segment.segment_type,
        "name": segment.name,
        "description": segment.description,
        "logicalID": segment.logical_id,
    })
    .to_string()
}

/// The `Hash` of the artifact bytes `stored`: their SHA-256 digest
/// ([`MAPPER_SEGMENT_CHECKSUM_ALGORITHM`]), carried in the 32 characters of the base64
/// alphabet the model's `Hash` admits (@length 32, @pattern `^[A-Za-z0-9+/=]{32}$`), which
/// is the digest's leading 24 bytes.
pub fn mapper_segment_artifact_hash(stored: &[u8]) -> String {
    use ::sha2::Digest as _;
    /// How many leading bytes of the digest 32 base64 characters carry: base64 renders 3
    /// bytes as 4 characters.
    const CARRIED_BYTES: usize = 24;
    let digest = ::sha2::Sha256::digest(stored);
    ::aws_smithy_types::base64::encode(&digest[..CARRIED_BYTES])
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every segment the mapping runs of the execution `execution_id` names under
    /// `definition_id` within `account_id` HAVE translated by `now`, in the order the runs
    /// translated them.
    ///
    /// A run still in flight at `now` has translated nothing, so its segments are not part
    /// of this selection: the groupings it is translating do not exist yet. A run of another
    /// account, of another definition or of another execution is not either.
    pub fn network_migration_mapper_segments_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Vec<TranslatedMapperSegment<'_>> {
        self.network_migration_mapping_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .filter(|job| !job.is_running(now))
            .flat_map(|job| {
                job.segments
                    .iter()
                    .map(move |segment| TranslatedMapperSegment { job, segment })
            })
            .collect()
    }

    /// The segments a mapping run translates for the definition `configuration` is the plan
    /// of: one grouping per source configuration it names, of the kind that source
    /// environment gives it, each named after the network construct it was translated from
    /// ([`MappedNetworkConstruct`]).
    ///
    /// Called where the run is RECORDED, so the ids and the composition are stored with it:
    /// every later read of the run's segments answers the same records, and nothing is
    /// computed per read. The artifact each one carries is set by the run that WRITES it, so
    /// a segment here holds none yet.
    pub fn translated_mapper_segments(
        &self,
        configuration: &NetworkMigrationDefinitionConfiguration,
    ) -> Vec<NetworkMigrationMapperSegmentRecord> {
        let mut minted: HashSet<String> = HashSet::new();
        configuration
            .source_configurations
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let segment_type = mapper_segment_type_of(&source.source_environment);
                let stem = if segment_type == MAPPER_SEGMENT_TYPE_APPLIANCE {
                    APPLIANCE_SEGMENT_STEM
                } else {
                    WORKLOAD_SEGMENT_STEM
                };
                let place = index.saturating_add(1);
                let construct = mapped_network_construct(configuration, index, stem, place);
                NetworkMigrationMapperSegmentRecord {
                    segment_id: self.fresh_mapper_segment_id(&mut minted),
                    segment_type: segment_type.to_string(),
                    name: mapper_segment_name(&construct),
                    description: mapper_segment_description(&construct),
                    logical_id: format!("{stem}-{place}"),
                    // Set by the run that writes the artifact, and only for an artifact an
                    // object store took.
                    artifact: None,
                    // Nothing in a mapping request names an account to deploy a segment
                    // into, so no segment this run translates is cross-account-targeted.
                    target_account: None,
                }
            })
            .collect()
    }

    /// A fresh uuid-shaped id for a segment that neither the store nor this run's own
    /// records already hold: the form the model's `SegmentID` pattern requires.
    fn fresh_mapper_segment_id(&self, minted: &mut HashSet<String>) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if minted.contains(&candidate) || self.holds_mapper_segment_id(&candidate) {
                continue;
            }
            minted.insert(candidate.clone());
            return candidate;
        }
    }

    /// Whether any stored mapping run already holds `candidate` as a segment id.
    fn holds_mapper_segment_id(&self, candidate: &str) -> bool {
        self.network_migration_mapping_jobs
            .values()
            .any(|job| job.segments.iter().any(|s| s.segment_id == candidate))
    }
}

/// The network construct the segment at `index` of `configuration`'s source configurations
/// is translated from: the source network that configuration exports, as the definition
/// names it, and the block the definition maps for it.
///
/// A source the definition names no name for at all — a key that is all separators and
/// extension — leaves the grouping's own stem and place as the construct's name, which is
/// what the code generated for it is called too, so a segment always carries a name in the
/// modelled `SegmentName` form.
fn mapped_network_construct(
    configuration: &NetworkMigrationDefinitionConfiguration,
    index: usize,
    stem: &str,
    place: usize,
) -> MappedNetworkConstruct {
    let name = configuration
        .source_configurations
        .get(index)
        .and_then(|source| source_construct_name(&source.source_s3_configuration.s3_key))
        .unwrap_or_else(|| format!("{stem} {place}"));
    let cidr = configuration
        .cidr_mappings
        .get(index)
        .map(|mapping| mapping.original_cidr.clone())
        .or_else(|| configuration.target_network.inbound_cidr.clone());
    MappedNetworkConstruct { name, cidr }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a segment's name is the construct it was translated from joined to the block
    /// that construct covers, and its description is the fixed text followed by that
    /// construct's name — whatever the construct is called and whether or not the plan names
    /// a block for it.
    #[test]
    fn a_segments_name_and_description_are_of_the_construct_it_was_translated_from() {
        // The rows span what the rule generalises over: a construct with a block, one
        // without, a name the model's own bounds cut, and a name carrying the spaces the
        // `SegmentName` pattern admits.
        for (case, construct, expected_name, expected_description) in [
            (
                "a construct with the block it covers",
                MappedNetworkConstruct {
                    name: "edge-switch".to_string(),
                    cidr: Some("10.52.0.0/18".to_string()),
                },
                "edge-switch-10.52.0.0/18".to_string(),
                "Generated using: edge-switch".to_string(),
            ),
            (
                "a construct the plan names no block for",
                MappedNetworkConstruct {
                    name: "edge-switch".to_string(),
                    cidr: None,
                },
                "edge-switch".to_string(),
                "Generated using: edge-switch".to_string(),
            ),
            (
                "a construct named with the spaces the pattern admits",
                MappedNetworkConstruct {
                    name: "edge switch".to_string(),
                    cidr: Some("192.168.0.0/16".to_string()),
                },
                "edge switch-192.168.0.0/16".to_string(),
                "Generated using: edge switch".to_string(),
            ),
            (
                "a construct named longer than the join admits",
                MappedNetworkConstruct {
                    name: "n".repeat(400),
                    cidr: Some("10.0.0.0/16".to_string()),
                },
                format!("{}-10.0.0.0/16", "n".repeat(CONSTRUCT_NAME_LIMIT)),
                format!("Generated using: {}", "n".repeat(400)),
            ),
        ] {
            let name = mapper_segment_name(&construct);
            assert_eq!(
                name, expected_name,
                "case {case:?}: expected the name {expected_name:?}, got {name:?}"
            );
            assert!(
                (1..=SEGMENT_NAME_LIMIT).contains(&name.chars().count()),
                "case {case:?}: expected a name within the modelled 1..256, got {name:?}"
            );
            let description = mapper_segment_description(&construct);
            assert_eq!(
                description, expected_description,
                "case {case:?}: expected the description {expected_description:?}, got \
                 {description:?}"
            );
            assert!(
                description.chars().count() <= SEGMENT_DESCRIPTION_LIMIT,
                "case {case:?}: expected a description within the modelled 0..600, got \
                 {description:?}"
            );
        }
    }

    /// RULE: the construct a segment is translated from is the source export object the
    /// definition names for it — its own name, without the path it sits under and the
    /// extension it carries.
    #[test]
    fn a_constructs_name_is_the_source_export_the_definition_names() {
        // The rows span what the reading generalises over: a key under a prefix, a bare
        // key, a key with no extension, one with several dots, one whose name is all
        // extension, a key that leaves no name at all, and whitespace the modelled pattern
        // does not admit.
        for (case, key, expected) in [
            ("a key under a prefix", "exports/dvs-edge.json", Some("dvs-edge")),
            ("a bare key", "dvs-edge.json", Some("dvs-edge")),
            ("a key with no extension", "exports/dvs-edge", Some("dvs-edge")),
            ("a key with several dots", "exports/dvs.edge.v2.json", Some("dvs.edge.v2")),
            ("a name that is all extension", "exports/.json", Some(".json")),
            ("a key that is all separators", "exports/", None),
            ("the empty key", "", None),
            ("a name carrying a tab", "exports/dvs\tedge.json", Some("dvs edge")),
            ("a name padded with spaces", "exports/  dvs-edge  .json", Some("dvs-edge")),
        ] {
            let name = source_construct_name(key);
            assert_eq!(
                name.as_deref(),
                expected,
                "case {case:?}: expected the construct name {expected:?} of {key:?}, got \
                 {name:?}"
            );
        }
    }

    /// RULE: the hash of an artifact is a function of the bytes stored, in the form the
    /// model's `Hash` admits.
    #[test]
    fn an_artifacts_hash_is_of_the_bytes_that_were_stored() {
        // The rows span what the hashing generalises over: no bytes at all, a short
        // document, a long one, and two that differ in one byte.
        let rows: [(&str, Vec<u8>); 4] = [
            ("no bytes at all", Vec::new()),
            ("a short document", b"{}".to_vec()),
            ("a long document", vec![b'a'; 100_000]),
            ("a document differing in one byte", b"{ }".to_vec()),
        ];
        let mut seen: Vec<(String, String)> = Vec::new();
        for (case, bytes) in rows {
            let hash = mapper_segment_artifact_hash(&bytes);
            assert_eq!(
                hash.chars().count(),
                32,
                "case {case:?}: expected the modelled 32-character hash, got {hash:?}"
            );
            assert!(
                hash.chars()
                    .all(|character| character.is_ascii_alphanumeric()
                        || character == '+'
                        || character == '/'
                        || character == '='),
                "case {case:?}: expected the modelled hash alphabet, got {hash:?}"
            );
            assert_eq!(
                hash,
                mapper_segment_artifact_hash(&bytes),
                "case {case:?}: expected one hash for one document"
            );
            if let Some((other, _)) = seen.iter().find(|(_, other)| other == &hash) {
                panic!("case {case:?}: expected a hash no other document has, got the one of {other:?}");
            }
            seen.push((case.to_string(), hash));
        }
    }
}
